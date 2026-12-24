//! A disposable T3 Code server per test, on loopback, with a profile built from nothing.
//!
//! Nothing here reads the environment of the test process except `T3_BINS` and `T3_LAB_ROOT`.
//! Every `t3` process gets `HOME`, `TMPDIR`, and `T3CODE_HOME` inside the lab's own temporary
//! directory, a `PATH` of a few system tools and no provider binary, and a `SHELL` that reads no
//! profile, so T3 Code cannot find a provider through the login shell either.
//!
//! That setup can fail open: when the `SHELL` stand-in returns no `PATH`, T3 Code tries the
//! user's shell from `/etc/passwd` and `/bin/bash`, which read the real profile, and then adds
//! `/usr/local/bin`. No user-level means closes those paths for the installed AppImage, so the
//! lab watches instead. It fails a test when T3 Code reports a provider it resolved, and when any
//! process of the lab runs an executable that is not T3 Code's own, a shell, or one of `TOOLS`.
//!
//! A scripted lab adds one provider instance, `SCRIPTED_INSTANCE`, whose binary is a shell script
//! the lab writes outside `PATH`. It stands in for the Codex app server so T3 Code raises real
//! requests without a model. The guard tells it from a real provider in two ways. T3 Code may
//! report that one instance installed and no other. And the script runs as a shell that uses only
//! `TOOLS`, so the process watch still fails the test on anything else it starts, a real `codex`
//! or `claude` included, since both are wrappers that exec a binary outside the allowed set.

#![allow(dead_code)]

use std::any::Any;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::future::Future;
use std::net::TcpListener;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use t3_adapter::cli::{Scope, T3Cli, issue_session};
use t3_adapter::command::{
    Command as T3Command, DispatchMode, InteractionMode, MessageDispatch, ModelSelection,
    RuntimeMode, ThreadCreate,
};
use t3_adapter::ids::{CommandId, MessageId, ProjectId, ProviderInstanceId, ThreadId};
use t3_adapter::model::{
    Actor, CommandReceipt, CreationSource, ProviderInstance, ProviderInstanceConfig,
    ThreadProjection,
};
use t3_adapter::rpc::{
    CreateProject, DispatchCommand, GetThreadProjection, Rpc, SettingsPatch, UpdateSettings,
};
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

/// Git's own copies of itself, by distribution. A name that does not exist is dropped.
const GIT_CORE: &[&str] = &["/usr/lib/git-core/git", "/usr/libexec/git-core/git"];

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

/// Stands in for the login shell T3 Code runs to read `PATH`. It runs its last argument, the
/// command, whatever flags come before it, and reads no profile, so `PATH` stays the lab's.
pub const SHELL_SHIM: &str = "#!/bin/sh\nfor command; do :; done\nexec /bin/sh -c \"$command\"\n";

/// Provider CLIs of the lab's own making. T3 Code finds one in `PATH` as `codex` and starts it.
/// The guard's own tests use them to see the guard fire. This one only waits.
pub const WAITING_PROVIDER: &str = "#!/bin/sh\nexec /usr/bin/tail -f /dev/null\n";

/// Answers any arguments with a version and exits at once, faster than the process watch looks.
pub const ANSWERING_PROVIDER: &str = "#!/bin/sh\necho 'codex-cli 0.130.0'\n";

/// A Codex app server of the lab's own making, a shell script that calls no model. A scripted lab
/// gives it to T3 Code as the binary of one provider instance, `SCRIPTED_INSTANCE`.
pub const SCRIPTED_CODEX: &str = include_str!("scripted_codex.sh");

/// The provider instance a scripted lab adds, whose binary is the lab's own script.
pub const SCRIPTED_INSTANCE: &str = "codex_lab";

/// Shells T3 Code and the installed `t3` wrapper run. They are allowed in the lab.
const SHELLS: &[&str] = &[
    "/bin/sh",
    "/usr/bin/sh",
    "/bin/bash",
    "/usr/bin/bash",
    "/usr/bin/dash",
];

/// How long T3 Code may take to settle its provider status after it starts.
const PROVIDER_STATUS_LIMIT: Duration = Duration::from_secs(30);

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
    watch: ProcessWatch,
    /// The provider stand-in the guard's own tests put in `PATH` as `codex`.
    stand_in: Option<&'static str>,
    /// The script a scripted lab gives T3 Code as the binary of `SCRIPTED_INSTANCE`.
    scripted: Option<&'static str>,
    /// Set only by the guard's own tests: the guard must fire, and the lab must not fail for it.
    guard_test: bool,
    /// Whether `SCRIPTED_INSTANCE` is in T3 Code's settings yet.
    scripted_installed: bool,
    /// Every provider status check the lab made, in order.
    status_checks: Mutex<Vec<StatusCheck>>,
    /// Provider instances whose binary is a stand-in the test itself wrote, of shell builtins
    /// and the lab's tools: allowed to resolve, like the scripted one.
    stand_in_instances: Mutex<Vec<String>>,
}

/// One provider status check: what T3 Code listed once it settled, and the instances the guard
/// reported for it.
#[derive(Clone, Debug)]
pub struct StatusCheck {
    pub listed: Vec<ProviderStatus>,
    pub reported: Vec<String>,
}

impl Lab {
    pub async fn start(bin: &Binary) -> Lab {
        Self::start_inner(bin, None, None, false, &[]).await
    }

    /// A lab where `programs` may run too: those that confine a provider.
    pub async fn start_with_programs(bin: &Binary, programs: &[PathBuf]) -> Lab {
        Self::start_inner(bin, None, None, false, programs).await
    }

    /// A lab whose `PATH` holds `stand_in` as a harmless `codex`, to see the provider guard fire.
    pub async fn start_with_provider_stand_in(bin: &Binary, stand_in: &'static str) -> Lab {
        Self::start_inner(bin, Some(stand_in), None, true, &[]).await
    }

    /// A lab with one more provider instance, `SCRIPTED_INSTANCE`, whose binary is `script`, a
    /// file the lab writes outside `PATH`. The guard allows that instance to be installed and
    /// nothing else: every other provider must stay unresolved, and every process must still run
    /// an allowed executable, so the script may use only the shell and `TOOLS`.
    pub async fn start_with_scripted_provider(bin: &Binary, script: &'static str) -> Lab {
        Self::start_inner(bin, None, Some(script), false, &[]).await
    }

    /// A lab for the guard's own tests, with a `codex` stand-in in `PATH`, a scripted provider,
    /// or both. The test expects the guard to fire, so the lab fails if it does not.
    pub async fn start_guard_test(
        bin: &Binary,
        stand_in: Option<&'static str>,
        scripted: Option<&'static str>,
    ) -> Lab {
        Self::start_inner(bin, stand_in, scripted, true, &[]).await
    }

    async fn start_inner(
        bin: &Binary,
        stand_in: Option<&'static str>,
        scripted: Option<&'static str>,
        guard_test: bool,
        programs: &[PathBuf],
    ) -> Lab {
        fs::create_dir_all(lab_root()).expect("lab root");
        let dir = tempfile::Builder::new()
            .prefix("lab-")
            .tempdir_in(lab_root())
            .expect("lab directory")
            .keep();
        let watch = ProcessWatch::start(&dir, &bin.path, programs);
        let mut lab = Lab {
            bin: bin.clone(),
            dir,
            server: None,
            endpoint: None,
            watch,
            stand_in,
            scripted,
            guard_test,
            scripted_installed: false,
            status_checks: Mutex::new(Vec::new()),
            stand_in_instances: Mutex::new(Vec::new()),
        };
        lab.prepare();
        lab.serve().await;
        if lab.scripted.is_some() {
            lab.install_scripted_provider().await;
            lab.scripted_installed = true;
            lab.check_provider_status().await;
            lab.assert_no_provider();
        }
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
        if let Some(script) = self.stand_in {
            let stand_in = bin.join("codex");
            fs::write(&stand_in, script).expect("provider stand-in");
            fs::set_permissions(&stand_in, fs::Permissions::from_mode(0o700))
                .expect("stand-in mode");
        }
        if let Some(script) = self.scripted {
            let provider = self.scripted_dir();
            fs::create_dir_all(provider.join("home")).expect("scripted provider dir");
            let binary = provider.join("codex");
            fs::write(&binary, script).expect("scripted provider");
            fs::set_permissions(&binary, fs::Permissions::from_mode(0o700))
                .expect("scripted provider mode");
        }
        fs::create_dir_all(self.profile()).expect("profile");
    }

    /// Where a scripted lab keeps its provider script, its home, and what the script recorded.
    pub fn scripted_dir(&self) -> PathBuf {
        self.dir.join("provider")
    }

    /// The files the scripted provider wrote that hold a credential, by name only. T3 Code sends
    /// the Codex app server an `Authorization` header for its own MCP server.
    pub fn scripted_files_holding_a_credential(&self) -> Vec<PathBuf> {
        let script = self.scripted_dir().join("codex");
        let mut found = Vec::new();
        let mut dirs = vec![self.scripted_dir()];
        while let Some(dir) = dirs.pop() {
            for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path != script
                    && fs::read(&path).is_ok_and(|bytes| {
                        let text = String::from_utf8_lossy(&bytes);
                        text.contains("Authorization") || text.contains("Bearer")
                    })
                {
                    found.push(path);
                }
            }
        }
        found
    }

    /// What the scripted provider did not expect, one line each. It names methods and ids, never
    /// what a line held.
    pub fn scripted_unexpected(&self) -> Vec<String> {
        fs::read_to_string(self.scripted_dir().join("unexpected.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// What the scripted provider noted of each line T3 Code sent it, in order: the method of a
    /// request or notification, and the id and result of an answer to one of its own asks.
    pub fn scripted_received(&self) -> Vec<serde_json::Value> {
        fs::read_to_string(self.scripted_dir().join("received.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    async fn install_scripted_provider(&self) {
        let admin = self
            .client(&[
                Scope::OrchestrationRead,
                Scope::SettingsWrite,
                Scope::ProvidersManage,
            ])
            .await;
        let instance = ProviderInstance {
            driver: "codex".into(),
            enabled: true,
            config: Some(ProviderInstanceConfig {
                binary_path: Some(self.scripted_dir().join("codex")),
                home_path: Some(self.scripted_dir().join("home")),
                ..ProviderInstanceConfig::default()
            }),
            extra: serde_json::Map::new(),
        };
        let patch = SettingsPatch {
            provider_instances: Some(BTreeMap::from([(
                ProviderInstanceId::new(SCRIPTED_INSTANCE),
                instance,
            )])),
        };
        within(
            "install the scripted provider",
            admin.call(UpdateSettings {
                patch,
                ..UpdateSettings::default()
            }),
        )
        .await
        .expect("server.updateSettings");
    }

    /// Whether this provider is the lab's own scripted one, the only one allowed to resolve.
    fn is_scripted(&self, provider: &ProviderStatus) -> bool {
        (self.scripted.is_some() && provider.instance_id == SCRIPTED_INSTANCE)
            || self
                .stand_in_instances
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .any(|id| provider.instance_id == id.as_str())
    }

    /// Lets the provider instance `id`, whose binary is a stand-in the test wrote, resolve.
    pub fn allow_stand_in_instance(&self, id: &str) {
        self.stand_in_instances
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(id.to_owned());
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
        self.serve_on(free_port()).await;
    }

    async fn serve_on(&mut self, port: u16) {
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
            let error = match t3_adapter::environment(&endpoint).await {
                Ok(_) => break,
                Err(error) => error,
            };
            assert!(
                Instant::now() < deadline,
                "t3 serve did not answer within 60 s. Last answer: {error}"
            );
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        self.endpoint = Some(endpoint);
        self.check_provider_status().await;
        self.assert_no_provider();
    }

    /// Waits until T3 Code has settled the status of every provider, and records each provider it
    /// resolved. A status that does not settle is recorded too: the guard fails closed. Once the
    /// scripted instance is in the settings, the check also waits until T3 Code has checked it,
    /// so the guard judges a list that holds it.
    async fn check_provider_status(&self) {
        let client = self.client(&[Scope::OrchestrationRead]).await;
        let deadline = Instant::now() + PROVIDER_STATUS_LIMIT;
        loop {
            let config = within("server.getConfig", client.call(GetServerConfig {}))
                .await
                .expect("server.getConfig");
            let scripted_checked = !self.scripted_installed
                || config
                    .providers
                    .iter()
                    .any(|p| p.instance_id == SCRIPTED_INSTANCE && (p.installed || p.settled()));
            let others: Vec<ProviderStatus> = config
                .providers
                .iter()
                .filter(|p| !self.is_scripted(p))
                .cloned()
                .collect();
            let resolved: Vec<&ProviderStatus> = others.iter().filter(|p| p.installed).collect();
            let settled = providers_settled(&others);
            let timed_out = Instant::now() >= deadline;
            if (!resolved.is_empty() || settled) && scripted_checked || timed_out {
                for provider in &resolved {
                    self.watch
                        .record(format!("T3 Code resolved provider {provider:?}"));
                }
                if resolved.is_empty() && !(settled && scripted_checked) {
                    self.watch.record(format!(
                        "provider status did not settle within {PROVIDER_STATUS_LIMIT:?}: {:?}",
                        config.providers
                    ));
                }
                self.status_checks
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(StatusCheck {
                        listed: config.providers.clone(),
                        reported: resolved.iter().map(|p| p.instance_id.clone()).collect(),
                    });
                return;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    /// Every provider status check the lab has made, in order.
    pub fn status_checks(&self) -> Vec<StatusCheck> {
        self.status_checks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Fails the test if a provider was resolved or a provider process ran in this lab. Runs
    /// before anything is stopped, so the evidence is still there.
    fn assert_no_provider(&self) {
        if self.guard_test {
            return;
        }
        let seen = self.watch.seen();
        assert!(
            seen.is_empty(),
            "a provider ran in the lab. The lab must start no provider:\n{}",
            seen.join("\n")
        );
    }

    /// What the provider guard has seen so far, once it has seen anything or after `WAIT`.
    pub async fn provider_evidence(&self) -> Vec<String> {
        let deadline = Instant::now() + WAIT;
        while self.watch.seen().is_empty() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        self.watch.seen()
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

    /// A session's token as text, for a file of the lab's.
    pub async fn session_text(&self, scopes: &[Scope]) -> String {
        let mut args = vec!["auth", "session", "issue", "--token-only", "--ttl", "30m"];
        for scope in scopes {
            args.extend(["--scope", scope.as_str()]);
        }
        let output = within("t3 auth session issue", self.cli().command(&args).output())
            .await
            .expect("t3 auth session issue runs");
        assert!(output.status.success(), "t3 auth session issue failed");
        let token = String::from_utf8(output.stdout).expect("token is UTF-8");
        token.trim().to_owned()
    }

    /// A WebSocket to this lab's server without the adapter, for the frames the adapter hides.
    pub async fn raw_socket(&self, scopes: &[Scope]) -> RawSocket {
        let token = self.session_text(scopes).await;
        let base = self.endpoint().url().clone();
        let answer: serde_json::Value = within(
            "websocket ticket",
            reqwest::Client::builder()
                .no_proxy()
                .build()
                .expect("http client")
                .post(base.join("/api/auth/websocket-ticket/rpc").expect("url"))
                .bearer_auth(token)
                .send(),
        )
        .await
        .expect("ticket request")
        .bytes()
        .await
        .ok()
        .and_then(|body| serde_json::from_slice(&body).ok())
        .expect("ticket answer");
        let mut url = base.join("/ws").expect("url");
        let _ = url.set_scheme("ws");
        url.query_pairs_mut()
            .append_pair("orchestrationProtocol", "2")
            .append_pair("clientSurface", "web")
            .append_pair("wsTicket", answer["ticket"].as_str().expect("ticket"));
        within("websocket", tokio_tungstenite::connect_async(url.as_str()))
            .await
            .expect("websocket")
            .0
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
        self.assert_no_provider();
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
        self.assert_no_provider();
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

    /// The server goes on after [`Lab::freeze`], and reads what came meanwhile.
    pub fn thaw(&self) {
        if let Some(group) = self.server_group() {
            signal_group(group, "CONT");
        }
    }

    /// Starts the server again after [`Lab::kill`], where it was. What else runs in the lab goes on:
    /// [`Lab::restart`] ends all of it.
    pub async fn serve_again(&mut self, endpoint: &Endpoint) {
        self.serve_on(endpoint.url().port().expect("a port")).await;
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
        if self.server.is_some() {
            self.check_provider_status().await;
        }
        self.stop().await;
        self.watch.stop();
        let unexpected = self.scripted_unexpected();
        assert!(
            unexpected.is_empty(),
            "the scripted provider saw what it did not expect:\n{}",
            unexpected.join("\n")
        );
        if self.guard_test {
            assert!(
                !self.watch.seen().is_empty(),
                "a guard test ran, and the guard saw nothing"
            );
        }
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
        self.watch.stop();
        if let Some(group) = self.server_group() {
            signal_group(group, "KILL");
        }
        self.reap();
        sweep(&self.dir);
        let _ = fs::remove_dir_all(&self.dir);
    }
}

pub type RawSocket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Sends one frame on a raw socket.
pub async fn send_frame(socket: &mut RawSocket, frame: serde_json::Value) {
    use futures_util::SinkExt;
    socket
        .send(tokio_tungstenite::tungstenite::Message::text(
            frame.to_string(),
        ))
        .await
        .expect("send frame");
}

/// Sends one request on a raw socket, its payload as the text given, and returns the text of the
/// message that holds its answer: the bytes T3 Code wrote, before any decoder.
pub async fn call_as_text(socket: &mut RawSocket, id: u32, tag: &str, payload: &str) -> String {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    let request = format!(
        r#"{{"_tag":"Request","id":"{id}","tag":"{tag}","payload":{payload},"headers":[]}}"#
    );
    socket.send(Message::text(request)).await.expect("send");
    let id = id.to_string();
    loop {
        let message = within("an answer", socket.next())
            .await
            .expect("socket open")
            .expect("socket readable");
        let Message::Text(text) = message else {
            continue;
        };
        let read = serde_json::from_str(&text).expect("frame is JSON");
        let frames = match read {
            serde_json::Value::Array(frames) => frames,
            frame => vec![frame],
        };
        if let Some(exit) = frames
            .iter()
            .find(|f| f["_tag"] == "Exit" && f["requestId"] == id.as_str())
        {
            assert!(exit["exit"]["_tag"] == "Success", "T3 Code refused {tag}");
            return text.to_string();
        }
    }
}

/// The frames of the next text message on a raw socket.
pub async fn next_frames(socket: &mut RawSocket) -> Vec<serde_json::Value> {
    use futures_util::StreamExt;
    loop {
        let message = within("a frame", socket.next())
            .await
            .expect("socket open")
            .expect("socket readable");
        if let tokio_tungstenite::tungstenite::Message::Text(text) = message {
            return match serde_json::from_str(&text).expect("frame is JSON") {
                serde_json::Value::Array(frames) => frames,
                frame => vec![frame],
            };
        }
    }
}

/// `server.getConfig`, read only for the provider status. The lab's own type: the adapter has no
/// call for it.
#[derive(Serialize)]
struct GetServerConfig {}

impl Rpc for GetServerConfig {
    const TAG: &'static str = "server.getConfig";
    type Response = ServerConfig;
}

/// `server.refreshProviders` of one instance: T3 Code starts its provider again and answers once
/// it has judged what that said. The owner's page asks for it, with `cwd` when a message is
/// written for the project there, and then the provider is also started in that folder.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RefreshProvider<'a> {
    instance_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    cwd: Option<&'a Path>,
    /// Asks again what T3 Code still remembers.
    fresh: bool,
}

impl Rpc for RefreshProvider<'_> {
    const TAG: &'static str = "server.refreshProviders";
    type Response = ServerConfig;
}

/// The status T3 Code gives the provider `instance` after it asked it anew.
pub async fn refreshed(client: &T3Client, instance: &str, cwd: Option<&Path>) -> ProviderStatus {
    let asked = RefreshProvider {
        instance_id: instance,
        cwd,
        fresh: true,
    };
    let answer = tokio::time::timeout(PROVIDER_STATUS_LIMIT, client.call(asked)).await;
    let providers = answer
        .expect("server.refreshProviders in time")
        .expect("server.refreshProviders")
        .providers;
    let mut of = providers.into_iter().filter(|p| p.instance_id == instance);
    of.next().expect("the provider that was refreshed")
}

#[derive(Deserialize)]
struct ServerConfig {
    providers: Vec<ProviderStatus>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub instance_id: String,
    pub installed: bool,
    pub status: String,
}

impl ProviderStatus {
    /// T3 Code has checked this provider and found nothing it can run, or it is disabled.
    fn settled(&self) -> bool {
        !self.installed && matches!(self.status.as_str(), "error" | "disabled")
    }
}

/// T3 Code has settled the status of every provider and resolved none.
pub fn providers_settled(providers: &[ProviderStatus]) -> bool {
    !providers.is_empty() && providers.iter().all(ProviderStatus::settled)
}

/// Watches the lab's processes from start to finish, every 50 ms, and records each one that runs
/// an executable outside the allowed set.
struct ProcessWatch {
    seen: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ProcessWatch {
    fn start(dir: &Path, server: &Path, programs: &[PathBuf]) -> Self {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let mut allowed = Allowed::new(dir, server);
        allowed.files.extend(programs.iter().cloned());
        let thread = std::thread::spawn({
            let (seen, stop) = (seen.clone(), stop.clone());
            move || {
                while !stop.load(Ordering::Relaxed) {
                    for line in allowed.strangers() {
                        let mut seen = seen.lock().unwrap_or_else(|e| e.into_inner());
                        if !seen.contains(&line) {
                            seen.push(line);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        });
        Self {
            seen,
            stop,
            thread: Some(thread),
        }
    }

    fn record(&self, line: String) {
        self.seen
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(line);
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The executables a lab process may run: T3 Code's own files, shells, and `TOOLS`.
pub struct Allowed {
    dir: PathBuf,
    /// The server binary, shells, and `TOOLS`.
    files: Vec<PathBuf>,
    /// The stable package's resource monitor directory, beside its server binary. Only that
    /// subtree: the server's own directory can be a shared one such as `/usr/local/bin`.
    monitor: PathBuf,
}

impl Allowed {
    pub fn new(dir: &Path, server: &Path) -> Self {
        let server = fs::canonicalize(server).expect("the server binary exists");
        let monitor = server.with_file_name("resource-monitor");
        let files = SHELLS
            .iter()
            .map(PathBuf::from)
            .chain(TOOLS.iter().map(|tool| Path::new("/usr/bin").join(tool)))
            // Git runs itself again from its own folder. Where that is a copy and not a link to
            // `/usr/bin/git`, as on Ubuntu, a `git reset` caught mid-run has this path.
            .chain(GIT_CORE.iter().map(PathBuf::from))
            .filter_map(|path| fs::canonicalize(path).ok())
            .chain([server])
            .collect();
        Self {
            dir: dir.to_path_buf(),
            files,
            monitor,
        }
    }

    pub fn allows(&self, exe: &Path, mounts: &[String]) -> bool {
        self.files.iter().any(|file| file == exe)
            || exe.starts_with(&self.monitor)
            // The installed AppImage: the image itself and the files of its FUSE mount.
            || exe.extension().is_some_and(|ext| ext == "AppImage")
            || mounts.iter().any(|mount| exe.starts_with(mount))
    }

    /// Lab processes that run an executable outside the allowed set, one line each.
    fn strangers(&self) -> Vec<String> {
        // Processes first: a process that runs from a mount had its mount before it started, so
        // the later mount scan sees it.
        let processes = lab_processes(&self.dir);
        let mounts = mounts_under(&self.dir);
        processes
            .into_iter()
            .filter_map(|(pid, cmdline)| {
                let exe = fs::read_link(format!("/proc/{pid}/exe")).ok()?;
                (!self.allows(&exe, &mounts)).then(|| {
                    format!(
                        "process runs {}: {}",
                        exe.display(),
                        cmdline.chars().take(120).collect::<String>()
                    )
                })
            })
            .collect()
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

/// Processes that name `dir` in their command line or environment, with their command line.
fn lab_processes(dir: &Path) -> Vec<(String, String)> {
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
        let cmdline = String::from_utf8_lossy(&cmdline).replace(['\0', '\n'], " ");
        let environ = String::from_utf8_lossy(&environ);
        if cmdline.contains(&inside)
            || environ.contains(&format!("={inside}"))
            || environ.contains(&exact)
        {
            found.push((pid, cmdline));
        }
    }
    found
}

/// What a directory still holds once its server is gone: processes that name it in their command
/// line or environment, and mounts under it.
pub fn leftovers(dir: &Path) -> Vec<String> {
    let mut found: Vec<String> = lab_processes(dir)
        .into_iter()
        .map(|(pid, cmdline)| {
            format!(
                "process {pid}: {}",
                cmdline.chars().take(120).collect::<String>()
            )
        })
        .collect();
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
            title_renamed: false,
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
        model_selection: None,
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

/// A project whose threads run on the lab's scripted provider, and one thread in it that asks
/// before it acts.
pub async fn scripted_thread(lab: &Lab, client: &T3Client) -> (ProjectId, ThreadId) {
    let model = ModelSelection {
        instance_id: ProviderInstanceId::new(SCRIPTED_INSTANCE),
        model: "lab".into(),
    };
    let project = client
        .call(CreateProject {
            project_id: ProjectId::random(),
            command_id: CommandId::random(),
            title: "Scripted".into(),
            workspace_root: lab.dir().join("workspace"),
            create_workspace_root_if_missing: true,
            default_model_selection: model,
        })
        .await
        .expect("create project");
    let thread = scripted_thread_in(client, &project.id).await;
    (project.id, thread)
}

/// Another thread on the scripted provider, in `project`.
pub async fn scripted_thread_in(client: &T3Client, project: &ProjectId) -> ThreadId {
    let thread_id = ThreadId::random();
    dispatch(
        client,
        T3Command::ThreadCreate(ThreadCreate {
            thread_id: thread_id.clone(),
            project_id: project.clone(),
            title: "Scripted thread".into(),
            title_renamed: false,
            model_selection: ModelSelection {
                instance_id: ProviderInstanceId::new(SCRIPTED_INSTANCE),
                model: "lab".into(),
            },
            runtime_mode: RuntimeMode::ApprovalRequired,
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

/// `message.dispatch` that starts its run at once. The adapter has no type for it yet: the bots
/// app does not start runs.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StartRun {
    #[serde(rename = "type")]
    kind: &'static str,
    command_id: CommandId,
    thread_id: ThreadId,
    message_id: MessageId,
    text: String,
    attachments: [(); 0],
    created_by: Actor,
    creation_source: CreationSource,
    dispatch_mode: StartImmediately,
}

#[derive(Serialize)]
struct StartImmediately {
    #[serde(rename = "type")]
    kind: &'static str,
}

impl Rpc for StartRun {
    const TAG: &'static str = "orchestration.dispatchCommand";
    type Response = CommandReceipt;
}

/// Sends `text` and starts its run. With `lab-ask:<kind>` in it, the scripted provider asks.
pub async fn start_run(client: &T3Client, thread: &ThreadId, text: &str) {
    client
        .call(StartRun {
            kind: "message.dispatch",
            command_id: CommandId::random(),
            thread_id: thread.clone(),
            message_id: MessageId::random(),
            text: text.into(),
            attachments: [],
            created_by: Actor::User,
            creation_source: CreationSource::Web,
            dispatch_mode: StartImmediately {
                kind: "start_immediately",
            },
        })
        .await
        .expect("start a run");
}

/// What the scripted provider did with some lines, run on its own outside any lab.
pub struct ScriptedRun {
    /// What it wrote to T3 Code, one JSON value per line.
    pub sent: Vec<serde_json::Value>,
    /// What it noted in `received.jsonl`.
    pub received: Vec<serde_json::Value>,
    /// What it named in `unexpected.log`.
    pub unexpected: Vec<String>,
}

/// Writes `program` to `path` as an executable and runs `run` with it, while no other test of
/// this process writes or starts a program the same way.
///
/// A file another process holds open for writing cannot be executed (`ETXTBSY`). A test thread
/// that forks while another thread writes a program gives the child a copy of that write handle
/// until the child execs, so the program's own exec can fail. Tests that run in parallel and both
/// write and start programs take turns here.
pub fn with_written_program<T>(path: &Path, program: &str, run: impl FnOnce(&Path) -> T) -> T {
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    fs::write(path, program).expect("write a program");
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("program mode");
    run(path)
}

/// Runs `SCRIPTED_CODEX` as T3 Code does, with `lines` on its standard input.
pub fn run_scripted_codex(lines: &[&str]) -> ScriptedRun {
    use std::io::Write;
    let dir = tempfile::tempdir().expect("temp dir");
    let mut child = with_written_program(&dir.path().join("codex"), SCRIPTED_CODEX, |script| {
        Command::new(script)
            .arg("app-server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start the scripted provider")
    });
    let mut input = child.stdin.take().expect("stdin");
    for line in lines {
        writeln!(input, "{line}").expect("write a line");
    }
    drop(input);
    let output = child
        .wait_with_output()
        .expect("the scripted provider ends");
    let json_lines = |text: &str| -> Vec<serde_json::Value> {
        text.lines()
            .map(|line| serde_json::from_str(line).expect("a JSON line"))
            .collect()
    };
    ScriptedRun {
        sent: json_lines(&String::from_utf8_lossy(&output.stdout)),
        received: json_lines(
            &fs::read_to_string(dir.path().join("received.jsonl")).unwrap_or_default(),
        ),
        unexpected: fs::read_to_string(dir.path().join("unexpected.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect(),
    }
}
