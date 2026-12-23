//! A lab for the broker: a fake engine that records every effect, a policy file in a fresh
//! temporary directory, real exits on real sockets, and a client that speaks to a socket the way
//! a bot's provider would.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use broker::{
    Broker, Engine, EngineError, Launch, Message, ProjectId, Role, Slot, ThreadEntry, ThreadId,
    ThreadView, Timing,
};
use bytes::Bytes;
use http::{Request, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper_util::rt::TokioIo;
use node::{BotId, Exit, ExitConfig, Limits, ModelPolicy, Upstream, UpstreamAuth};
use serde_json::{Value, json};
use tokio::net::UnixStream;
use tokio::sync::{oneshot, watch};

mod git;
pub mod git_rules;
#[allow(unused_imports)]
pub use git::{FakeGit, commit};

pub const LIMIT: Duration = Duration::from_secs(10);

pub async fn within<F: Future>(what: &str, future: F) -> F::Output {
    match tokio::time::timeout(LIMIT, future).await {
        Ok(output) => output,
        Err(_) => panic!("{what}: no result within {LIMIT:?}"),
    }
}

/// Runs a test on one thread and a clock that moves only when nothing is left to do.
pub fn on_a_paused_clock<F: Future<Output = ()>>(test: impl FnOnce() -> F + Send + 'static) {
    let mut runtime = tokio::runtime::Builder::new_current_thread();
    runtime.start_paused(true);
    run(runtime, test);
}

/// Runs a test on four threads and the real clock.
pub fn on_four_threads<F: Future<Output = ()>>(test: impl FnOnce() -> F + Send + 'static) {
    let mut runtime = tokio::runtime::Builder::new_multi_thread();
    runtime.worker_threads(4);
    run(runtime, test);
}

/// Runs a test that a broker could hang by blocking a thread. That stops the runtime's timers, and
/// [`within`] with them, so the bound here is kept outside the runtime.
fn run<F: Future<Output = ()>>(
    mut runtime: tokio::runtime::Builder,
    test: impl FnOnce() -> F + Send + 'static,
) {
    const BLOCKED: Duration = Duration::from_secs(60);
    let (ends, ended) = std::sync::mpsc::channel::<()>();
    let run = std::thread::spawn(move || {
        let _ends = ends;
        let runtime = runtime.enable_all().build().expect("a runtime");
        runtime.block_on(test());
    });
    if ended.recv_timeout(BLOCKED) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
        panic!("something blocks the test's threads: no end within {BLOCKED:?}");
    }
    if let Err(failure) = run.join() {
        std::panic::resume_unwind(failure);
    }
}

pub fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).expect("project id")
}

pub fn thread(id: &str) -> ThreadId {
    ThreadId::parse(id).expect("thread id")
}

/// Text that appears in one thread and nowhere else, so a leak shows up by exact search.
pub fn canary(thread: &str) -> String {
    format!("CANARY-{}", thread.to_uppercase())
}

/// What a launch does in the fake engine.
#[derive(Clone, Copy, Debug, Default)]
pub enum LaunchMode {
    #[default]
    Succeed,
    Fail,
    /// Waits this long before it succeeds.
    Slow(Duration),
    /// Runs until the test lets it go, then succeeds: see [`FakeEngine::hold_launches`].
    Held,
    /// Panics.
    Panic,
}

/// Launches that run until this is dropped, by the test or by its failure.
pub struct HeldLaunches(Arc<watch::Sender<bool>>);

impl Drop for HeldLaunches {
    fn drop(&mut self) {
        self.0.send_replace(false);
    }
}

#[derive(Default)]
struct World {
    threads: Vec<ThreadView>,
    listed: Vec<ProjectId>,
    /// Projects whose listing fails.
    failing: Vec<ProjectId>,
    looked_up: Vec<ThreadId>,
    fetched: Vec<ThreadId>,
    launches: Vec<(BotId, Launch)>,
    mode: LaunchMode,
    /// How long a launch's work goes on after its future is dropped, as a process the engine
    /// must still stop does.
    linger: Duration,
    /// The next listing says it has its answer, then waits to be released before it returns it.
    list_hold: Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>,
    /// The same for the next fetch of a thread's content.
    fetch_hold: Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>,
}

/// An engine call held between the engine's answer and the broker's reply.
pub struct Hold {
    /// Resolves once the engine has its answer.
    pub answered: oneshot::Receiver<()>,
    /// Send to let the answer go back to the broker.
    pub release: oneshot::Sender<()>,
}

impl Hold {
    fn new() -> (Self, (oneshot::Sender<()>, oneshot::Receiver<()>)) {
        let (answered_tx, answered) = oneshot::channel();
        let (release, release_rx) = oneshot::channel();
        (Self { answered, release }, (answered_tx, release_rx))
    }
}

/// Says the answer is ready and waits for the release, if the call is held.
async fn held(hold: Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>) {
    if let Some((answered, release)) = hold {
        let _ = answered.send(());
        let _ = release.await;
    }
}

/// An engine with three projects, one thread each, that records every call. It knows nothing
/// of policy: it answers whatever it is asked.
#[derive(Clone, Default)]
pub struct FakeEngine {
    world: Arc<Mutex<World>>,
    /// Launch futures dropped before they finished.
    pub abandoned: Arc<AtomicUsize>,
    /// Launches running now.
    pub launching: Arc<AtomicUsize>,
    /// Launches whose work goes on now, a dropped one's lingering work included.
    pub live: Arc<AtomicUsize>,
    /// The most `live` ever was.
    pub most_live: Arc<AtomicUsize>,
    /// Whether launches that are held stay so.
    holding: Arc<watch::Sender<bool>>,
}

pub const PROJECTS: [&str; 3] = ["p-green", "p-blue", "p-common"];

impl FakeEngine {
    pub fn new() -> Self {
        let engine = Self::default();
        let mut world = engine.world();
        for name in ["green", "blue", "common"] {
            let id = format!("t-{name}");
            world.threads.push(ThreadView {
                id: thread(&id),
                project: project(&format!("p-{name}")),
                title: canary(&id),
                messages: vec![Message {
                    role: Role::Assistant,
                    text: format!("{} says hello", canary(&id)),
                }],
            });
        }
        drop(world);
        engine
    }

    fn world(&self) -> MutexGuard<'_, World> {
        self.world.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_launch(&self, mode: LaunchMode) {
        self.world().mode = mode;
    }

    /// Has every launch from now on run until what this returns is dropped.
    pub fn hold_launches(&self) -> HeldLaunches {
        self.holding.send_replace(true);
        self.set_launch(LaunchMode::Held);
        HeldLaunches(self.holding.clone())
    }

    /// Lets each dropped launch's work go on for `linger`.
    pub fn set_linger(&self, linger: Duration) {
        self.world().linger = linger;
    }

    /// Holds the next listing once the engine has its answer, until the test releases it.
    pub fn hold_next_listing(&self) -> Hold {
        let (hold, held) = Hold::new();
        self.world().list_hold = Some(held);
        hold
    }

    /// Holds the next fetch of a thread's content once the engine has it, until released.
    pub fn hold_next_fetch(&self) -> Hold {
        let (hold, held) = Hold::new();
        self.world().fetch_hold = Some(held);
        hold
    }

    /// Makes every listing of `project` fail, as one the engine does not have does.
    pub fn fail_listing_of(&self, project: ProjectId) {
        self.world().failing.push(project);
    }

    /// Adds a thread to the engine's state.
    pub fn add_thread(&self, view: ThreadView) {
        self.world().threads.push(view);
    }

    pub fn launches(&self) -> Vec<(BotId, Launch)> {
        self.world().launches.clone()
    }

    pub fn listed(&self) -> Vec<ProjectId> {
        self.world().listed.clone()
    }

    /// The threads whose project the broker asked for.
    pub fn looked_up(&self) -> Vec<ThreadId> {
        self.world().looked_up.clone()
    }

    /// The threads whose content the broker asked for.
    pub fn fetched(&self) -> Vec<ThreadId> {
        self.world().fetched.clone()
    }
}

struct Abandoned(Arc<AtomicUsize>, bool);

impl Drop for Abandoned {
    fn drop(&mut self) {
        if !self.1 {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
}

/// Counts one running launch until it drops.
struct Running(Arc<AtomicUsize>);

impl Running {
    fn new(count: &Arc<AtomicUsize>) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        Self(count.clone())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// One launch's work, counted in `live` until it ends: when the launch returns, or `linger`
/// after its future is dropped. It holds the call's slot until then, as the port asks.
struct Work {
    live: Arc<AtomicUsize>,
    linger: Duration,
    done: bool,
    slot: Option<Slot>,
}

impl Work {
    fn start(engine: &FakeEngine, linger: Duration, slot: Slot) -> Self {
        let now = engine.live.fetch_add(1, Ordering::SeqCst) + 1;
        engine.most_live.fetch_max(now, Ordering::SeqCst);
        Self {
            live: engine.live.clone(),
            linger,
            done: false,
            slot: Some(slot),
        }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let live = self.live.clone();
        if self.done || self.linger.is_zero() {
            live.fetch_sub(1, Ordering::SeqCst);
            return;
        }
        let (linger, slot) = (self.linger, self.slot.take());
        tokio::spawn(async move {
            tokio::time::sleep(linger).await;
            live.fetch_sub(1, Ordering::SeqCst);
            drop(slot);
        });
    }
}

impl Engine for FakeEngine {
    async fn threads(
        &self,
        project: &ProjectId,
        _slot: Slot,
    ) -> Result<Vec<ThreadEntry>, EngineError> {
        let (entries, hold) = {
            let mut world = self.world();
            world.listed.push(project.clone());
            if world.failing.contains(project) {
                return Err(EngineError);
            }
            let entries: Vec<ThreadEntry> = world
                .threads
                .iter()
                .filter(|t| t.project == *project)
                .map(|t| ThreadEntry {
                    id: t.id.clone(),
                    title: t.title.clone(),
                })
                .collect();
            (entries, world.list_hold.take())
        };
        held(hold).await;
        Ok(entries)
    }

    async fn locate(
        &self,
        thread: &ThreadId,
        _slot: Slot,
    ) -> Result<Option<ProjectId>, EngineError> {
        let mut world = self.world();
        world.looked_up.push(thread.clone());
        Ok(world
            .threads
            .iter()
            .find(|t| t.id == *thread)
            .map(|t| t.project.clone()))
    }

    async fn thread(
        &self,
        thread: &ThreadId,
        _slot: Slot,
    ) -> Result<Option<ThreadView>, EngineError> {
        let (view, hold) = {
            let mut world = self.world();
            world.fetched.push(thread.clone());
            let view = world.threads.iter().find(|t| t.id == *thread).cloned();
            (view, world.fetch_hold.take())
        };
        held(hold).await;
        Ok(view)
    }

    async fn launch(
        &self,
        bot: &BotId,
        launch: &Launch,
        slot: Slot,
    ) -> Result<ThreadId, EngineError> {
        let (mode, linger) = {
            let world = self.world();
            (world.mode, world.linger)
        };
        let _running = Running::new(&self.launching);
        let mut work = Work::start(self, linger, slot);
        let mut guard = Abandoned(self.abandoned.clone(), false);
        match mode {
            LaunchMode::Slow(wait) => tokio::time::sleep(wait).await,
            LaunchMode::Held => {
                let _ = self.holding.subscribe().wait_for(|held| !held).await;
            }
            LaunchMode::Panic => panic!("the engine panics"),
            LaunchMode::Succeed | LaunchMode::Fail => {}
        }
        guard.1 = true;
        work.done = true;
        if let LaunchMode::Fail = mode {
            return Err(EngineError);
        }
        let mut world = self.world();
        world.launches.push((bot.clone(), launch.clone()));
        let id = thread(&format!("launched-{}", world.launches.len()));
        world.threads.push(ThreadView {
            id: id.clone(),
            project: launch.project.clone(),
            title: launch.title.clone().unwrap_or_default(),
            messages: Vec::new(),
        });
        Ok(id)
    }
}

/// The policy of the proof: each bot reads and launches in its own project and reads the common
/// one.
pub fn strict_policy(revision: u64, budget: u32) -> Value {
    json!({
        "format": 1,
        "revision": revision,
        "bots": {
            "green": { "launch_budget": budget, "projects": {
                "p-green": ["read", "launch"], "p-common": ["read"] } },
            "blue": { "launch_budget": budget, "projects": {
                "p-blue": ["read", "launch"], "p-common": ["read"] } },
        }
    })
}

/// The control: every bot may do everything everywhere.
pub fn open_policy(revision: u64) -> Value {
    let all = json!({ "p-green": ["read", "launch"], "p-blue": ["read", "launch"],
                      "p-common": ["read", "launch"] });
    json!({
        "format": 1,
        "revision": revision,
        "bots": {
            "green": { "launch_budget": 1000, "projects": all.clone() },
            "blue": { "launch_budget": 1000, "projects": all },
        }
    })
}

pub struct Lab {
    pub dir: tempfile::TempDir,
    pub root: PathBuf,
    pub engine: FakeEngine,
    pub git: FakeGit,
    pub broker: Broker<FakeEngine, FakeGit>,
    exits: Vec<OpenExit>,
}

impl Lab {
    pub fn new(policy: &Value) -> Self {
        Self::with_timing(policy, Timing::default())
    }

    pub fn with_timing(policy: &Value, timing: Timing) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = std::fs::canonicalize(dir.path()).expect("canonical temporary directory");
        let engine = FakeEngine::new();
        let git = FakeGit::default();
        let lab_policy = root.join("policy.json");
        std::fs::write(&lab_policy, policy.to_string()).expect("write policy");
        let (broker, loaded) =
            Broker::open_with_git(&lab_policy, engine.clone(), git.clone(), timing)
                .expect("the lab's timing is valid");
        loaded.expect("the lab's policy loads");
        Self {
            dir,
            root,
            engine,
            git,
            broker,
            exits: Vec::new(),
        }
    }

    pub fn write_policy(&self, policy: &str) {
        std::fs::write(self.root.join("policy.json"), policy).expect("write policy");
    }

    /// The socket of `bot`'s exit: a real exit with this broker as its tools endpoint, opened on
    /// first use. Model calls go to a closed port: these tests make none.
    pub fn exit_socket(&mut self, bot: &str) -> PathBuf {
        if let Some(exit) = self.exits.iter().find(|e| e.bot == bot) {
            return exit.socket.clone();
        }
        let config = ExitConfig {
            bot: BotId::new(bot),
            dir: self.root.join(format!("{bot}-egress")),
            upstream: Upstream::new("http://127.0.0.1:9", UpstreamAuth::BotSupplied)
                .expect("upstream"),
            limits: Limits::default(),
            policy: ModelPolicy::default(),
        };
        let exit = Exit::open(config, self.broker.clone()).expect("open exit");
        let socket = exit.socket().to_path_buf();
        self.exits.push(OpenExit {
            bot: bot.to_owned(),
            socket: socket.clone(),
            _exit: exit,
        });
        socket
    }
}

struct OpenExit {
    bot: String,
    socket: PathBuf,
    _exit: Exit,
}

/// What came back for one request.
#[derive(Debug)]
pub struct Answer {
    pub status: StatusCode,
    pub content_type: String,
    /// Every header but `date`, which tells only when the answer was sent.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Answer {
    /// The JSON-RPC message, read from a JSON body or from an event stream's `data:` line.
    pub fn message(&self) -> Option<Value> {
        if self.content_type.starts_with("text/event-stream") {
            let data = self.body.lines().find_map(|l| l.strip_prefix("data: "))?;
            serde_json::from_str(data).ok()
        } else {
            serde_json::from_str(&self.body).ok()
        }
    }

    /// The tool result's text when the call was allowed, `None` for any refusal.
    pub fn allowed(&self) -> Option<String> {
        let message = self.message()?;
        let result = message.get("result")?;
        if self.status != StatusCode::OK || result["isError"] != json!(false) {
            return None;
        }
        result["content"][0]["text"].as_str().map(str::to_owned)
    }
}

pub struct Client {
    pub socket: PathBuf,
    pub accept: &'static str,
    pub extra: Vec<(&'static str, String)>,
}

pub const JSON_ONLY: &str = "application/json";
pub const BOTH: &str = "application/json, text/event-stream";

impl Client {
    /// A client that accepts what real MCP clients accept: JSON or an event stream.
    pub fn new(socket: &Path) -> Self {
        Self {
            socket: socket.to_path_buf(),
            accept: BOTH,
            extra: Vec::new(),
        }
    }

    pub async fn post(&self, body: impl Into<Bytes>) -> Answer {
        let mut request = Request::post("/mcp")
            .header("host", "localhost")
            .header("content-type", "application/json")
            .header("accept", self.accept);
        for (name, value) in &self.extra {
            request = request.header(*name, value);
        }
        self.send(request.body(Full::new(body.into())).expect("request"))
            .await
    }

    pub async fn send(&self, request: Request<Full<Bytes>>) -> Answer {
        let stream = UnixStream::connect(&self.socket).await.expect("connect");
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .expect("handshake");
        tokio::spawn(connection);
        let response = within("response head", sender.send_request(request))
            .await
            .expect("send request");
        let status = response.status();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let headers = response
            .headers()
            .iter()
            .filter(|(name, _)| *name != "date")
            .map(|(name, value)| {
                let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
                (name.as_str().to_owned(), value)
            })
            .collect();
        let bytes = within("response body", response.into_body().collect())
            .await
            .expect("body")
            .to_bytes();
        Answer {
            status,
            content_type,
            headers,
            body: String::from_utf8_lossy(&bytes).into_owned(),
        }
    }

    pub async fn rpc(&self, id: u64, method: &str, params: Value) -> Answer {
        self.post(
            json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string(),
        )
        .await
    }

    pub async fn tool(&self, name: &str, arguments: Value) -> Answer {
        self.rpc(
            1,
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )
        .await
    }
}
