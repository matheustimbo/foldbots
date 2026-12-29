//! A lab node: a configuration of bots with their places made, a lab engine that records what
//! reaches it, and a client that speaks to an exit as a bot does.

#![allow(dead_code, clippy::unwrap_used)]

pub mod app;
pub mod process;

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use broker::{
    BotId, Engine, EngineError, EngineVersion, Launch, ProjectId, ProviderStart, Provision, Slot,
    ThreadEntry, ThreadId, ThreadView, ToolServerChannel,
};
use bytes::Bytes;
use http::Request;
use http_body_util::{BodyExt, Full};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use tokio::net::UnixStream;

pub use service::config::{Config, ConfigError};

/// What reached the lab engine: each call, with the bot it was made for when the port names one.
#[derive(Clone, Default)]
pub struct Seen(Arc<Mutex<Vec<String>>>);

impl Seen {
    pub fn push(&self, line: String) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(line);
    }
    pub fn all(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// An engine with one thread per project, `t-<project>`, whose message names the project, and
/// that records every call. `refuse` names bots whose registration fails.
#[derive(Clone, Default)]
pub struct LabEngine {
    pub seen: Seen,
    pub registered: Arc<Mutex<HashMap<String, PathBuf>>>,
    pub refuse: Vec<String>,
    /// Bots whose next registration fails, once each.
    pub refuse_once: Arc<Mutex<Vec<String>>>,
    /// How long each engine call takes.
    pub delay: Duration,
    /// Projects whose next thread read panics in the engine, once each.
    pub panic_once: Arc<Mutex<Vec<String>>>,
    /// Bots whose withdrawal fails.
    pub refuse_unregister: Vec<String>,
    /// Registration never answers.
    pub hang_register: bool,
    /// The registration of this bot answers only once this is set.
    pub slow_register: Option<(String, Arc<std::sync::atomic::AtomicBool>)>,
    /// Which listing of the registrations never answers, counted from 1.
    pub hang_listing: Option<usize>,
    /// How it says it hands its tool servers; in an argument when `None`.
    pub channel: Option<ToolServerChannel>,
    /// What it answers for its version. A tested one when absent.
    pub version: Option<Result<EngineVersion, EngineError>>,
    /// A file whose presence it records, as `present` or `absent`, when the node asks it how it
    /// hands its tool servers: the first it asks for a bot.
    pub watch: Option<PathBuf>,
    /// Per thread id: the locate calls running now, and the most that ever ran at once.
    pub in_flight: Arc<Mutex<HashMap<String, (usize, usize)>>>,
    /// Where it keeps its registrations, as an engine that outlives the node does.
    pub disk: Option<PathBuf>,
}

impl LabEngine {
    /// An engine whose registrations are those of the file `disk`, and stay in it.
    pub fn on_disk(disk: PathBuf) -> LabEngine {
        let held = std::fs::read(&disk).map_or_else(
            |_| HashMap::new(),
            |text| serde_json::from_slice(&text).unwrap(),
        );
        LabEngine {
            registered: Arc::new(Mutex::new(held)),
            disk: Some(disk),
            ..LabEngine::default()
        }
    }

    fn keep(&self, registered: &HashMap<String, PathBuf>) {
        if let Some(disk) = &self.disk {
            let new = disk.with_extension("new");
            std::fs::write(&new, serde_json::to_vec(registered).unwrap()).unwrap();
            std::fs::rename(new, disk).unwrap();
        }
    }

    /// The next registration of `bot` fails.
    pub fn refuses_next(&self, bot: &str) {
        let mut once = self.refuse_once.lock().unwrap();
        once.push(bot.to_owned());
    }

    /// The most locate calls for `thread` that ran at once.
    pub fn most_at_once(&self, thread: &str) -> usize {
        self.in_flight
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(thread)
            .map_or(0, |(_, most)| *most)
    }

    fn count(&self, thread: &str, up: bool) {
        let mut all = self
            .in_flight
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (now, most) = all.entry(thread.to_owned()).or_default();
        if up {
            *now += 1;
            *most = (*most).max(*now);
        } else {
            *now -= 1;
        }
    }

    pub fn registered(&self) -> HashMap<String, PathBuf> {
        self.registered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Engine for LabEngine {
    async fn threads(
        &self,
        project: &ProjectId,
        _slot: Slot,
    ) -> Result<Vec<ThreadEntry>, EngineError> {
        self.seen.push(format!("threads {project}"));
        tokio::time::sleep(self.delay).await;
        Ok(vec![ThreadEntry {
            id: ThreadId::parse(&format!("t-{project}")).unwrap(),
            title: format!("thread of {project}"),
        }])
    }

    async fn locate(
        &self,
        thread: &ThreadId,
        _slot: Slot,
    ) -> Result<Option<ProjectId>, EngineError> {
        self.seen.push(format!("locate {thread}"));
        self.count(thread.as_str(), true);
        tokio::time::sleep(self.delay).await;
        self.count(thread.as_str(), false);
        Ok(thread
            .as_str()
            .strip_prefix("t-")
            .and_then(|p| ProjectId::parse(p).ok()))
    }

    async fn thread(
        &self,
        thread: &ThreadId,
        _slot: Slot,
    ) -> Result<Option<ThreadView>, EngineError> {
        self.seen.push(format!("thread {thread}"));
        let Some(project) = thread.as_str().strip_prefix("t-") else {
            return Ok(None);
        };
        let panics = {
            let mut once = self
                .panic_once
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let found = once.iter().position(|p| p == project);
            found.map(|i| once.remove(i)).is_some()
        };
        assert!(!panics, "the lab engine panics reading {thread}");
        Ok(Some(ThreadView {
            id: thread.clone(),
            project: ProjectId::parse(project).unwrap(),
            title: format!("thread of {project}"),
            messages: vec![broker::Message {
                role: broker::Role::User,
                text: format!("secret of {project}"),
            }],
        }))
    }

    async fn launch(
        &self,
        bot: &BotId,
        launch: &Launch,
        _slot: Slot,
    ) -> Result<ThreadId, EngineError> {
        self.seen.push(format!("launch {bot} {}", launch.project));
        Ok(ThreadId::parse(&format!("launched-by-{bot}")).unwrap())
    }
}

impl Provision for LabEngine {
    fn tool_server_channel(&self) -> ToolServerChannel {
        if let Some(watch) = &self.watch {
            let state = if watch.exists() { "present" } else { "absent" };
            self.seen.push(format!("channel {state}"));
        }
        self.channel.clone().unwrap_or(ToolServerChannel::Argument)
    }

    async fn version(&self) -> Result<EngineVersion, EngineError> {
        self.version
            .clone()
            .unwrap_or_else(|| Ok(EngineVersion::Tested("lab".into())))
    }

    fn descriptors_per_call(&self) -> usize {
        LAB_DESCRIPTORS_PER_CALL
    }

    async fn register(
        &self,
        bot: &BotId,
        start: &ProviderStart,
        _: &broker::Workplace,
    ) -> Result<(), EngineError> {
        self.seen.push(format!("register {bot}"));
        if self.hang_register {
            std::future::pending::<()>().await;
        }
        if let Some((slow, answers)) = &self.slow_register
            && slow == bot.as_str()
        {
            while !answers.load(std::sync::atomic::Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
        let mut once = self.refuse_once.lock().unwrap();
        let next = once.iter().position(|b| b == bot.as_str());
        if let Some(next) = next {
            once.remove(next);
        }
        drop(once);
        if next.is_some() || self.refuse.iter().any(|b| b == bot.as_str()) {
            return Err(EngineError);
        }
        let mut registered = self
            .registered
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if registered
            .get(bot.as_str())
            .is_some_and(|program| *program != start.program)
        {
            return Err(EngineError);
        }
        registered.insert(bot.as_str().to_owned(), start.program.clone());
        self.keep(&registered);
        Ok(())
    }

    async fn registered(&self) -> Result<Vec<(BotId, ProviderStart)>, EngineError> {
        self.seen.push("registered".into());
        let asked = self
            .seen
            .all()
            .iter()
            .filter(|l| *l == "registered")
            .count();
        if self.hang_listing == Some(asked) {
            std::future::pending::<()>().await;
        }
        Ok(self
            .registered()
            .into_iter()
            .map(|(bot, program)| (BotId::new(bot), ProviderStart { program }))
            .collect())
    }

    async fn unregister(&self, bot: &BotId, start: &ProviderStart) -> Result<(), EngineError> {
        self.seen.push(format!("unregister {bot}"));
        if self.refuse_unregister.iter().any(|b| b == bot.as_str()) {
            return Err(EngineError);
        }
        let mut registered = self
            .registered
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match registered.get(bot.as_str()) {
            Some(program) if *program != start.program => Err(EngineError),
            _ => {
                registered.remove(bot.as_str());
                self.keep(&registered);
                Ok(())
            }
        }
    }
}

/// What one lab engine call costs in descriptors, as the lab engine says.
pub const LAB_DESCRIPTORS_PER_CALL: usize = 3;

pub struct Lab {
    _dir: Option<tempfile::TempDir>,
    pub root: PathBuf,
}

pub fn private(path: &Path) {
    std::fs::create_dir_all(path).unwrap();
    std::fs::set_permissions(path, PermissionsExt::from_mode(0o700)).unwrap();
}

impl Lab {
    pub fn new() -> Lab {
        let dir = tempfile::tempdir().unwrap();
        // Not the temporary folder's own entry: a home is in no folder others can write.
        let root = dir.path().canonicalize().unwrap().join("h");
        private(&root);
        private(&root.join("run"));
        private(&root.join("exits"));
        std::fs::write(root.join("key"), "lab-key-not-a-credential\n").unwrap();
        std::fs::set_permissions(root.join("key"), PermissionsExt::from_mode(0o600)).unwrap();
        let lab = Lab {
            _dir: Some(dir),
            root,
        };
        lab.policy(1, &["a", "b"]);
        lab
    }

    /// Another process's lab, which that one removes.
    pub fn at(root: PathBuf) -> Lab {
        Lab { _dir: None, root }
    }

    /// Each bot reads and launches in its own project, `p-<bot>`, and nothing else.
    pub fn policy(&self, revision: u64, bots: &[&str]) {
        let bots: serde_json::Map<String, Value> = bots
            .iter()
            .map(|b| {
                (
                    (*b).to_owned(),
                    json!({"launch_budget": 1,
                    "projects": {format!("p-{b}"): ["read", "launch"]}}),
                )
            })
            .collect();
        let policy = json!({"format": 1, "revision": revision, "bots": bots});
        std::fs::write(self.root.join("policy.json"), policy.to_string()).unwrap();
        std::fs::set_permissions(
            self.root.join("policy.json"),
            PermissionsExt::from_mode(0o644),
        )
        .unwrap();
    }

    pub fn bot(&self, id: &str) -> Value {
        let at = |what: &str| self.root.join(format!("{id}-{what}"));
        for what in ["project", "state", "home"] {
            std::fs::create_dir_all(at(what)).unwrap();
        }
        private(&at("private"));
        json!({
            "id": id,
            "provider": "claude-code",
            "socket_dir": self.root.join("exits").join(id),
            "launch": {
                "project": at("project"),
                "private": at("private"),
                "state": at("state"),
                "home": at("home"),
                "provider": "/usr/bin/true",
                "tools": {"bwrap": "/usr/bin/true", "gitfilter": "/usr/bin/true",
                          "entry": "/usr/bin/true", "git": "/usr/bin/git",
                          "fusermount": "/usr/bin/true"},
            },
        })
    }

    pub fn file(&self, bots: Vec<Value>, upstream: &str) -> Value {
        json!({
            "format": 1,
            "run": self.root.join("run"),
            "launcher": "/usr/bin/true",
            "policy": self.root.join("policy.json"),
            "upstream": {"origin": upstream, "credential": self.root.join("key"),
                         "kind": "x-api-key"},
            "bots": bots,
        })
    }

    pub fn config(&self, file: &Value) -> Config {
        self.try_config(file).unwrap()
    }

    pub fn try_config(&self, file: &Value) -> Result<Config, ConfigError> {
        let path = self.root.join("node.json");
        std::fs::write(&path, file.to_string()).unwrap();
        std::fs::set_permissions(&path, PermissionsExt::from_mode(0o600)).unwrap();
        Config::load(&path)
    }

    /// The program the service writes for `bot` in this lab's `run`.
    pub fn program(&self, bot: &str) -> PathBuf {
        self.root.join("run").join(bot).join("provider")
    }

    /// Makes `bot`'s project a repository with one commit, and `bot`'s git the shell `script`.
    fn stand_in_git(&self, bot: &mut Value, script: &str) {
        let project = PathBuf::from(bot["launch"]["project"].as_str().unwrap());
        self.repository(&project);
        let tools = self.root.join("tools");
        private(&tools);
        let git = tools.join("stand-in-git");
        std::fs::write(&git, format!("#!/bin/sh\n{script}")).unwrap();
        std::fs::set_permissions(&git, PermissionsExt::from_mode(0o700)).unwrap();
        bot["launch"]["tools"]["git"] = json!(git);
    }

    /// Gives `bot` a git that starts a child in its own group and never returns, as [`Lab::hung`]
    /// finds them.
    pub fn hanging_git(&self, bot: &mut Value) {
        let pids = self.root.join("hung");
        let script = format!(
            "/usr/bin/sleep 600 &\necho $$ $! > '{}'\nwait\n",
            pids.display()
        );
        self.stand_in_git(bot, &script);
    }

    /// The git of [`Lab::hanging_git`] and its child, once both run.
    pub fn hung(&self) -> Option<Vec<i32>> {
        let text = std::fs::read_to_string(self.root.join("hung")).ok()?;
        text.ends_with('\n').then(|| {
            text.split_whitespace()
                .map(|p| p.parse().unwrap())
                .collect()
        })
    }

    /// Gives `bot` a repository whose list of borrowed object stores turns, once git has answered,
    /// into a FIFO nobody writes. The checks read that file themselves, with no git in between, so
    /// no process can be killed to end the wait. Returns the FIFO.
    pub fn silent_file(&self, bot: &mut Value) -> PathBuf {
        let project = PathBuf::from(bot["launch"]["project"].as_str().unwrap());
        let fifo = project.join(".git/objects/info/alternates");
        let script = format!(
            "/usr/bin/git \"$@\" || exit\n/usr/bin/mkfifo '{}'\n",
            fifo.display()
        );
        self.stand_in_git(bot, &script);
        fifo
    }

    /// A repository with one commit at `project`.
    pub fn repository(&self, project: &Path) {
        std::fs::write(project.join("file"), "one\n").unwrap();
        self.git(project, &["init", "-q", "-b", "main"]);
        self.git(project, &["add", "file"]);
        self.git(project, &["commit", "-qm", "one"]);
    }

    /// Runs git in `project` as the lab's owner and returns what it prints.
    pub fn git(&self, project: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("/usr/bin/git")
            .env_clear()
            .env("HOME", &self.root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "-c",
                "user.name=lab",
                "-c",
                "user.email=lab@example.invalid",
            ])
            // A commit would start a detached git that changes the repository behind the test.
            .args(["-c", "maintenance.auto=false", "-c", "gc.auto=0"])
            .arg("-C")
            .arg(project)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    /// Files an earlier run of the service left for `bot`, and its registration in `engine`.
    pub fn earlier_run(&self, bot: &str, engine: &LabEngine) {
        private(&self.root.join("run").join(bot));
        for name in ["provider", "launch.json"] {
            let path = self.root.join("run").join(bot).join(name);
            std::fs::write(&path, "from an earlier run").unwrap();
            std::fs::set_permissions(&path, PermissionsExt::from_mode(0o600)).unwrap();
        }
        engine
            .registered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(bot.to_owned(), self.program(bot));
    }

    pub fn socket(&self, bot: &str) -> PathBuf {
        self.root.join("exits").join(bot).join(node::SOCKET_NAME)
    }
}

/// Whether process `pid` runs: one that ended and waits for its parent does not.
pub fn runs(pid: i32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        !stat
            .rsplit_once(") ")
            .is_some_and(|(_, s)| s.starts_with('Z'))
    })
}

pub fn kill(pid: i32) {
    let pid = rustix::process::Pid::from_raw(pid).unwrap();
    let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
}

/// Opens and closes the writing end of `fifo`, so whoever waits to read it goes on.
pub fn release(fifo: &Path) {
    use std::os::unix::fs::OpenOptionsExt;
    let _ = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
        .open(fifo);
}

/// Waits up to 5 s for `check`.
pub fn soon(check: impl FnMut() -> bool) -> bool {
    within(Duration::from_secs(5), check)
}

/// Waits up to `limit` for `check`.
pub fn within(limit: Duration, mut check: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + limit;
    while std::time::Instant::now() < deadline {
        if check() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

/// What came back for one request.
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub body: String,
}

/// Sends `request` on `socket`, as a bot's provider does through its jail.
pub async fn send(socket: &Path, request: Request<Full<Bytes>>) -> Answer {
    let stream = UnixStream::connect(socket).await.unwrap();
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .unwrap();
    tokio::spawn(connection);
    let response = tokio::time::timeout(Duration::from_secs(30), sender.send_request(request))
        .await
        .expect("an answer within 30 s")
        .unwrap();
    let status = response.status().as_u16();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    Answer {
        status,
        body: String::from_utf8_lossy(&body).into_owned(),
    }
}

/// A `tools/call` on `socket`, with `headers` added and at `path`.
pub async fn tool_at(
    socket: &Path,
    path: &str,
    headers: &[(&str, &str)],
    name: &str,
    arguments: Value,
) -> Answer {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                      "params": {"name": name, "arguments": arguments}});
    let mut request = Request::post(path)
        .header("host", "localhost")
        .header("content-type", "application/json")
        .header("accept", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    send(
        socket,
        request
            .body(Full::new(Bytes::from(body.to_string())))
            .unwrap(),
    )
    .await
}

pub async fn tool(socket: &Path, name: &str, arguments: Value) -> Answer {
    tool_at(socket, "/mcp", &[], name, arguments).await
}

/// The JSON-RPC result's text, or `refused`.
pub fn text(answer: &Answer) -> String {
    let message: Value = serde_json::from_str(&answer.body).unwrap_or(Value::Null);
    message["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}
