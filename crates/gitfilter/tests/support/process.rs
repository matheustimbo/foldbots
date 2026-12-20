//! The filter as a process, and waiting on processes and mounts.

#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::*;

/// The filter as the launcher runs it: a child process that prints one line when ready.
pub struct Filter {
    child: Option<Child>,
    pub mnt: PathBuf,
}

impl Filter {
    pub fn start(project: &Path, botgit: &Path, mnt: &Path, protect: &[&str]) -> Filter {
        Filter::start_with(Command::new(BIN), project, botgit, mnt, protect)
    }

    pub fn start_with(
        cmd: Command,
        project: &Path,
        botgit: &Path,
        mnt: &Path,
        protect: &[&str],
    ) -> Filter {
        let mut child = spawn_with(cmd, project, botgit, mnt, protect);
        let ready = read_first_line(&mut child, Duration::from_secs(20));
        match ready {
            Some(line) => assert_eq!(line, format!("ready {}", mnt.display())),
            None => {
                let _ = child.kill();
                let out = child.wait_with_output().unwrap();
                panic!(
                    "the filter did not get ready: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
        assert!(
            mounted(mnt),
            "ready, but nothing is mounted at {}",
            mnt.display()
        );
        Filter {
            child: Some(child),
            mnt: mnt.to_path_buf(),
        }
    }

    pub fn pid(&self) -> i32 {
        self.child.as_ref().map(|c| c.id() as i32).unwrap()
    }

    /// A clean stop: SIGTERM, then the process exits 0 with nothing left mounted.
    pub fn stop(mut self) {
        let mut child = self.child.take().unwrap();
        signal(&child, rustix::process::Signal::TERM);
        let status = wait_for(&mut child, Duration::from_secs(20))
            .expect("the filter did not stop on SIGTERM");
        let mut err = String::new();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut err)
            .unwrap();
        assert!(status.success(), "the filter exited with {status}: {err}");
        assert!(!mounted(&self.mnt), "still mounted after a clean stop");
    }

    /// The child process, for tests that watch how it ends.
    pub fn take(mut self) -> Child {
        self.child.take().unwrap()
    }

    /// SIGKILL. Returns once the process is gone, without waiting for the mount to go.
    pub fn kill(mut self) {
        let mut child = self.child.take().unwrap();
        signal(&child, rustix::process::Signal::KILL);
        wait_for(&mut child, Duration::from_secs(20)).expect("the filter did not die on SIGKILL");
    }
}

impl Drop for Filter {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = Command::new("fusermount3")
                .arg("-uz")
                .arg(&self.mnt)
                .status();
        }
    }
}

pub fn spawn(project: &Path, botgit: &Path, mnt: &Path, protect: &[&str]) -> Child {
    spawn_with(Command::new(BIN), project, botgit, mnt, protect)
}

pub fn spawn_with(
    mut cmd: Command,
    project: &Path,
    botgit: &Path,
    mnt: &Path,
    protect: &[&str],
) -> Child {
    cmd.arg("--project")
        .arg(project)
        .arg("--bot-git")
        .arg(botgit)
        .arg("--mount")
        .arg(mnt);
    for path in protect {
        cmd.arg("--protect").arg(path);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

/// Runs the filter expecting it to refuse to start: its exit status and stderr. A filter that
/// starts instead is stopped, and the test fails.
pub fn refused(project: &Path, botgit: &Path, mnt: &Path) -> (ExitStatus, String) {
    refused_with(Command::new(BIN), project, botgit, mnt)
}

/// [`refused`], starting the filter through `cmd`.
pub fn refused_with(
    cmd: Command,
    project: &Path,
    botgit: &Path,
    mnt: &Path,
) -> (ExitStatus, String) {
    let mut child = spawn_with(cmd, project, botgit, mnt, &[]);
    if wait_for(&mut child, Duration::from_secs(10)).is_none() {
        signal(&child, rustix::process::Signal::TERM);
        if wait_for(&mut child, Duration::from_secs(10)).is_none() {
            let _ = child.kill();
        }
        let out = child.wait_with_output().unwrap();
        let _ = Command::new("fusermount3").arg("-uz").arg(mnt).status();
        panic!(
            "the filter started where it must refuse: {}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
    let out = child.wait_with_output().unwrap();
    assert!(
        out.stdout.is_empty(),
        "printed {}",
        String::from_utf8_lossy(&out.stdout)
    );
    (
        out.status,
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

pub fn read_first_line(child: &mut Child, timeout: Duration) -> Option<String> {
    let stdout = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(stdout).read_line(&mut line);
        let _ = tx.send(line);
    });
    let line = rx.recv_timeout(timeout).ok()?;
    (!line.is_empty()).then(|| line.trim_end().to_string())
}

pub fn signal(child: &Child, sig: rustix::process::Signal) {
    let pid = rustix::process::Pid::from_raw(child.id() as i32).unwrap();
    rustix::process::kill_process(pid, sig).unwrap();
}

pub fn wait_for(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return Some(status);
        }
        if Instant::now() > deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Whether `/proc/self/mountinfo` lists a mount at this path.
pub fn mounted(path: &Path) -> bool {
    let path = path.to_string_lossy().replace(' ', "\\040");
    fs::read_to_string("/proc/self/mountinfo")
        .unwrap()
        .lines()
        .any(|line| line.split(' ').nth(4) == Some(path.as_str()))
}

/// Waits until `check` holds, for up to `timeout`.
pub fn eventually(timeout: Duration, mut check: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if check() {
            return true;
        }
        if Instant::now() > deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Processes whose command line names `path`.
pub fn processes_naming(path: &Path) -> Vec<String> {
    let needle = path.as_os_str().as_encoded_bytes().to_vec();
    let mut found = Vec::new();
    for entry in fs::read_dir("/proc").unwrap().flatten() {
        let name = entry.file_name();
        if !name.as_encoded_bytes().iter().all(u8::is_ascii_digit) {
            continue;
        }
        let Ok(cmdline) = fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        if cmdline
            .windows(needle.len())
            .any(|w| w == needle.as_slice())
        {
            found.push(String::from_utf8_lossy(&cmdline).replace('\0', " "));
        }
    }
    found
}

/// Runs `script` with `sh -e` where `$CF` is an empty folder on a filesystem with casefold
/// support: in the folder `FOLDBOTS_GITFILTER_CASEFOLD` names when the host prepared one (CI does,
/// on an ext4 image, for kernels older than 6.13), or else on a tmpfs with casefold mounted in a
/// user namespace, where the script also runs. `$BIN` is the filter, `$G` the lab's bot git
/// directory and `$MNT` its mount point.
pub fn in_casefold(lab: &Lab, script: &str) -> std::process::Output {
    let prepared = std::env::var_os("FOLDBOTS_GITFILTER_CASEFOLD");
    let held = prepared
        .as_ref()
        .map(|dir| tempfile::tempdir_in(dir).unwrap());
    let mut cmd = match &held {
        Some(cf) => {
            let mut cmd = Command::new("sh");
            cmd.args(["-ec", script]).env("CF", cf.path());
            cmd
        }
        None => {
            let cf = lab.root.join("cf");
            fs::create_dir_all(&cf).unwrap();
            let mut cmd = Command::new("unshare");
            let script = format!("mount -t tmpfs -o casefold none \"$CF\"\n{script}");
            cmd.args(["-Urm", "sh", "-ec", &script]).env("CF", cf);
            cmd
        }
    };
    let out = cmd
        .env("BIN", BIN)
        .env("G", &lab.botgit)
        .env("MNT", &lab.mnt)
        // The caller's PATH, like every other start of the filter: the daemon finds
        // `fusermount3` on it, and CI puts a newer one ahead of the system's.
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !err.lines().any(|l| ["unshare:", "mount:", "chattr:"]
            .iter()
            .any(|p| l.starts_with(p))),
        "the casefold tests need unprivileged user namespaces and tmpfs with casefold (Linux 6.13 \
         or later). On Ubuntu: sudo sysctl kernel.apparmor_restrict_unprivileged_userns=0. On an \
         older kernel, set FOLDBOTS_GITFILTER_CASEFOLD to a folder on an ext4 filesystem made with \
         `mkfs.ext4 -O casefold`. It said: {err}"
    );
    out
}

/// Runs `script` with `sh -e` as root of a new user and mount namespace, where it may bind-mount
/// folders of the lab: `BIN`, `L` (the lab's root), `P` (the project) and `MNT` are set.
pub fn unshared(lab: &Lab, script: &str) -> std::process::Output {
    let out = Command::new("unshare")
        .args(["-Urm", "sh", "-ec", script])
        .env_clear()
        .env("BIN", BIN)
        .env("L", &lab.root)
        .env("P", &lab.project)
        .env("MNT", &lab.mnt)
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !err.lines()
            .any(|l| l.starts_with("unshare:") || l.starts_with("mount:")),
        "this test needs unprivileged user namespaces. It said: {err}"
    );
    out
}
