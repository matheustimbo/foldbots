//! A disposable T3 Code server per test, on loopback, with a profile built from nothing.
//!
//! Nothing here reads the environment of the test process except `T3_BINS` and `T3_LAB_ROOT`.
//! Every `t3` process gets `HOME`, `TMPDIR`, and `T3CODE_HOME` inside the lab's own temporary
//! directory, a `PATH` of a few system tools and no provider binary, and a `SHELL` that reads no
//! profile, so T3 Code cannot find a provider through the login shell either.

#![allow(dead_code)]

use std::any::Any;
use std::ffi::OsString;
use std::fs;
use std::future::Future;
use std::net::TcpListener;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use t3_adapter::cli::{Scope, T3Cli, issue_session};
use t3_adapter::command::{
    Command as T3Command, DispatchMode, InteractionMode, MessageDispatch, ModelSelection,
    RuntimeMode, ThreadCreate,
};
use t3_adapter::ids::{CommandId, MessageId, ProjectId, ProviderInstanceId, ThreadId};
use t3_adapter::model::{Actor, CommandReceipt, CreationSource, ThreadProjection};
use t3_adapter::rpc::{CreateProject, DispatchCommand, GetThreadProjection};
use t3_adapter::secret::SessionToken;
use t3_adapter::{Endpoint, T3Client};

/// How long a test waits for any one answer from a server before it fails.
pub const WAIT: Duration = Duration::from_secs(15);

/// The most one scenario may take on one binary. A scenario that takes longer fails, and its lab
/// is cleaned up like after any other failure.
const SCENARIO_LIMIT: Duration = Duration::from_secs(240);

/// Awaits `future`, or fails the test once `WAIT` has passed, so a broken server fails a test
/// and does not hang it.
pub async fn within<T>(what: &str, future: impl Future<Output = T>) -> T {
    tokio::time::timeout(WAIT, future)
        .await
        .unwrap_or_else(|_| panic!("{what}: no answer within {WAIT:?}"))
}

/// The port of the owner's own T3 Code server. The lab never uses it.
const FORBIDDEN_PORT: u16 = 3773;

/// System tools a `t3` process may find in `PATH`. No provider CLI is on the list.
const TOOLS: &[&str] = &[
    "sh",
    "bash",
    "env",
    "git",
    "mktemp",
    "setsid",
    "fusermount3",
    "fusermount",
    "sleep",
    "head",
    "cat",
    "rm",
    "rmdir",
    "mkdir",
    "ls",
    "uname",
    "ps",
    "pgrep",
    "kill",
    "dirname",
    "basename",
    "readlink",
    "tr",
    "sed",
    "grep",
    "printenv",
    "id",
];

/// Stands in for the login shell T3 Code runs to read `PATH`. It runs the command without reading
/// any profile, so `PATH` stays the lab's.
const SHELL_SHIM: &str = "#!/bin/sh\n# Runs `-ilc <command>` without reading a profile.\nshift\nexec /bin/sh -c \"$1\"\n";

#[derive(Clone, Debug)]
pub struct Binary {
    pub label: String,
    pub path: PathBuf,
}

/// The binaries in `T3_BINS` (`label=path,label=path`). Without it the test fails and says how
/// to run it.
pub fn binaries() -> Vec<Binary> {
    let spec = std::env::var("T3_BINS").unwrap_or_default();
    let bins: Vec<Binary> = spec
        .split(',')
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            let (label, path) = entry
                .split_once('=')
                .unwrap_or_else(|| panic!("T3_BINS entry {entry:?} is not label=path"));
            Binary {
                label: label.trim().to_owned(),
                path: PathBuf::from(path.trim()),
            }
        })
        .collect();
    assert!(
        !bins.is_empty(),
        "T3_BINS is not set. These tests need real T3 Code binaries. Run: mise run contract"
    );
    bins
}

/// Runs a scenario once per binary, each in its own task. A failure names the binary's label. A
/// scenario that outlives `SCENARIO_LIMIT` is aborted, which drops and cleans its lab.
pub async fn each_binary<F, Fut>(scenario: F)
where
    F: Fn(Binary) -> Fut,
    Fut: Future<Output = ()> + Send + 'static,
{
    let mut failures = Vec::new();
    for bin in binaries() {
        let label = bin.label.clone();
        let version = bin.path.display().to_string();
        let mut task = tokio::spawn(scenario(bin));
        let reason = match tokio::time::timeout(SCENARIO_LIMIT, &mut task).await {
            Ok(Ok(())) => continue,
            Ok(Err(error)) if error.is_panic() => panic_text(error.into_panic()),
            Ok(Err(error)) => error.to_string(),
            Err(_) => {
                task.abort();
                let _ = task.await;
                format!("did not finish within {SCENARIO_LIMIT:?}")
            }
        };
        failures.push(format!("[{label}] ({version}) {reason}"));
    }
    assert!(
        failures.is_empty(),
        "failed on {} binary(ies):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

fn panic_text(payload: Box<dyn Any + Send>) -> String {
    match payload.downcast::<String>() {
        Ok(text) => *text,
        Err(payload) => payload
            .downcast::<&str>()
            .map(|text| (*text).to_owned())
            .unwrap_or_default(),
    }
}

/// Where every lab directory goes. `scripts/contract.sh` points it at one directory per run and
/// checks it is empty, unmounted, and unused afterwards.
fn lab_root() -> PathBuf {
    std::env::var_os("T3_LAB_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

/// One disposable T3 Code server and its profile.
pub struct Lab {
    pub bin: Binary,
    dir: PathBuf,
    server: Option<Child>,
    endpoint: Option<Endpoint>,
}

impl Lab {
    pub async fn start(bin: &Binary) -> Lab {
        fs::create_dir_all(lab_root()).expect("lab root");
        let dir = tempfile::Builder::new()
            .prefix("lab-")
            .tempdir_in(lab_root())
            .expect("lab directory")
            .keep();
        let mut lab = Lab {
            bin: bin.clone(),
            dir,
            server: None,
            endpoint: None,
        };
        lab.prepare();
        lab.serve().await;
        lab
    }

    fn prepare(&self) {
        let bin = self.dir.join("bin");
        fs::create_dir_all(&bin).expect("bin");
        for tool in TOOLS {
            let source = Path::new("/usr/bin").join(tool);
            if source.exists() {
                symlink(&source, bin.join(tool)).expect("tool link");
            }
        }
        let shell = self.dir.join("shell");
        fs::create_dir_all(&shell).expect("shell dir");
        let shim = shell.join("sh");
        fs::write(&shim, SHELL_SHIM).expect("shell shim");
        fs::set_permissions(&shim, fs::Permissions::from_mode(0o700)).expect("shim mode");
        fs::create_dir_all(self.profile()).expect("profile");
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn profile(&self) -> PathBuf {
        self.dir.join("profile")
    }

    /// The whole environment of every `t3` process the lab starts.
    fn env(&self) -> Vec<(&'static str, OsString)> {
        vec![
            ("HOME", self.dir.clone().into()),
            ("TMPDIR", self.dir.clone().into()),
            ("PATH", self.dir.join("bin").into()),
            ("SHELL", self.dir.join("shell/sh").into()),
            ("LANG", "C.UTF-8".into()),
            ("T3CODE_HOME", self.profile().into()),
            ("T3CODE_NO_BROWSER", "1".into()),
            ("DO_NOT_TRACK", "1".into()),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
        ]
    }

    /// The `t3` command line against this lab's profile.
    pub fn cli(&self) -> T3Cli {
        self.env().into_iter().fold(
            T3Cli::new(&self.bin.path, self.profile()),
            |cli, (key, value)| cli.var(key, value),
        )
    }

    async fn serve(&mut self) {
        let port = free_port();
        let mut command = Command::new(&self.bin.path);
        command
            .args([
                "serve",
                "--host",
                "127.0.0.1",
                "--port",
                &port.to_string(),
                "--no-browser",
                "--base-dir",
            ])
            .arg(self.profile())
            .env_clear()
            .envs(self.env())
            .current_dir(&self.dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0);
        let child = command.spawn().expect("start t3 serve");
        self.server = Some(child);
        let endpoint = Endpoint::parse(&format!("http://127.0.0.1:{port}")).expect("endpoint");
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(status) = self
                .server
                .as_mut()
                .and_then(|c| c.try_wait().ok().flatten())
            {
                panic!("t3 serve exited early with {status}");
            }
            if t3_adapter::environment(&endpoint).await.is_ok() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "t3 serve did not answer within 60 s"
            );
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        self.endpoint = Some(endpoint);
    }

    pub fn endpoint(&self) -> Endpoint {
        self.endpoint.clone().expect("server is running")
    }

    pub async fn session(&self, scopes: &[Scope]) -> SessionToken {
        issue_session(&self.cli(), scopes, Duration::from_secs(30 * 60))
            .await
            .expect("issue session")
    }

    pub async fn client(&self, scopes: &[Scope]) -> T3Client {
        within(
            "connect",
            T3Client::connect(&self.endpoint(), &self.session(scopes).await),
        )
        .await
        .expect("connect")
    }

    /// A client that reads and operates, the scopes of an ordinary app session.
    pub async fn operator(&self) -> T3Client {
        self.client(&[Scope::OrchestrationRead, Scope::OrchestrationOperate])
            .await
    }

    fn server_group(&self) -> Option<u32> {
        self.server.as_ref().map(Child::id)
    }

    /// SIGTERM to the server's process group, then SIGKILL if it is still there after 4 s.
    pub async fn stop(&mut self) {
        if let Some(group) = self.server_group() {
            signal_group(group, "TERM");
            let deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < deadline && !self.server_exited() {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            signal_group(group, "KILL");
        }
        self.reap();
        sweep(&self.dir);
    }

    /// SIGKILL to the server's process group, with no chance to tidy up.
    pub fn kill(&mut self) {
        if let Some(group) = self.server_group() {
            signal_group(group, "KILL");
        }
        self.reap();
    }

    /// SIGSTOP to the server's process group: the sockets stay open and nothing answers.
    pub fn freeze(&self) {
        if let Some(group) = self.server_group() {
            signal_group(group, "STOP");
        }
    }

    pub async fn restart(&mut self) {
        self.stop().await;
        self.serve().await;
    }

    fn server_exited(&mut self) -> bool {
        self.server
            .as_mut()
            .is_none_or(|child| child.try_wait().ok().flatten().is_some())
    }

    fn reap(&mut self) {
        if let Some(mut child) = self.server.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.endpoint = None;
    }

    /// Stops the server, removes everything, and fails if anything of the lab is left.
    pub async fn finish(mut self) {
        self.stop().await;
        let left = leftovers(&self.dir);
        assert!(left.is_empty(), "the lab left {left:?} behind");
        let removed = fs::remove_dir_all(&self.dir);
        assert!(
            removed.is_ok() && !self.dir.exists(),
            "the lab directory {} remains: {removed:?}",
            self.dir.display()
        );
    }
}

impl Drop for Lab {
    /// Runs on every exit path, a panic included.
    fn drop(&mut self) {
        if let Some(group) = self.server_group() {
            signal_group(group, "KILL");
        }
        self.reap();
        sweep(&self.dir);
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn free_port() -> u16 {
    loop {
        let port = TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .map(|address| address.port())
            .expect("free port");
        if port != FORBIDDEN_PORT {
            return port;
        }
    }
}

fn signal_group(group: u32, signal: &str) {
    let _ = Command::new("/usr/bin/kill")
        .args(["-s", signal, "--", &format!("-{group}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// What a directory still holds once its server is gone: processes that name it in their command
/// line or environment, and mounts under it.
pub fn leftovers(dir: &Path) -> Vec<String> {
    let inside = format!("{}/", dir.display());
    let exact = format!("={}\0", dir.display());
    let me = std::process::id().to_string();
    let mut found = Vec::new();
    for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let pid = entry.file_name().to_string_lossy().into_owned();
        if !pid.bytes().all(|b| b.is_ascii_digit()) || pid == me {
            continue;
        }
        let cmdline = fs::read(entry.path().join("cmdline")).unwrap_or_default();
        let environ = fs::read(entry.path().join("environ")).unwrap_or_default();
        let cmdline = String::from_utf8_lossy(&cmdline).replace('\0', " ");
        let environ = String::from_utf8_lossy(&environ);
        if cmdline.contains(&inside)
            || environ.contains(&format!("={inside}"))
            || environ.contains(&exact)
        {
            found.push(format!(
                "process {pid}: {}",
                cmdline.chars().take(120).collect::<String>()
            ));
        }
    }
    for mount in mounts_under(dir) {
        found.push(format!("mount {mount}"));
    }
    found
}

fn mounts_under(dir: &Path) -> Vec<String> {
    let inside = format!("{}/", dir.display());
    fs::read_to_string("/proc/mounts")
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split(' ').nth(1))
        .filter(|mount| mount.starts_with(&inside))
        .map(str::to_owned)
        .collect()
}

/// `fusermount3` where FUSE 3 is installed, `fusermount` otherwise.
fn fusermount() -> &'static str {
    [
        "/usr/bin/fusermount3",
        "/bin/fusermount3",
        "/usr/bin/fusermount",
        "/bin/fusermount",
    ]
    .into_iter()
    .find(|path| Path::new(path).exists())
    .unwrap_or("fusermount")
}

/// Unmounts what the installed `t3` left under `dir` and stops the processes that still name it,
/// such as the AppImage's two `--appimage-mount` helpers.
fn sweep(dir: &Path) {
    for _ in 0..3 {
        for mount in mounts_under(dir) {
            let _ = Command::new(fusermount())
                .args(["-uz", &mount])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let pids: Vec<String> = leftovers(dir)
            .into_iter()
            .filter_map(|line| {
                line.strip_prefix("process ")
                    .and_then(|rest| rest.split(':').next())
                    .map(str::to_owned)
            })
            .collect();
        if pids.is_empty() && mounts_under(dir).is_empty() {
            return;
        }
        for signal in ["HUP", "KILL"] {
            for pid in &pids {
                let _ = Command::new("/usr/bin/kill")
                    .args(["-s", signal, pid])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }
}

/// The model selection every lab thread names. No provider binary is reachable from a lab, so a
/// run that does start fails without calling any model.
pub fn model() -> ModelSelection {
    ModelSelection {
        instance_id: ProviderInstanceId::new("codex"),
        model: "gpt-5.4".into(),
    }
}

pub async fn dispatch(client: &T3Client, command: T3Command) -> CommandReceipt {
    client
        .call(DispatchCommand {
            command_id: CommandId::random(),
            command,
        })
        .await
        .expect("dispatch command")
}

/// A project in the lab and one thread in it.
pub async fn project_and_thread(lab: &Lab, client: &T3Client) -> (ProjectId, ThreadId) {
    let project = client
        .call(CreateProject {
            project_id: ProjectId::random(),
            command_id: CommandId::random(),
            title: "Lab".into(),
            workspace_root: lab.dir().join("workspace"),
            create_workspace_root_if_missing: true,
            default_model_selection: model(),
        })
        .await
        .expect("create project");
    let thread = new_thread(client, &project.id).await;
    (project.id, thread)
}

pub async fn new_thread(client: &T3Client, project: &ProjectId) -> ThreadId {
    let thread_id = ThreadId::random();
    dispatch(
        client,
        T3Command::ThreadCreate(ThreadCreate {
            thread_id: thread_id.clone(),
            project_id: project.clone(),
            title: "Lab thread".into(),
            model_selection: model(),
            runtime_mode: RuntimeMode::FullAccess,
            interaction_mode: InteractionMode::Default,
            branch: None,
            worktree_path: None,
            created_by: Actor::User,
            creation_source: CreationSource::Web,
        }),
    )
    .await;
    thread_id
}

/// A message stored without starting its run.
pub fn deferred(thread: &ThreadId, text: &str) -> MessageDispatch {
    MessageDispatch {
        thread_id: thread.clone(),
        message_id: MessageId::random(),
        text: text.into(),
        attachments: vec![],
        created_by: Actor::User,
        creation_source: CreationSource::Web,
        dispatch_mode: DispatchMode::DeferStart,
        fresh_context: None,
    }
}

pub async fn projection(client: &T3Client, thread: &ThreadId) -> ThreadProjection {
    client
        .call(GetThreadProjection::messages(thread.clone()))
        .await
        .expect("thread projection")
}

/// A word no other test uses, so a search finds only what this test wrote.
pub fn marker(prefix: &str) -> String {
    format!("{prefix}{}", &uuid_hex()[..10])
}

fn uuid_hex() -> String {
    ThreadId::random().as_str().replace('-', "")
}
