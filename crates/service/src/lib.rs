//! The node service: every bot's exit, one broker behind them, and the launcher settings the
//! engine runs each bot's provider with.
//!
//! [`run`] reads one configuration file ([`config`]), opens the broker on the policy, decides
//! which bots can start (the engine's version, their folder in `run`, room for their descriptors
//! and their provider's input), withdraws every
//! other bot's files and registration, and then for each bot, in [`bot::start`]'s order: writes
//! its launcher settings, opens its exit, checks the settings as the launcher will, writes the
//! program the engine runs in place of the provider (the launcher with those settings), and
//! registers that program with the engine through the engine port ([`broker::Provision`]). The
//! engine starts each provider; the service never does.
//!
//! With an `app` section in the configuration it also takes bots while it runs, each made, changed,
//! stopped and forgotten beside the others ([`app`]), and finds them again by their records
//! ([`records`]). The service of the app asks for that over a socket of this user's alone
//! ([`socket`]), and gets for a bot only an ordinary folder of the owner's home ([`folders`]).
//!
//! # With no wall
//!
//! `"wall": "none"` in the configuration ([`config::Wall`]) takes the jail, the filter and the exits from
//! every bot of the node. A bot is then the owner's user, and **every promise below about what a bot
//! cannot read, write or reach is void**: another bot's files, the owner's login, this service's own
//! files. The broker is there and no bot has a way to it, so a policy's word on publishing holds nobody back
//! either. What stays is what keeps the node in order: the places, the records, the registrations, one
//! session of a bot at a time, the refusal of what the engine sends that the launcher does not know, and
//! that a session's end leaves no process of the owner's user ([`launch::open`]). Only the file says it, for the
//! whole node; nothing falls back to it, and no request of the app's service has a word for it.
//!
//! # What it guarantees
//!
//! - **No bot half confined.** A bot runs only with every part: a failure at any step leaves no
//!   program the engine could start for it, and its exit closed. It is reported, and the other
//!   bots run (`tests/integration/node.rs`).
//! - **No bot half registered.** Before any bot starts, every bot known not to run now (refused
//!   at load, refused in its `run` folder, or gone from the configuration) loses the service's
//!   files in `run` and its registration with the engine. A bot that waits for room
//!   loses its files then, and its registration once every start is over and it found no room; so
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
//! - **A bot from the app is one bot's matter.** Its bad record, a place that touches another's or the
//!   owner's, a name the file has, and a publishing rule its login forbids refuse it alone; the
//!   file's bots, and the policy they share, stay as they are. It comes and goes with no call of
//!   another bot lost (`tests/integration/app.rs`).
//! - **A bot from the app is known before anything of it is there.** Its record is written before its
//!   places and its registration, and removed after them, so a node killed at any point finds at
//!   its next start what each one left belongs to.
//! - **The owner's paths are the owner's.** `run`, the launcher, the policy, the credential, the
//!   extra root, the configuration file, every bot's tools and home, and the engine's own paths
//!   are each named as they resolve, byte for byte, in folders only this user or root can change,
//!   and apart from every place of every bot; a home may hold places and is never in one
//!   ([`config::OwnerPath`]).
//! - **Every launcher field is read here.** A bot's `launch` is read into types and checked field
//!   by field ([`config`] says who checks which), and what the launcher gets is written from
//!   those. A field the launcher gains is refused until the service reads it
//!   (`the_service_reads_every_field_of_the_launchers_settings`).
//! - **Identity is the exit's.** Each bot has its own exit, opened with its own id, and one
//!   broker serves them all, as `node` and `broker` require.
//! - **Neither the engine's tool servers nor the owner's reach a confined provider.** The
//!   launcher drops every one, in an argument and on the provider's standard input, whatever its
//!   name ([`launch::input`]), and gives ours ([`bot::TOOL_SERVER`]) alone. An engine that hands
//!   them another way ([`broker::Provision::tool_server_channel`]) runs no bot, and only a
//!   provider whose input the launcher knows is configured ([`config::ProviderKind`]). The node
//!   suite sends both through each bot's registered program, with two bots at once
//!   (`two_bots_at_once`, `a_refused_run_ends_alone`).
//! - **A run the launcher refuses is told, and ends alone.** The launcher ends a bot's run at the
//!   first argument or line it does not know, and leaves why where no bot can write. The service
//!   says it with the bot's name ([`Node::refused_runs`]); the other bots run on.
//! - **An engine version that was not tested is told, one known not to work runs no bot.** The
//!   engine port says which it is ([`broker::Provision::version`]). The first is a warning at
//!   start ([`Node::warnings`]); with the second, or an engine that does not say, every bot is
//!   refused with the reason, and loses its files and registration of an earlier run.
//! - **A bot runs only with memory for its provider's input.** 176 MiB for each provider process,
//!   the launcher's worst case, are held back at start ([`memory`]).
//! - **The owner's settings cannot redirect the provider.** The socket, the port, the tool
//!   server and the variables of [`SERVICE_VARIABLES`] are the service's; `launch.env` may name
//!   only the variables of [`OWNER_VARIABLES`].
//! - **A bot has the owner's own Claude login only where the owner says so.** That is a word per
//!   bot in the configuration ([`config::CLAUDE_LOGIN`]), never the default, and every other bot
//!   is as before. The service writes the login's path for the launcher, and the token nowhere;
//!   it hands the engine neither. The bot's exit accepts that login's token alone
//!   ([`node::UpstreamAuth::ClaudeLogin`]), and with such a bot the upstream is
//!   [`node::MODEL_API`] or a loopback address, or the node does not start. A policy that lets such
//!   a bot, or one that shares a project of the policy with it, publish without the owner's grant is
//!   refused whole, at the start and at each reload (`tests/integration/claude_login.rs`). A bot counts
//!   once its entry has a `model_credential`, a word typed wrong too, or a `claude_config_dir`, and
//!   also when it is refused itself: it may have written the token there before.
//! - **No bot is shown a Claude login.** One with a place that is, or holds, the login another
//!   bot's `claude_config_dir` names or any bot's `launch.home` holds is refused, whatever pays for
//!   its model calls: it would read the refresh token too. A folder below that holds no login, such
//!   as `~/.claude/skills`, may be shown.
//! - **One bot's checks hold the others back for a bounded time.** At start the service runs the
//!   launcher's checks for each bot, the owner's git among them, for [`bot::CHECK_LIMIT`] at most.
//!   Past it the bot is refused, its git is killed with its process group, and the next bot
//!   starts. The checks make nothing on disk: the bot's git directory is made at its first launch.
//! - **Stopping leaves no socket.** SIGTERM and SIGINT close every exit, which removes its
//!   socket, also while the node starts: then the programs this start wrote go too. SIGHUP
//!   reloads the policy.
//! - **Nothing of the owner's is deleted.** The service writes only in `run/<bot>` and in the home of
//!   the `app` section, and makes in the owner's home the new folder a bot from the app asks for. Of
//!   such a bot that is taken back or forgotten it removes the launcher's folder and the state it made
//!   there, whatever the bot left in them, but for its own git history, which stays in `old` for 30 days
//!   (see [`records`]). So it does with what a bot had in the folder it left for another. The folder
//!   the bot worked in stays, but for one the node made for a bot whose making, or whose move there,
//!   is taken back: that goes if it is empty. In `run/<bot>` it replaces or removes only its own names
//!   (`launch.json`, `provider` and their `.new`), each only when it is a regular file of this
//!   user's with one name. In a bot's `private/refused` it removes each refusal the launcher left
//!   once it told it. A bot whose folder holds anything else is refused, and that entry stays.
//!
//! # Known limits of the MVP
//!
//! - **One project, one bot.** Two bots never share a project folder, so two bots on one
//!   repository need a checkout each. Sharing would let one bot plant scripts, hooks and
//!   settings the other then runs inside its own jail, with its own identity.
//! - **Of the engine's own folder, only its work trees.** A bot's project may be a linked work tree
//!   the engine keeps in its base folder, exactly where the engine puts them; any other place of
//!   a bot there stops the node, and one of those that is gone refuses its bot alone
//!   ([`config::Owner::check_base`]).
//! - **One open conversation of a bot at a time.** The launcher holds a lock in the bot's folder
//!   while a session runs, and an engine may keep a provider alive after its turn. A message to a
//!   second conversation of the bot starts another provider, which waits for the first to end, 10
//!   seconds at most ([`launch::queue`]), and is then refused: the engine shows that turn as
//!   failed, no provider reads the message, and the service says
//!   `bot X: a session was not started just now: another session of this bot is open`. The owner
//!   ends the open one, or waits until the engine does, and sends the message again. What an engine
//!   asks a provider from its own folder, and `--version`, need no lock and answer meanwhile. What
//!   it asks in the project's folder, as when the owner writes a message there, takes the lock like
//!   a conversation. A message sent meanwhile waits for its answer, and runs. Asked beside an open
//!   conversation, it is refused after the same wait and told with the same line, though no message
//!   was lost.
//!
//! # What it does not guarantee
//!
//! - **That a bot keeps the owner's Claude login to itself.** A bot that has it can read its access
//!   token and put it in any text it writes or sends: its answers, which the engine stores, its
//!   project's files, what it gives a tool. Nothing here looks for the token in any of them, and
//!   the owner's grant for a push does not say whether it is in the diff. Another bot that reads
//!   one of those has it too. The policy's check knows only the projects the policy names for both
//!   bots: not the project a bot on the login runs in when its own rules leave it out, nor what
//!   goes from bot to bot through a third, nor two checkouts of one repository. What the token
//!   opens is in [`config`].
//! - **That a bot which had the login has not left its token somewhere.** Once the owner takes the
//!   bot, or its `model_credential`, out of the configuration, nothing here knows it had one.
//! - **Who listens at a gateway on this computer.** With `upstream.origin` a loopback address over
//!   plain HTTP, the exit gives the credential, or the login's token, to whatever has that port.
//!   While the gateway is stopped, any user of this computer may take it.
//! - **A Claude login that appears later.** Which login a bot's places show is judged once, at load.
//! - **A crash of this service.** With a bot on the owner's login, no crash of the launcher or in
//!   the jail leaves a core file or hands anything to a crash handler, or the bot is refused
//!   ([`jail::crashes_leave_nothing`]). The other bots start either way. This process, which reads
//!   a login at each model call and holds the upstream's credential, has the host's own limits.
//! - **What the engine does with a registration.** The engine is trusted to start the bot's
//!   threads with the program it registered, and only with it.
//! - **A registration outlives the service.** Stopped or killed, the service leaves each bot
//!   registered; a provider the engine starts then finds no exit and reaches nothing.
//! - **A provider the engine runs outlives the service.** Its exit is gone; the next start binds
//!   a new one at the same place, and the running provider's next connection reaches it.
//! - **A registration made from another `run`.** A registration is provably this node's only by
//!   its program, `<run>/<bot>/provider` in the `run` of this start. Move `run`, and the old
//!   registration and the old program stay: the bot is refused, or, if it is gone from the
//!   configuration, only named in a line at start. Remove both by hand.
//! - **An owner's change to a bot's own registration as the node writes it.** The engine port
//!   changes one registration and sends no other. A change made under a bot's name between the
//!   port's read and its write may be lost.
//! - **Git calls.** The broker has no git port here: every `git_import` and `git_publish` is
//!   refused.
//! - **A cap on the process's memory.** Each exit bounds its own; the process holds the sum.
//!   The service sums descriptors ([`fds`]) and what the launcher reads for each provider
//!   ([`memory`]), and nothing else: not what a provider takes in its jail.
//! - **An engine changed while the node runs.** Its version is read once, at start.
//! - **The provider's own version.** The node knows no version of the provider in the jail: the
//!   launcher refuses what it does not know in the engine's lines to it, whatever its version.
//! - **How the engine hands its tool-server token.** An argument and standard input are closed.
//!   An engine that says it hands its tool servers another way runs no bot; one that says so
//!   wrongly is caught only by its own contract suite.
//! - **Which thread ids exist.** A bot can make the service ask the engine to locate any thread
//!   id. The answer is the same refusal for a thread missing and one out of reach; their timing
//!   may differ, bounded by the bot's engine call slots.
//! - **That a folder given to a bot from the app holds nothing the owner would not give.** What the rules
//!   for folders cannot see is in [`folders`]: among it a copy of a home deep inside, the settings of a
//!   project in a folder of several, and what changes in a folder while its bot runs.
//! - **The places of the app's service, before it names them.** They are told to the node by the
//!   service at each start, and not kept. A bot from the app that was for good and works in one runs from
//!   the node's start until then, and is stopped ([`Node::forbid`]).
//! - **A mount made after the check.** Places and owner's paths are judged on disk once, at
//!   load.
//! - **What is judged again when it is used.** Every file below sits in folders only this user and
//!   root can change ([`config::Owner::check`]), so past the load only they can swap one.
//!   - The policy: at each load, on the open file, for the owner, mode, link count and type it
//!     had at start ([`config::PolicyFile::open`]). One that differs is a failed reload.
//!   - A Claude login: at each session, by the launcher, and at each model call, by the exit.
//!   - The credential and the engine's session: once per start, on the open file, by their
//!     readers. Neither is read again.
//!   - The extra root: not judged again. The exit reads it by its path when it opens.
//!   - The launcher: not judged again. The engine starts it by its path, with the service not
//!     there to look. The launcher judges its own tools and settings at each start.

pub mod app;
pub mod bot;
pub mod config;
pub mod fds;
pub mod folders;
pub mod memory;
mod policy;
pub mod records;
pub mod socket;
pub mod steps;

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use broker::{
    BotId, Broker, Engine, EngineError, EngineVersion, Launch, Policy, PolicyError, ProjectId,
    ProviderStart, Provision, Slot, ThreadEntry, ThreadId, ThreadView, Timing,
};
use node::Credential;

/// A kind of request an exit refused: its method, its path as the exit logs it, and how many
/// times.
pub type Refused = (String, String, usize);

/// How long [`run`] waits, once it has stopped, for a bot's checks that still run.
const STOP_GRACE: Duration = Duration::from_secs(2);

/// How often [`run`] looks for what the launcher refused.
const REFUSED_RUNS_EVERY: Duration = Duration::from_secs(1);

/// How often [`run`] goes on with what waits ([`Node::go_on`]).
const GO_ON_EVERY: Duration = Duration::from_secs(10);

/// How many kinds of refused request [`run`] reports per bot when it stops.
pub const REFUSALS_SHOWN: usize = 20;

use app::AppBots;
pub use bot::{OPEN_VARIABLES, OWNER_VARIABLES, PROVIDER_PORT, SERVICE_VARIABLES, exit_config};
use config::{BotConfig, CLAUDE_LOGIN, Config, Owner, Refusal, Wall};
use node_protocol::Question;
use policy::Joint;
use socket::{Asked, Door};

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

/// What bots may still take of the two resources the service sums across them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    /// Descriptors of this process ([`fds`]).
    pub descriptors: usize,
    /// Bytes of the host's memory ([`memory`]).
    pub memory: u64,
}

impl Room {
    /// `descriptors`, and the memory available now.
    fn now(descriptors: usize) -> Room {
        Room {
            descriptors,
            memory: memory::room(),
        }
    }

    /// Takes one bot's share, or leaves the room as it is when it does not hold it.
    fn take(&mut self, bot: Room) -> bool {
        let fits = self.descriptors >= bot.descriptors && self.memory >= bot.memory;
        if fits {
            self.descriptors -= bot.descriptors;
            self.memory -= bot.memory;
        }
        fits
    }

    fn give(&mut self, bot: Room) {
        self.descriptors = self.descriptors.saturating_add(bot.descriptors);
        self.memory = self.memory.saturating_add(bot.memory);
    }

    /// Why one more bot does not fit.
    fn lacks(&self, bot: Room) -> String {
        if self.descriptors < bot.descriptors {
            return format!(
                "the process's descriptor limit leaves no room for another bot ({} each): raise \
                 the hard limit (ulimit -Hn)",
                bot.descriptors
            );
        }
        format!(
            "the host's memory leaves no room for another bot: {} MiB of what is available are \
             left, and what the launcher reads for one provider may take {} MiB",
            self.memory >> 20,
            bot.memory >> 20
        )
    }
}

/// A running node. Dropping it closes every exit and removes every socket.
pub struct Node<E: Engine> {
    config: Arc<Config>,
    engine: Arc<E>,
    credential: Option<Credential>,
    /// Why no bot runs with this engine, if none does.
    no_engine: Option<String>,
    joint: Arc<Joint>,
    /// The bots from the app, when the configuration takes any.
    app: Option<AppBots>,
    broker: Broker<Shared<E>>,
    running: Vec<bot::Running>,
    refused: Vec<Refusal>,
    withdrawn: Vec<BotId>,
    unproven: Vec<(BotId, PathBuf)>,
    warnings: Vec<String>,
    /// What there is to say of the bots from the app since [`Node::said`] was asked.
    said: Vec<String>,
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

/// The bots a start refuses, each once: a second reason for the same bot is added to its first.
#[derive(Default)]
struct Refusals(Vec<Refusal>);

impl Refusals {
    fn say(&mut self, bot: &str, reason: String) {
        match self.0.iter_mut().find(|r| r.bot == bot) {
            Some(first) => {
                first.reason.push_str("; ");
                first.reason.push_str(&reason);
            }
            None => self.0.push(Refusal {
                bot: bot.to_owned(),
                reason,
            }),
        }
    }

    fn has(&self, bot: &str) -> bool {
        self.0.iter().any(|r| r.bot == bot)
    }
}

impl<E: Engine + Provision> Node<E> {
    /// Opens the broker on the policy, then starts each bot that passed the configuration's
    /// checks, then each from the app that its record says runs, or leaves those to [`Node::go_on`] when it
    /// takes long to know whether they may ([`app`]), with the descriptors [`fds::room`]
    /// and the memory [`memory::room`] leave. A bot that fails is refused alone.
    /// Call it in a Tokio runtime.
    pub async fn start(config: Config, engine: E) -> Result<Node<E>, StartError> {
        Node::start_within(config, engine, Room::now(fds::room().left)).await
    }

    /// [`Node::start`] with `room` for bots.
    pub async fn start_within(
        mut config: Config,
        engine: E,
        mut room: Room,
    ) -> Result<Node<E>, StartError> {
        let engine = Arc::new(engine);
        let mut app = None;
        let mut strays = Vec::new();
        if let Some(section) = config.app.take() {
            let mut refused = Vec::new();
            let bots = AppBots::open(section, &config, &mut refused).map_err(StartError)?;
            config.refused.extend(refused);
            strays = bots.strays().map_err(StartError)?;
            app = Some(bots);
        }
        let app_on_login = app.as_ref().is_some_and(|app| app.app().on_login());
        let steps = app
            .as_ref()
            .map(|app| app.app().steps.clone())
            .unwrap_or_default();
        let joint = Arc::new(Joint::new(
            config.policy.clone(),
            config.asks_for_login.clone(),
            app_on_login,
        ));
        let source = joint.clone();
        let (broker, loaded) = Broker::open_reading(
            move || source.read(),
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
        let per_bot = per_bot(engine.as_ref());
        let whole = room;
        let mut refused = Refusals(config.refused.clone());
        let (mut warnings, no_engine) = judged(engine.version().await);
        if config.wall == Wall::None {
            warnings.insert(0, NO_WALL.into());
        }
        warnings.extend(strays);

        // What the engine holds, read once before any bot starts.
        let listed = match engine.registered().await {
            Ok(listed) => listed,
            Err(_) => {
                refused.say(
                    "*",
                    "the engine's registrations cannot be listed: a bot that does not run now \
                     may still be registered"
                        .into(),
                );
                Vec::new()
            }
        };
        let ours = |bot: &BotId, start: &ProviderStart| is_ours(run, bot, start);
        let unproven: Vec<(BotId, PathBuf)> = listed
            .iter()
            .filter(|(bot, start)| !ours(bot, start))
            .map(|(bot, start)| (bot.clone(), start.program.clone()))
            .collect();

        // Which bots start, decided before any does.
        let mut chosen = VecDeque::new();
        let mut waiting = VecDeque::new();
        for bot in &config.bots {
            if let Some(reason) = &no_engine {
                refused.say(bot.id.as_str(), reason.clone());
                continue;
            }
            if let Some(reason) = another_program(run, &listed, &bot.id) {
                refused.say(bot.id.as_str(), reason);
                continue;
            }
            match bot::folder(run, bot.id.as_str()) {
                Err(reason) => refused.say(bot.id.as_str(), reason),
                Ok(folder) if room.take(per_bot) => {
                    chosen.push_back((bot, folder));
                }
                Ok(folder) => {
                    // It may never start, and another bot starts first: the program of an earlier
                    // run goes now, so what is still registered starts nothing meanwhile.
                    match bot::clear(&folder) {
                        Ok(()) => waiting.push_back((bot, folder)),
                        Err(reason) => refused.say(bot.id.as_str(), reason),
                    }
                }
            }
        }
        // Of one whose name the file has, nothing is in `run`.
        let from_app = app.iter().flat_map(|app| app.to_start());
        let from_app = from_app.filter(|bot| !config.names(bot));
        let from_app: Vec<String> = from_app.map(str::to_owned).collect();
        let keep: HashSet<&str> = chosen
            .iter()
            .chain(&waiting)
            .map(|(b, _)| b.id.as_str())
            .chain(from_app.iter().map(String::as_str))
            .collect();
        let withdrawn = withdraw(run, &keep, &listed, engine.as_ref(), &mut refused).await;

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
                &steps,
            )
            .await;
            match started {
                Ok(running) => partial.running.push(running),
                Err(failed) => {
                    let reason = undo(run, bot, &folder, engine.as_ref(), failed.why).await;
                    partial.folders.pop();
                    refused.say(bot.id.as_str(), reason);
                    // Its share goes to the first bot that waits for room.
                    room.give(per_bot);
                    if !waiting.is_empty() && room.take(per_bot) {
                        chosen.extend(waiting.pop_front());
                    }
                }
            }
        }
        // Only now is a bot that waited and found no room known not to run.
        for (bot, folder) in waiting {
            let reason = room.lacks(per_bot);
            let reason = undo(run, bot, &folder, engine.as_ref(), reason).await;
            refused.say(bot.id.as_str(), reason);
        }
        let unfinished = app.as_ref().map(AppBots::unfinished);
        // Their programs go too when a stop signal cuts this start short.
        let folders = from_app.iter().map(|bot| run.join(bot));
        partial.folders.extend(folders);
        let mut node = Node {
            config: Arc::new(config),
            engine,
            credential,
            no_engine,
            joint,
            app,
            broker,
            running: std::mem::take(&mut partial.running),
            refused: refused.0,
            withdrawn,
            unproven,
            warnings,
            said: Vec::new(),
        };
        node.start_app(whole).await;
        node.finish(unfinished.unwrap_or_default()).await;
        partial.folders.clear();
        Ok(node)
    }
}

const NO_WALL: &str = "this node has no wall (\"wall\": \"none\"): any bot, and any device that talks to one, \
                       can do on this computer what this user can";

/// What one bot may take of each resource, at its worst.
fn per_bot<E: Provision>(engine: &E) -> Room {
    Room {
        descriptors: fds::per_bot(engine.descriptors_per_call()),
        memory: memory::PER_BOT,
    }
}

/// Whether `start` is what this node registers for `bot`.
fn is_ours(run: &Path, bot: &BotId, start: &ProviderStart) -> bool {
    start.program == bot::program(run, bot.as_str())
}

/// Why `bot` does not run while the engine lists a registration of its name that is not this node's.
fn another_program(run: &Path, listed: &[(BotId, ProviderStart)], bot: &BotId) -> Option<String> {
    let (_, start) = listed
        .iter()
        .find(|(b, start)| b == bot && !is_ours(run, b, start))?;
    Some(format!(
        "the engine holds a registration under this bot's name that this node cannot prove its own \
         (it starts {}): it is left as it is",
        start.program.display()
    ))
}

/// Why `policy` is refused while the bots of `with_login` ask for the owner's own login, if it is: a
/// bot that publishes alone is one of them, or shares a project with one and can read there what
/// that one wrote.
fn publishes_a_login(policy: &Policy, with_login: &[BotId]) -> Option<String> {
    policy.publishing_alone().into_iter().find_map(|bot| {
        let is = if with_login.contains(bot) {
            "that bot is".to_owned()
        } else {
            let holder = with_login
                .iter()
                .find(|holder| policy.share_a_project(bot, holder))?;
            format!(
                "that bot shares a project with bot {:?}, which is",
                holder.as_str()
            )
        };
        Some(format!(
            "it gives bot {:?} the git mode own_branches, and {is} set for the owner's \
             Claude login (\"model_credential\": {CLAUDE_LOGIN:?}, or another value of it, or a \
             claude_config_dir). It could publish the login's access token \
             with no one looking. Give it approve_push or approve, and look for the token in \
             the whole diff before you approve a push: the approval does not say it is there",
            bot.as_str()
        ))
    })
}

/// What the engine's version means for this node: the warnings to show, and why no bot runs, if
/// none does.
fn judged(version: Result<EngineVersion, EngineError>) -> (Vec<String>, Option<String>) {
    match version {
        Ok(EngineVersion::Tested(_)) => (Vec::new(), None),
        Ok(EngineVersion::Untested(version)) => {
            let warning = format!(
                "the engine's version {} was not tested with this node. The bots run; a bot's run \
                 ends if the engine sends its provider something the launcher does not know",
                shown(&version)
            );
            (vec![warning], None)
        }
        Ok(EngineVersion::Incompatible { version, why }) => {
            let reason = format!(
                "the engine's version {} is known not to work with this node: {}",
                shown(&version),
                shown(&why)
            );
            (Vec::new(), Some(reason))
        }
        Err(_) => (
            Vec::new(),
            Some("the engine's version cannot be read, so whether it works is not known".into()),
        ),
    }
}

/// The most characters shown of what an engine says of itself.
const MOST_SHOWN: usize = 200;

/// At most [`MOST_SHOWN`] characters of `text`, on one line.
fn shown(text: &str) -> String {
    one_line(text.chars().take(MOST_SHOWN))
}

/// `text` with its control characters escaped, so it stays one line of the owner's terminal.
fn one_line(text: impl Iterator<Item = char>) -> String {
    text.map(|c| match c.is_control() {
        true => c.escape_default().to_string(),
        false => c.to_string(),
    })
    .collect()
}

/// Clears what `bot` left in its folder, its registration included when it is provably this
/// node's, and says why it does not run.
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
    let start = ProviderStart {
        program: bot::program(run, bot.id.as_str()),
    };
    match engine.registered().await {
        Ok(registered) => {
            let ours = registered.iter().any(|(b, s)| *b == bot.id && *s == start);
            if ours && engine.unregister(&bot.id, &start).await.is_err() {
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

const WITHDRAWN: &str = "its registration from an earlier run is withdrawn";
const STAYS_REGISTERED: &str = "the engine refused to withdraw its registration from an earlier run: it \
                                may still start this bot's provider";

const MAY_STAY_REGISTERED: &str =
    "the engine does not say what it holds, so it may still be registered";

/// Removes the service's files for every bot folder in `run` but `keep`'s, and withdraws every
/// registration of `listed` that is provably this node's, but `keep`'s. Returns the bots gone
/// from the configuration that were withdrawn. A bot refused at this start has its withdrawal,
/// or its failure, added to its refusal; a failure for a bot gone from the configuration is a
/// refusal of its own.
async fn withdraw<E: Provision>(
    run: &Path,
    keep: &HashSet<&str>,
    listed: &[(BotId, ProviderStart)],
    engine: &E,
    refused: &mut Refusals,
) -> Vec<BotId> {
    let entries = std::fs::read_dir(run).into_iter().flatten().flatten();
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if keep.contains(name.as_str()) || !is_dir {
            continue;
        }
        if let Err(e) = bot::clear(&entry.path()) {
            refused.say(&name, format!("its files from an earlier run stay: {e}"));
        }
    }
    let mut withdrawn = Vec::new();
    for (bot, start) in listed {
        let ours = start.program == bot::program(run, bot.as_str());
        if keep.contains(bot.as_str()) || !ours {
            continue;
        }
        let refused_now = refused.has(bot.as_str());
        match engine.unregister(bot, start).await {
            Ok(()) if refused_now => refused.say(bot.as_str(), WITHDRAWN.into()),
            Ok(()) => withdrawn.push(bot.clone()),
            Err(_) => refused.say(bot.as_str(), STAYS_REGISTERED.into()),
        }
    }
    withdrawn
}

/// Leaves the engine nothing of `bot`, which was refused, to start, and says what came of it when there
/// was something or it stays.
async fn withdraw_one<E: Provision>(run: &Path, bot: &str, engine: &E) -> Option<String> {
    if let Err(e) = bot::clear(&run.join(bot)) {
        return Some(format!("its files from an earlier run stay: {e}"));
    }
    let id = BotId::new(bot);
    let listed = engine.registered().await.ok()?;
    let (_, start) = listed
        .iter()
        .find(|(listed, start)| *listed == id && is_ours(run, listed, start))?;
    Some(match engine.unregister(&id, start).await {
        Ok(()) => WITHDRAWN.into(),
        Err(_) => STAYS_REGISTERED.into(),
    })
}

impl<E: Engine> Node<E> {
    /// The bots refused, with why.
    pub fn refused(&self) -> &[Refusal] {
        &self.refused
    }

    /// What the owner should know of a node that runs: that it has no wall, an engine version that was not
    /// tested.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// The bots gone from the configuration whose registration from an earlier run this start
    /// withdrew. A bot is in at most one of [`Node::serving`], [`Node::refused`] and this.
    pub fn withdrawn(&self) -> &[BotId] {
        &self.withdrawn
    }

    /// The registrations the engine lists under a name the engine port gives a bot that this
    /// node cannot prove its own, with the program each starts: another node's, one from a
    /// `run` folder that moved, or the owner's. Each is left as it is.
    pub fn unproven(&self) -> &[(BotId, PathBuf)] {
        &self.unproven
    }

    /// The bots that run behind a wall, with their sockets. With no wall there is none.
    pub fn serving(&self) -> Vec<(BotId, PathBuf)> {
        let served =
            |r: &bot::Running| Some((r.id.clone(), r.exit.as_ref()?.socket().to_path_buf()));
        self.running.iter().filter_map(served).collect()
    }

    /// Gives `tell` what the launcher refused and was not told yet, each with its bot and why: a
    /// run ended for what the engine sent, or a second session. Each is told once, by this start or
    /// a later one, however many come at once; one from before this start is told at the first
    /// call. The launcher's file of each goes only after `tell` returns, so one a service was
    /// telling as it was killed is told again by the next.
    pub fn refused_runs(&mut self, mut tell: impl FnMut(&BotId, &str)) {
        for r in &mut self.running {
            r.refused.untold(|why| tell(&r.id, why));
        }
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
                for d in r.exit.iter().flat_map(node::Exit::decisions) {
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

    /// Reads the owner's policy file again and joins the rules of the bots from the app to it.
    /// Returns the file's revision.
    pub fn reload_policy(&self) -> Result<u64, PolicyError> {
        let joined = self.broker.reload()?;
        Ok(self.joint.revision().unwrap_or(joined))
    }

    /// Whether the node takes bots from the app, and so stays up with none.
    pub fn takes_bots(&self) -> bool {
        self.app.is_some()
    }
}

/// Runs the node from the configuration at `path` until SIGTERM or SIGINT, and reloads the policy
/// on SIGHUP. `engine` builds the engine, in the runtime, from the configuration's `engine`
/// section, the ids of the bots that passed its checks, every bot's places, against which it
/// checks its own paths ([`Owner::check`]), and the node's own folder, `run`, where it may keep a folder
/// of its own under a name that begins with a dot, as no bot's does. With the engine it gives the bots refused there
/// ([`Owner::check_base`]). Every line it prints goes to standard error and
/// starts with `foldbots-node:`. Returns the process's exit status: 0 after a stop by signal, 2
/// for a configuration or start it refuses, 1 when no bot runs and none may come from the app, 130 or 143 for SIGINT or SIGTERM
/// while it starts.
pub fn run<E, F, Fut>(path: &Path, engine: F) -> std::process::ExitCode
where
    E: Engine + Provision,
    F: FnOnce(serde_json::Value, Vec<BotId>, Owner, PathBuf) -> Fut,
    Fut: Future<Output = Result<(E, Vec<Refusal>), String>>,
{
    use std::process::ExitCode;
    let say = |line: &str| eprintln!("foldbots-node: {line}");
    let mut config = match Config::load(path) {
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
    let code = runtime.block_on(async {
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
        // Before anything of the node is touched: another node may have it.
        let mut door = match config.app.as_ref().map(|app| Door::open(&app.node())) {
            None => None,
            Some(Ok(door)) => Some(door),
            Some(Err(e)) => {
                say(&format!("the socket the app asks this node by: {e}"));
                return ExitCode::from(2);
            }
        };
        let ids = config.bots.iter().map(|b| b.id.clone()).collect();
        let owner = config.owner.clone();
        let run = config.run.path().to_owned();
        let starting = async {
            let (engine, refused) = engine(config.engine.clone(), ids, owner, run)
                .await
                .map_err(|e| format!("the engine: {e}"))?;
            for refusal in refused {
                config.refuse(refusal);
            }
            Node::start_within(config, engine, Room::now(room.left))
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
        let mut node = match node {
            Ok(node) => node,
            Err(e) => {
                say(&e);
                return ExitCode::from(2);
            }
        };
        for warning in node.warnings() {
            say(&format!("warning: {warning}"));
        }
        for (bot, program) in node.unproven() {
            say(&format!(
                "bot {bot}: the engine lists a registration under this name that this node cannot \
                 prove its own (it starts {}); it is left as it is",
                program.display()
            ));
        }
        for bot in node.withdrawn() {
            say(&format!(
                "bot {bot}: does not run; its registration from an earlier run is withdrawn"
            ));
        }
        for refusal in node.refused() {
            say(&format!("bot {}: refused: {}", refusal.bot, refusal.reason));
        }
        for running in &node.running {
            say(&running.how());
        }
        let none = node.running.is_empty();
        if none && !node.takes_bots() {
            say("no bot runs");
            return ExitCode::from(1);
        }
        match &node.no_engine {
            Some(why) => say(&format!(
                "no bot runs, and none from the app can until the node starts again: {why}"
            )),
            None if none => say("no bot runs: waiting for one from the app"),
            None => {}
        }
        say("ready");
        let mut look = tokio::time::interval(REFUSED_RUNS_EVERY);
        look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut go_on = tokio::time::interval(GO_ON_EVERY);
        go_on.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut told = Told::default();
        loop {
            // A caller that asks again and again is told once.
            for line in node.said() {
                if told.is_new(&line, Instant::now()) {
                    say(&line);
                }
            }
            tokio::select! {
                asked = next(&mut door) => {
                    // Dropped at a signal, a step leaves what a kill there would.
                    tokio::select! {
                        _ = term.recv() => break,
                        _ = int.recv() => break,
                        () = answered(&mut node, door.as_ref(), asked, say) => {}
                    }
                }
                () = async {
                    tokio::select! {
                        _ = go_on.tick() => {}
                        () = node.arrival() => {}
                    }
                } => {
                    tokio::select! {
                        _ = term.recv() => break,
                        _ = int.recv() => break,
                        () = node.go_on() => {}
                    }
                }
                _ = look.tick() => {
                    // Off the runtime's workers: it reads a small folder for each bot.
                    tokio::task::block_in_place(|| {
                        node.refused_runs(|bot, why| say(&format!("bot {bot}: {why}")));
                    });
                }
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
    });
    // A bot's checks may still wait on a file that never answers: the process ends without them.
    runtime.shutdown_timeout(STOP_GRACE);
    code
}

/// How long a line about a bot from the app is not said again.
const SAID_ONCE_IN: Duration = Duration::from_secs(600);

/// The most lines [`Told`] remembers.
const TOLD_MAX: usize = 64;

/// What was said of late, the oldest first.
#[derive(Default)]
struct Told(VecDeque<(Instant, String)>);

impl Told {
    /// Whether `line` is to be said `now`: not when it was a little while ago.
    fn is_new(&mut self, line: &str, now: Instant) -> bool {
        self.0
            .retain(|(at, _)| now.duration_since(*at) < SAID_ONCE_IN);
        if self.0.iter().any(|(_, told)| told == line) {
            return false;
        }
        if self.0.len() == TOLD_MAX {
            self.0.pop_front();
        }
        self.0.push_back((now, line.to_owned()));
        true
    }
}

/// The next question at `door`, if there is one.
async fn next(door: &mut Option<Door>) -> Asked {
    let asked = match door {
        Some(door) => door.next().await,
        None => None,
    };
    match asked {
        Some(asked) => asked,
        None => std::future::pending().await,
    }
}

/// Answers `asked`: a list of folders beside the node, and anything else before it goes on.
async fn answered<E: Engine + Provision>(
    node: &mut Node<E>,
    door: Option<&Door>,
    asked: Asked,
    say: impl Fn(&str) + Send + 'static,
) {
    if let (Question::Folders { path, after }, Some(door)) = (&asked.question, door)
        && let Ok(listing) = node.listing(path.clone(), after.clone())
    {
        return door.list(asked, listing, say);
    }
    let answer = node.answer(asked.question.clone(), asked.limit).await;
    asked.answer(answer);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two callers whose questions fail in turn do not fill the terminal.
    #[test]
    fn a_line_is_said_once_in_a_while() {
        let (mut told, now) = (Told::default(), Instant::now());
        for (line, new) in [("a", true), ("b", true), ("a", false), ("b", false)] {
            assert_eq!(told.is_new(line, now), new, "{line}");
        }
        assert!(told.is_new("a", now + SAID_ONCE_IN));
        for number in 0..2 * TOLD_MAX {
            assert!(told.is_new(&number.to_string(), now + SAID_ONCE_IN));
        }
        assert_eq!(told.0.len(), TOLD_MAX);
    }
}
