//! The `foldbots-central` program as a child process, with a cleared environment.

use std::io::Write;
use std::net::SocketAddr;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};

pub struct Install(tempfile::TempDir);

pub struct Process {
    pub child: Child,
    /// None when it ended before it listened.
    pub addr: Option<SocketAddr>,
}

impl Install {
    pub fn new() -> Self {
        let alone = std::fs::Permissions::from_mode(0o700);
        let folder = tempfile::Builder::new().permissions(alone).tempdir();
        let install = Self(folder.expect("a scratch folder"));
        let config = serde_json::json!({
            "store": install.store(),
            "listen": "127.0.0.1:0",
            "space": "Casa",
            "machine": "torre",
        });
        install.write_config(&config.to_string(), 0o600);
        install
    }

    pub fn store(&self) -> PathBuf {
        self.0.path().join("store/central.db")
    }

    pub fn config(&self) -> PathBuf {
        self.0.path().join("central.json")
    }

    pub fn write_config(&self, text: &str, mode: u32) {
        std::fs::remove_file(self.config()).ok();
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(self.config())
            .and_then(|mut file| file.write_all(text.as_bytes()))
            .expect("written");
    }

    /// Puts a page where the configuration can name it as `web`.
    pub fn lay_web(&self) -> PathBuf {
        let web = self.0.path().join("web");
        std::fs::create_dir(&web).expect("made");
        let page = web.join("index.html");
        std::fs::write(&page, "<html></html>").expect("written");
        for (path, mode) in [(&web, 0o755), (&page, 0o644)] {
            let mode = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(path, mode).expect("chmod");
        }
        web
    }

    pub fn command(&self, args: &[&str]) -> Command {
        command(&self.config(), args)
    }

    /// Starts it, and waits until it listens or ends.
    pub async fn start(&self, args: &[&str]) -> Process {
        Process::listening(self.command(args)).await
    }

    /// Lets a device in by a link of the running service's own command.
    pub async fn let_in(&self, service: &Process, name: &str) -> super::device::Machine {
        let socket = self.store().with_file_name("control.sock");
        super::device::let_in(service.addr(), &socket, name).await
    }

    /// Runs it to its end: whether it succeeded, and what it said.
    pub async fn refused(&self, args: &[&str]) -> (bool, String) {
        let mut child = self
            .command(args)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("it starts");
        let mut said = String::new();
        let mut stderr = child.stderr.take().expect("piped");
        super::soon(stderr.read_to_string(&mut said))
            .await
            .expect("read");
        let status = super::soon(child.wait()).await.expect("ended");
        (status.success(), said)
    }
}

/// Runs the program as an owner whose home folder is `home` types it, with nothing of where the configuration
/// is.
pub async fn typed(home: &Path, args: &[&str]) -> std::process::Output {
    super::soon(typing(home, args).output())
        .await
        .expect("it runs")
}

/// The same, before it runs.
pub fn typing(home: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_foldbots-central"));
    command
        .args(args)
        .env_clear()
        .env("HOME", home)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    command
}

pub fn command(config: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_foldbots-central"));
    command
        .arg("--config")
        .arg(config)
        .args(args)
        .env_clear()
        .stdin(Stdio::null())
        .kill_on_drop(true);
    command
}

impl Process {
    /// Starts `command`, and waits until it listens or ends.
    pub async fn listening(mut command: Command) -> Self {
        let mut child = command.stdout(Stdio::piped()).spawn().expect("it starts");
        let stdout = child.stdout.take().expect("piped");
        let mut line = String::new();
        super::soon(BufReader::new(stdout).read_line(&mut line))
            .await
            .expect("read");
        let addr = line
            .trim_end()
            .strip_prefix("listening on ws://")
            .map(|addr| addr.parse().expect("an address"));
        Process { child, addr }
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr.expect("it listens")
    }

    pub fn signal(&self, signal: rustix::process::Signal) {
        let pid = self.child.id().expect("it runs");
        let pid = rustix::process::Pid::from_raw(pid as i32).expect("a pid");
        rustix::process::kill_process(pid, signal).expect("signalled");
    }
}
