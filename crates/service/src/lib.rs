//! The node service: every bot's exit, one broker behind them, and the launcher settings the
//! engine runs each bot's provider with.
//!
//! [`run`] reads one configuration file ([`config`]), opens the broker on the policy, and for
//! each bot, in [`bot::start`]'s order: writes its launcher settings, opens its exit, checks the
//! settings as the launcher will, writes the program the engine runs in place of the provider
//! (the launcher with those settings), and registers that program with the engine through the
//! engine port ([`broker::Provision`]). The engine starts each provider; the service never does.
//!
//! # What it guarantees
//!
//! - **No bot half confined.** A bot runs only with every part: a failure at any step leaves no
//!   program the engine could start for it, and its exit closed. It is reported, and the other
//!   bots run (`tests/node.rs`).
//! - **Two bots share no place.** The configuration is refused when one bot's socket folder,
//!   launcher folder or state is, holds or is held by any place of another bot, by canonical
//!   path; two bots may share one project, each through its own filter, and read-only paths.
//!   Ids are unique in any letter case ([`config`]).
//! - **Identity is the exit's.** Each bot has its own exit, opened with its own id, and one
//!   broker serves them all, as `node` and `broker` require.
//! - **The engine's tool servers never reach a confined provider.** Every bot's settings strip
//!   the servers the engine names ([`broker::Provision::tool_servers`]), and only a provider that
//!   takes them in an argument is configured ([`config::ProviderKind`]).
//! - **The owner's settings cannot redirect the provider.** The socket, the port, the servers to
//!   strip and the provider's model variables ([`PROVIDER_VARIABLES`]) are the service's.
//! - **Stopping leaves no socket.** SIGTERM and SIGINT close every exit, which removes its
//!   socket. SIGHUP reloads the policy.
//! - **Nothing of the owner's is deleted.** The service writes only in `run/<bot>`, and refuses a
//!   bot whose folder there holds a file it does not write.
//!
//! # What it does not guarantee
//!
//! - **What the engine does with a registration.** The engine is trusted to start the bot's
//!   threads with the program it registered, and only with it.
//! - **A registration outlives the service.** Stopped or killed, the service leaves each bot
//!   registered; a provider the engine starts then finds no exit and reaches nothing.
//! - **A provider the engine runs outlives the service.** Its exit is gone; the next start binds
//!   a new one at the same place, and the running provider's next connection reaches it.
//! - **Git calls.** The broker has no git port here: every `git_import` and `git_publish` is
//!   refused.
//! - **A cap on the process's memory.** Each exit bounds its own; the process holds the sum.
//!   See [`fds`] for descriptors, the one resource the service sums itself.

pub mod bot;
pub mod config;
pub mod fds;

use std::path::PathBuf;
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

pub use bot::{PROVIDER_PORT, PROVIDER_VARIABLES, exit_config};
use config::{Config, Refusal};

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
}

impl<E: Engine + Provision> Node<E> {
    /// Opens the broker on the policy, then starts each bot that passed the configuration's
    /// checks. A bot that fails is refused alone. Call it in a Tokio runtime.
    pub async fn start(config: Config, engine: E) -> Result<Node<E>, StartError> {
        let engine = Arc::new(engine);
        let (broker, loaded) =
            Broker::open(&config.policy, Shared(engine.clone()), Timing::default())
                .map_err(|e| StartError(e.to_string()))?;
        loaded.map_err(|e| StartError(format!("the policy {}: {e}", config.policy.display())))?;
        let mut refused = config.refused.clone();
        let mut running = Vec::new();
        let mut room = fds::room();
        for bot in &config.bots {
            if room < fds::PER_BOT {
                refused.push(Refusal {
                    bot: bot.id.to_string(),
                    reason: format!(
                        "the process's descriptor limit leaves no room for another exit ({} each): \
                         raise the hard limit (ulimit -Hn)",
                        fds::PER_BOT
                    ),
                });
                continue;
            }
            room -= fds::PER_BOT;
            match bot::start(bot, &config, broker.clone(), engine.as_ref()).await {
                Ok(bot) => running.push(bot),
                Err(reason) => refused.push(Refusal {
                    bot: bot.id.to_string(),
                    reason,
                }),
            }
        }
        Ok(Node {
            broker,
            running,
            refused,
        })
    }
}

impl<E: Engine> Node<E> {
    /// The bots refused, with why.
    pub fn refused(&self) -> &[Refusal] {
        &self.refused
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
/// section and the ids of the bots that passed its checks. Every line it prints goes to standard
/// error and starts with `foldbots-node:`. Returns the process's exit status: 0 after a stop by
/// signal, 2 for a configuration or start it refuses, 1 when no bot runs.
pub fn run<E, F, Fut>(path: &std::path::Path, engine: F) -> std::process::ExitCode
where
    E: Engine + Provision,
    F: FnOnce(serde_json::Value, Vec<BotId>) -> Fut,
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
        let ids = config.bots.iter().map(|b| b.id.clone()).collect();
        let engine = match engine(config.engine.clone(), ids).await {
            Ok(engine) => engine,
            Err(e) => {
                say(&format!("the engine: {e}"));
                return ExitCode::from(2);
            }
        };
        let node = match Node::start(config, engine).await {
            Ok(node) => node,
            Err(e) => {
                say(&e.to_string());
                return ExitCode::from(2);
            }
        };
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
                _ = hup.recv() => match node.reload_policy() {
                    Ok(revision) => say(&format!("policy revision {revision} loaded")),
                    Err(e) => say(&format!("policy reload failed, every tool call is refused until one succeeds: {e}")),
                },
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
