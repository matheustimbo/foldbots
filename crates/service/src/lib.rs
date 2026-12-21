//! The node service: every bot's exit, one broker behind them, and the launcher settings the
//! engine runs each bot's provider with.
//!
//! [`run`] reads one configuration file ([`config`]), opens the broker on the policy, decides
//! which bots can start (their folder in `run`, room for their descriptors), withdraws every
//! other bot's files and registration, and then for each bot, in [`bot::start`]'s order: writes
//! its launcher settings, opens its exit, checks the settings as the launcher will, writes the
//! program the engine runs in place of the provider (the launcher with those settings), and
//! registers that program with the engine through the engine port ([`broker::Provision`]). The
//! engine starts each provider; the service never does.
//!
//! # What it guarantees
//!
//! - **No bot half confined.** A bot runs only with every part: a failure at any step leaves no
//!   program the engine could start for it, and its exit closed. It is reported, and the other
//!   bots run (`tests/node.rs`).
//! - **No bot half registered.** Before any bot starts, every bot that will not run now (refused
//!   at load, out of descriptor room, refused in its `run` folder, or gone from the
//!   configuration) loses the service's files in `run` and its registration with the engine; so
//!   does a bot whose start fails. The service withdraws only a registration it can prove its
//!   own: the engine lists each registration with the program it starts
//!   ([`broker::Provision::registered`]), and only one whose program is `<run>/<bot>/provider`
//!   in this node's own `run`, which no one else writes, is withdrawn. A withdrawal the engine
//!   refuses is reported, and the bot is not said to be gone ([`Node::withdrawn`]).
//! - **Two bots share no place.** The configuration is refused when one bot's place is, holds
//!   or is held by any place of another bot, on disk: by device and inode and by `mountinfo`, so
//!   neither a link nor a bind mount hides it. Two bots never share a project: a shared work tree
//!   lets one bot plant scripts, hooks and settings the other runs in its own jail with its own
//!   identity. Each bot works on its own checkout. Only read-only paths may meet ([`config`]).
//!   Ids are unique in any letter case.
//! - **The owner's paths are the owner's.** `run`, the launcher, the policy, the credential, the
//!   extra root, the configuration file, every bot's tools and the engine's own paths are each
//!   named as they resolve, in folders only this user or root can change, and apart from every
//!   place of every bot ([`config::OwnerPath`]).
//! - **Identity is the exit's.** Each bot has its own exit, opened with its own id, and one
//!   broker serves them all, as `node` and `broker` require.
//! - **The engine's tool servers never reach a confined provider.** Every bot's settings strip
//!   the servers the engine names ([`broker::Provision::tool_servers`]) from the provider's
//!   `--mcp-config`; an engine that names none, or hands them another way
//!   ([`broker::Provision::tool_server_channel`]), runs no bot; and only a provider that takes
//!   them in an argument is configured ([`config::ProviderKind`]). The node suite passes a
//!   `--mcp-config` through each bot's registered program and sees the engine's server gone
//!   and another kept (`two_bots_at_once`).
//! - **The owner's settings cannot redirect the provider.** The socket, the port, the servers to
//!   strip and the variables of [`SERVICE_VARIABLES`] are the service's; `launch.env` may name
//!   only the variables of [`OWNER_VARIABLES`].
//! - **Stopping leaves no socket.** SIGTERM and SIGINT close every exit, which removes its
//!   socket, also while the node starts: then the programs this start wrote go too. SIGHUP
//!   reloads the policy.
//! - **Nothing of the owner's is deleted.** The service writes only in `run/<bot>`, and there
//!   replaces or removes only its own names (`launch.json`, `provider` and their `.new`), each
//!   only when it is a regular file of this user's with one name. A bot whose folder holds
//!   anything else is refused, and that entry stays.
//!
//! # Known limits of the MVP
//!
//! - **One project, one bot.** Two bots never share a project folder, so two bots on one
//!   repository need a checkout each. Sharing would let one bot plant scripts, hooks and
//!   settings the other then runs inside its own jail, with its own identity.
//! - **No project inside the engine's own folders.** The engine's base folder is an owner's
//!   path, apart from every place, so a project in a worktree the engine keeps under it is
//!   refused.
//!
//! # What it does not guarantee
//!
//! - **What the engine does with a registration.** The engine is trusted to start the bot's
//!   threads with the program it registered, and only with it.
//! - **A registration outlives the service.** Stopped or killed, the service leaves each bot
//!   registered; a provider the engine starts then finds no exit and reaches nothing.
//! - **A provider the engine runs outlives the service.** Its exit is gone; the next start binds
//!   a new one at the same place, and the running provider's next connection reaches it.
//! - **The engine's settings between a read and a write.** An engine port whose registration
//!   reads and writes back the engine's settings loses an owner's edit made between the two.
//! - **Git calls.** The broker has no git port here: every `git_import` and `git_publish` is
//!   refused.
//! - **A cap on the process's memory.** Each exit bounds its own; the process holds the sum.
//!   See [`fds`] for descriptors, the one resource the service sums itself.
//! - **How the engine hands its tool-server token.** Only the `--mcp-config` argument is
//!   stripped. An engine that says it hands its tool servers another way runs no bot; one that
//!   says so wrongly is caught only by its own contract suite.
//! - **Which thread ids exist.** A bot can make the service ask the engine to locate any thread
//!   id. The answer is the same refusal for a thread missing and one out of reach; their timing
//!   may differ, bounded by the bot's engine call slots.
//! - **A mount made after the check.** Places and owner's paths are judged on disk once, at
//!   load.

pub mod bot;
pub mod config;
pub mod fds;

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use broker::{
    BotId, Broker, Engine, EngineError, Launch, PolicyError, ProjectId, Provision, Slot,
    ThreadEntry, ThreadId, ThreadView, Timing,
};

/// A kind of request an exit refused: its method, its path as the exit logs it, and how many
/// times.
pub type Refused = (String, String, usize);

/// How many kinds of refused request [`run`] reports per bot when it stops.
pub const REFUSALS_SHOWN: usize = 20;

pub use bot::{OWNER_VARIABLES, PROVIDER_PORT, SERVICE_VARIABLES, exit_config};
use config::{BotConfig, Config, Owner, Refusal};

/// The engine, shared by the broker, which asks it about threads, and the node, which registers
/// each bot's provider with it.
pub struct Shared<E>(Arc<E>);

impl<E: Engine> Engine for Shared<E> {
    fn threads(
        &self,
        project: &ProjectId,
        slot: Slot,
    ) -> impl Future<Output = Result<Vec<ThreadEntry>, EngineError>> + Send {
        self.0.threads(project, slot)
    }

    fn locate(
        &self,
        thread: &ThreadId,
        slot: Slot,
    ) -> impl Future<Output = Result<Option<ProjectId>, EngineError>> + Send {
        self.0.locate(thread, slot)
    }

    fn thread(
        &self,
        thread: &ThreadId,
        slot: Slot,
    ) -> impl Future<Output = Result<Option<ThreadView>, EngineError>> + Send {
        self.0.thread(thread, slot)
    }

    fn launch(
        &self,
        bot: &BotId,
        launch: &Launch,
        slot: Slot,
    ) -> impl Future<Output = Result<ThreadId, EngineError>> + Send {
        self.0.launch(bot, launch, slot)
    }
}

/// The whole node failed to start.
#[derive(Debug)]
pub struct StartError(pub String);

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StartError {}

/// A running node. Dropping it closes every exit and removes every socket.
pub struct Node<E: Engine> {
    broker: Broker<Shared<E>>,
    running: Vec<bot::Running>,
    refused: Vec<Refusal>,
    withdrawn: Vec<BotId>,
}

/// What a start has made so far. Dropped before the start ends, as when a stop signal cuts it
/// short, it closes the exits it opened and removes the programs it wrote.
struct Partial {
    running: Vec<bot::Running>,
    folders: Vec<PathBuf>,
}

impl Drop for Partial {
    fn drop(&mut self) {
        for folder in &self.folders {
            let _ = bot::clear(folder);
        }
    }
}

impl<E: Engine + Provision> Node<E> {
    /// Opens the broker on the policy, then starts each bot that passed the configuration's
    /// checks, with the descriptors [`fds::room`] leaves. A bot that fails is refused alone.
    /// Call it in a Tokio runtime.
    pub async fn start(config: Config, engine: E) -> Result<Node<E>, StartError> {
        Node::start_within(config, engine, fds::room().left).await
    }

    /// [`Node::start`] with `room` descriptors for bots.
    pub async fn start_within(
        config: Config,
        engine: E,
        mut room: usize,
    ) -> Result<Node<E>, StartError> {
        let engine = Arc::new(engine);
        let (broker, loaded) = Broker::open(
            config.policy.path(),
            Shared(engine.clone()),
            Timing::default(),
        )
        .map_err(|e| StartError(e.to_string()))?;
        loaded.map_err(|e| {
            StartError(format!(
                "the policy {}: {e}",
                config.policy.path().display()
            ))
        })?;
        let credential = bot::credential(&config).map_err(StartError)?;
        let run = config.run.path();
        let per_bot = fds::per_bot(engine.descriptors_per_call());
        let mut refused = config.refused.clone();

        // Which bots start, decided before any does.
        let mut chosen = VecDeque::new();
        let mut waiting = VecDeque::new();
        for bot in &config.bots {
            match bot::folder(run, bot.id.as_str()) {
                Err(reason) => refused.push(refusal(bot, reason)),
                Ok(folder) if room >= per_bot => {
                    room -= per_bot;
                    chosen.push_back((bot, folder));
                }
                Ok(folder) => waiting.push_back((bot, folder)),
            }
        }
        let keep: HashSet<&str> = chosen.iter().map(|(b, _)| b.id.as_str()).collect();
        let withdrawn = withdraw(run, &keep, engine.as_ref(), &mut refused).await;

        let mut partial = Partial {
            running: Vec::new(),
            folders: Vec::new(),
        };
        while let Some((bot, folder)) = chosen.pop_front() {
            partial.folders.push(folder.clone());
            let started = bot::start(
                bot,
                &folder,
                &config,
                credential.clone(),
                broker.clone(),
                engine.as_ref(),
            )
            .await;
            match started {
                Ok(running) => partial.running.push(running),
                Err(reason) => {
                    let reason = undo(run, bot, &folder, engine.as_ref(), reason).await;
                    partial.folders.pop();
                    refused.push(refusal(bot, reason));
                    // Its share goes to the first bot that waits for room.
                    room += per_bot;
                    if room >= per_bot
                        && let Some(next) = waiting.pop_front()
                    {
                        room -= per_bot;
                        chosen.push_back(next);
                    }
                }
            }
        }
        for (bot, _) in waiting {
            refused.push(refusal(
                bot,
                format!(
                    "the process's descriptor limit leaves no room for another bot ({per_bot} \
                     each): raise the hard limit (ulimit -Hn)"
                ),
            ));
        }
        partial.folders.clear();
        Ok(Node {
            broker,
            running: std::mem::take(&mut partial.running),
            refused,
            withdrawn,
        })
    }
}

fn refusal(bot: &BotConfig, reason: String) -> Refusal {
    Refusal {
        bot: bot.id.to_string(),
        reason,
    }
}

/// Clears what a failed start of `bot` left, its registration included, and says why it does
/// not run.
async fn undo<E: Provision>(
    run: &Path,
    bot: &BotConfig,
    folder: &Path,
    engine: &E,
    reason: String,
) -> String {
    let mut reason = reason;
    if let Err(e) = bot::clear(folder) {
        reason.push_str(&format!("; and its files stay: {e}"));
    }
    match engine.registered().await {
        Ok(registered) => {
            let ours = registered
                .iter()
                .any(|(b, start)| *b == bot.id && start.program == bot::program(run, b.as_str()));
            if ours && engine.unregister(&bot.id).await.is_err() {
                reason.push_str(
                    "; and the engine refused to withdraw its registration, so it may still \
                     start this bot's provider",
                );
            }
        }
        Err(_) => reason.push_str(
            "; and the engine's registrations cannot be listed, so it may still be registered",
        ),
    }
    reason
}

/// Removes the service's files for every bot folder in `run` but `keep`'s, and withdraws every
/// registration the engine lists for this node's `run` but `keep`'s. Returns the bots withdrawn;
/// a failure is a refusal.
async fn withdraw<E: Provision>(
    run: &Path,
    keep: &HashSet<&str>,
    engine: &E,
    refused: &mut Vec<Refusal>,
) -> Vec<BotId> {
    let mut report = |bot: &str, reason: String| {
        refused.push(Refusal {
            bot: bot.to_owned(),
            reason,
        })
    };
    let entries = std::fs::read_dir(run).into_iter().flatten().flatten();
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if keep.contains(name.as_str()) || !is_dir {
            continue;
        }
        if let Err(e) = bot::clear(&entry.path()) {
            report(&name, format!("its files from an earlier run stay: {e}"));
        }
    }
    let registered = match engine.registered().await {
        Ok(registered) => registered,
        Err(_) => {
            report(
                "*",
                "the engine's registrations cannot be listed: a bot that does not run now may \
                 still be registered"
                    .into(),
            );
            return Vec::new();
        }
    };
    let mut withdrawn = Vec::new();
    for (bot, start) in registered {
        let ours = start.program == bot::program(run, bot.as_str());
        if keep.contains(bot.as_str()) || !ours {
            continue;
        }
        if engine.unregister(&bot).await.is_ok() {
            withdrawn.push(bot);
        } else {
            report(
                bot.as_str(),
                "the engine refused to withdraw its registration from an earlier run: it may \
                 still start this bot's provider"
                    .into(),
            );
        }
    }
    withdrawn
}

impl<E: Engine> Node<E> {
    /// The bots refused, with why.
    pub fn refused(&self) -> &[Refusal] {
        &self.refused
    }

    /// The bots whose registration from an earlier run this start withdrew.
    pub fn withdrawn(&self) -> &[BotId] {
        &self.withdrawn
    }

    /// The bots that run, with their sockets.
    pub fn serving(&self) -> Vec<(BotId, PathBuf)> {
        self.running
            .iter()
            .map(|r| (r.id.clone(), r.exit.socket().to_path_buf()))
            .collect()
    }

    /// The broker: the owner's grants go through it.
    pub fn broker(&self) -> &Broker<Shared<E>> {
        &self.broker
    }

    /// What each bot's exit refused, as `(method, path, times)`, most frequent first. Paths are
    /// cut and without their query, as the exit logs them.
    pub fn refusals(&self) -> Vec<(BotId, Vec<Refused>)> {
        self.running
            .iter()
            .map(|r| {
                let mut counted: Vec<Refused> = Vec::new();
                for d in r.exit.decisions() {
                    if d.route != node::Route::Refused {
                        continue;
                    }
                    match counted
                        .iter_mut()
                        .find(|(m, p, _)| *m == d.method && *p == d.path)
                    {
                        Some(entry) => entry.2 += 1,
                        None => counted.push((d.method, d.path, 1)),
                    }
                }
                counted.sort_by_key(|r| std::cmp::Reverse(r.2));
                (r.id.clone(), counted)
            })
            .collect()
    }

    /// Reads the policy file again.
    pub fn reload_policy(&self) -> Result<u64, PolicyError> {
        self.broker.reload()
    }
}

/// Runs the node from the configuration at `path` until SIGTERM or SIGINT, and reloads the policy
/// on SIGHUP. `engine` builds the engine, in the runtime, from the configuration's `engine`
/// section, the ids of the bots that passed its checks, and every bot's places, against which it
/// checks its own paths ([`Owner::check`]). Every line it prints goes to standard error and
/// starts with `foldbots-node:`. Returns the process's exit status: 0 after a stop by signal, 2
/// for a configuration or start it refuses, 1 when no bot runs, 130 or 143 for SIGINT or SIGTERM
/// while it starts.
pub fn run<E, F, Fut>(path: &Path, engine: F) -> std::process::ExitCode
where
    E: Engine + Provision,
    F: FnOnce(serde_json::Value, Vec<BotId>, Owner) -> Fut,
    Fut: Future<Output = Result<E, String>>,
{
    use std::process::ExitCode;
    let say = |line: &str| eprintln!("foldbots-node: {line}");
    let config = match Config::load(path) {
        Ok(config) => config,
        Err(e) => {
            say(&e.to_string());
            return ExitCode::from(2);
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            say(&format!("cannot start the runtime: {e}"));
            return ExitCode::from(2);
        }
    };
    runtime.block_on(async {
        use tokio::signal::unix::{SignalKind, signal};
        let (Ok(mut term), Ok(mut int), Ok(mut hup)) = (
            signal(SignalKind::terminate()),
            signal(SignalKind::interrupt()),
            signal(SignalKind::hangup()),
        ) else {
            say("cannot handle signals");
            return ExitCode::from(2);
        };
        let room = fds::room();
        if let Some((from, to)) = room.raised {
            say(&format!(
                "raised the soft limit on open files from {from} to the hard limit, {to}"
            ));
        }
        let ids = config.bots.iter().map(|b| b.id.clone()).collect();
        let owner = config.owner.clone();
        let starting = async {
            let engine = engine(config.engine.clone(), ids, owner)
                .await
                .map_err(|e| format!("the engine: {e}"))?;
            Node::start_within(config, engine, room.left)
                .await
                .map_err(|e| e.to_string())
        };
        // A stop signal while the node starts drops the start: what it made goes with it.
        let node = tokio::select! {
            started = starting => started,
            _ = term.recv() => {
                say("stopped by SIGTERM while starting");
                return ExitCode::from(143);
            }
            _ = int.recv() => {
                say("stopped by SIGINT while starting");
                return ExitCode::from(130);
            }
        };
        let node = match node {
            Ok(node) => node,
            Err(e) => {
                say(&e);
                return ExitCode::from(2);
            }
        };
        for bot in node.withdrawn() {
            say(&format!(
                "bot {bot}: does not run; its registration from an earlier run is withdrawn"
            ));
        }
        for refusal in node.refused() {
            say(&format!("bot {}: refused: {}", refusal.bot, refusal.reason));
        }
        let serving = node.serving();
        for (bot, socket) in &serving {
            say(&format!("bot {bot}: serving at {}", socket.display()));
        }
        if serving.is_empty() {
            say("no bot runs");
            return ExitCode::from(1);
        }
        say("ready");
        loop {
            tokio::select! {
                _ = term.recv() => break,
                _ = int.recv() => break,
                _ = hup.recv() => {
                    // Off the runtime's workers: the reload reads a file.
                    let reloaded = tokio::task::block_in_place(|| node.reload_policy());
                    match reloaded {
                        Ok(revision) => say(&format!("policy revision {revision} loaded")),
                        Err(e) => say(&format!("policy reload failed, every tool call is refused until one succeeds: {e}")),
                    }
                }
            }
        }
        for (bot, refused) in node.refusals() {
            for (method, path, times) in refused.iter().take(REFUSALS_SHOWN) {
                say(&format!(
                    "bot {bot}: the exit refused {} {} {times} times",
                    method.escape_debug(),
                    path.escape_debug()
                ));
            }
        }
        drop(node);
        say("stopped");
        ExitCode::SUCCESS
    })
}
