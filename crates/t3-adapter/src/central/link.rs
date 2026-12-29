//! What the connector asks of T3 Code: one connection for all bots, and the calls that make a
//! bot's thread and send it what its owner wrote.
//!
//! **A bot's text reaches only that bot's confined instance.** Every message names the bot's own
//! instance, whatever the thread says, and is sent only after T3 Code's settings showed that
//! instance there, on, and starting the program the node service made for the bot. The thread itself
//! is put on that instance too, for the turns T3 Code begins without a message of ours, and T3 Code
//! is told to write no title from its messages, which it would ask of an instance of its choice.
//! Other clients can still send the thread elsewhere: `follow.rs` ends that and tells it.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::time::{Duration, SystemTime};

use broker::EngineVersion;
use client_contract::{BotId, ChannelId, FileMissing, MessageId as OwnerMessage};
use serde_json::Value;
use tokio::sync::{Mutex, Notify, watch};
use tokio::time::Instant;

use super::doing::Doing;
use super::ids::{self, Does};
use super::say::{Said, clean, say};
use central::engine::Turn;

use super::turns::{Hears, Names};
use crate::T3Error;
use crate::client::Connection;
use crate::command::{
    AfterLimit, Command, DispatchMode, InteractionMode, MessageDispatch, ModelSelection,
    RuntimeMode, ThreadCreate,
};
use crate::engine::{BOT_DRIVER, known, program_of, shown_as, thread_deleted, thread_not_found};
use crate::gate::{self, AskEnvironment, AskFile, AskProjects, NameInstance};
use crate::ids::{CommandId, MessageId, ProjectId, ProviderInstanceId, RunId, ThreadId};
use crate::model::{Actor, CreationSource, ListedProject, Message, Role, ThreadSummary};
use crate::requests::{held_by_the_limit, refused_before, taken_elsewhere};
use crate::rpc::{
    CreateProject, DispatchCommand, GetSettings, GetThreadSummary, GetThreadTurns, GetThreadWork,
    Rpc,
};
use crate::turn::{ProviderSession, RunStands, RunStatus, ThreadTurns, ThreadWork};

/// How long T3 Code may take to answer one call.
const CALL: Duration = Duration::from_secs(10);

/// How many ids one command goes through at once, past those T3 Code refused before.
const ATTEMPTS: u32 = 64;

/// How many threads past the bot's last one are looked for at each start. Past as many that were
/// deleted, the next message finds the thread.
const AHEAD: u32 = 8;

/// How many times the connector looks whether what it set on a thread is so.
const ROUNDS: u32 = 8;

/// How many times the connector looks whether a bot that left a channel stopped there, and how long it waits
/// between. After that the central service has it look again.
const STOPS: u32 = 10;
const STOPPING: Duration = Duration::from_millis(200);

/// How long the node service may take to register a bot again that was resumed, before the terminal says that
/// it is not.
const COMES_BACK: Duration = Duration::from_secs(30);

/// How long after it had a bot's instance named the connector does not ask for it again.
const NAMES_EVERY: Duration = Duration::from_secs(60);

/// The reason T3 Code keeps at a turn that this program stopped for its mode. After a start of this program
/// it is all that tells such a turn from one that somebody else stopped: with other words here, what an earlier
/// version stopped goes unknown.
pub(super) const CUT: &str =
    "Stopped by Foldbots: the turn ran in a mode in which the bot does not ask first";

/// What stands in the way of a bot, in words for its owner. None of them holds a word T3 Code said:
/// its reasons can quote what the owner wrote, now or before.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub(super) enum Trouble {
    #[error("T3 Code cannot be reached ({0})")]
    Unreachable(&'static str),
    #[error("the node service does not answer. Is `foldbots-node` running?")]
    NoNode,
    #[error(
        "T3 Code does not take the node service's session: it ended, was taken back, or is of \
         another T3 Code. Make another, put it in the file that `engine.session` of the node \
         service's file names, and start the node service again"
    )]
    Session,
    #[error("the node service refused {0}. Its terminal says why")]
    NotLet(&'static str),
    /// The connection is as good as it was.
    #[error(
        "T3 Code did not give the node service what it asked for ({0}). This program tries again"
    )]
    NoAnswer(&'static str),
    #[error("T3 Code {0} does not work with this program")]
    Incompatible(String),
    #[error(
        "its provider instance is not registered, or is off, or its settings were changed in T3 \
         Code. Nothing is sent to it, and what you write waits. Start `foldbots-node` again: it \
         puts them back, or says why not"
    )]
    NotRegistered,
    #[error(
        "its thread in T3 Code is archived. Nothing is sent to it, and what you write waits until \
         you take the thread out of the archive there"
    )]
    Archived,
    #[error(
        "its thread in T3 Code was deleted, with what the bot remembered. What you write goes on in \
         another"
    )]
    Deleted,
    #[error(
        "its thread in T3 Code works in another folder than the one the node service gives it. \
         Nothing is sent to it, and what you write waits. Give the bot its old folder back, or \
         delete the thread in T3 Code: what you wrote then begins another, where the bot remembers \
         nothing of this one"
    )]
    Folder,
    #[error(
        "T3 Code does not let {0} of its thread be set now. What you write waits, and this program \
         tries again and again. The usual cause is a turn or a command in the background that runs \
         there: what you write goes once that is over, or once you stop it in T3 Code. If nothing \
         runs there and this does not end, delete the thread in T3 Code: what you wrote then begins \
         another, where the bot remembers nothing of this one"
    )]
    Busy(&'static str),
    #[error(
        "its thread in T3 Code does not keep what this program sets, so nothing is sent to it. \
         What you write waits"
    )]
    NotKept,
    #[error(
        "this program cannot read all that T3 Code tells of it, so nothing is sent to it, and what \
         you write waits. If that does not end, delete its thread in T3 Code: what you wrote then \
         begins another, where the bot remembers nothing of this one"
    )]
    Unseen,
    #[error("T3 Code refused {0}. Its own log says why")]
    Refused(&'static str),
    #[error(
        "in its thread in T3 Code something runs or waits for another provider instance than its own, and \
         would go on with what you write here. What you write waits, and goes once that is over or is \
         taken back"
    )]
    Theirs,
    /// Never told: they know.
    #[error("its owner paused it")]
    Paused,
    /// Never told: what is for the bot waits until this is over.
    #[error("it is at work in another of its channels")]
    AtWork,
    #[error(
        "T3 Code holds what waits for it behind the usage limit, until you write another message. The bot then \
         answers both"
    )]
    AtTheLimit,
    /// It took the same command before, for a thread the bot was in earlier.
    #[error("T3 Code took {0} before, in another thread")]
    Elsewhere(&'static str),
    #[error("T3 Code said something this program does not read, on {0}")]
    Unreadable(&'static str),
}

impl Trouble {
    /// `what` names the call.
    pub fn of(what: &'static str, error: &T3Error) -> Self {
        match error {
            T3Error::Rejected { cause, .. } if says(cause, taken_elsewhere) => {
                Self::Elsewhere(what)
            }
            T3Error::Rejected { cause, .. } if gate::refused(cause) => Self::NotLet(what),
            T3Error::Rejected { cause, .. } if gate::no_answer(cause) => Self::NoAnswer(what),
            T3Error::Rejected { cause, .. } if says(cause, held_by_the_limit) => Self::AtTheLimit,
            T3Error::Rejected { .. } => Self::Refused(what),
            T3Error::Defect { defect, .. } if gate::no_session(defect) => Self::Session,
            T3Error::Defect { defect, .. } if gate::no_engine(defect) => {
                Self::Unreachable("no connection")
            }
            T3Error::Decode { .. } | T3Error::Defect { .. } => Self::Unreadable(what),
            T3Error::Timeout { .. } => Self::Unreachable("it does not answer"),
            _ => Self::Unreachable("no connection"),
        }
    }

    /// What is said of this one: nothing of a deleted thread, which [`Place::say_deleted`] tells, and
    /// nothing of what the owner did to the bot themselves. The node service takes the instance of a paused
    /// bot away, and needs a moment to bring it back.
    pub fn tell(&self, said: &Said, place: &Place) {
        let known = match self {
            Self::Deleted | Self::Paused | Self::AtWork => true,
            Self::NotRegistered => place.comes_back(),
            _ => false,
        };
        if !known {
            said.once(place.line(&self.to_string()));
        }
    }

    /// Whether the connection itself may be at fault, so that another should be made.
    fn is_of_the_connection(&self) -> bool {
        matches!(self, Self::Unreachable(_) | Self::NoNode)
    }
}

/// Whether the connector sees what the bot does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum View {
    /// Its thread was not read yet, or not since the connection was lost.
    NotYet,
    Clear,
    /// T3 Code tells something of it that this program cannot read.
    Blind,
}

/// One bot in one of its channels: where T3 Code runs it and where its owner reads it.
#[derive(Debug)]
pub(super) struct Place {
    pub bot: BotId,
    /// The bot's name, for the title of the next thread made for it.
    name: StdMutex<String>,
    pub channel: ChannelId,
    /// The channel's name, once it is known that others are in it too. It goes into that title.
    among: StdMutex<Option<String>>,
    /// What the bot does in all of its channels.
    pub doing: Arc<Doing>,
    pub folder: PathBuf,
    /// The bot's own instance, and the model it runs.
    pub selection: ModelSelection,
    /// The program the node service made to start this bot confined.
    pub program: PathBuf,
    /// Whether the bot asks its owner before it acts. Its confinement is the wall in both.
    pub mode: RuntimeMode,
    /// In which of its folders the bot is, from 1. It has threads of its own in each.
    pub generation: u64,
    /// Whether the owner has it paused, and since when it is so.
    paused: watch::Sender<(bool, Option<Instant>)>,
    /// The bot's thread may have come to be.
    pub nudge: Notify,
    pub view: watch::Sender<View>,
    /// A turn was stopped for its mode, and what comes of its message is not settled. What the owner writes
    /// meanwhile goes after it.
    pub unsettled: watch::Sender<bool>,
    /// The bot's last turn, when that met the usage limit: T3 Code lets go on nothing that waits behind it.
    limited: StdMutex<Option<RunId>>,
    /// What the owner wrote waits for something.
    pub halted: AtomicBool,
    /// The bot goes on in another place, or was removed.
    over: AtomicBool,
    /// What stands in the way of a delivery, and of following the thread.
    pub delivering: Said,
    pub following: Said,
    /// What keeps the thread on an instance that is not the bot's.
    pub away: Said,
    /// What was told of one turn, one request or one thread, which a reconnection says again.
    told: StdMutex<HashSet<String>>,
    /// The messages this program sent it whose turn was not seen to end.
    awaited: StdMutex<HashSet<MessageId>>,
    /// Those that are being sent at this moment, each as often as it is.
    sending: StdMutex<HashMap<MessageId, usize>>,
    /// The turns the service is still to hear of.
    pub turns: StdMutex<Names>,
    /// Which of its threads the bot is in, from 1.
    nth: AtomicU32,
    /// The next attempt of a command whose ids T3 Code refused so far.
    refused: StdMutex<HashMap<CommandId, u32>>,
    /// How many times something began here that may have opened a session of the provider, and how many of
    /// those had been when it was last seen that none was left.
    stirs: AtomicU64,
    rested: AtomicU64,
    /// When its instance was last named in T3 Code.
    named: StdMutex<Option<Instant>>,
    /// Held by whoever sets something of the thread: what follows it and what sends to it both do.
    putting: Mutex<()>,
}

impl Place {
    pub fn new(
        bot: BotId,
        name: String,
        channel: ChannelId,
        folder: PathBuf,
        selection: ModelSelection,
        program: PathBuf,
        mode: RuntimeMode,
    ) -> Self {
        Self {
            bot,
            name: StdMutex::new(name),
            channel,
            among: StdMutex::default(),
            doing: Arc::default(),
            folder,
            selection,
            program,
            mode,
            generation: 1,
            paused: watch::Sender::new((false, None)),
            nudge: Notify::new(),
            view: watch::Sender::new(View::NotYet),
            unsettled: watch::Sender::new(false),
            limited: StdMutex::default(),
            halted: AtomicBool::new(false),
            over: AtomicBool::new(false),
            delivering: Said::default(),
            following: Said::default(),
            away: Said::default(),
            told: StdMutex::default(),
            awaited: StdMutex::default(),
            sending: StdMutex::default(),
            turns: StdMutex::default(),
            nth: AtomicU32::new(1),
            refused: StdMutex::default(),
            // One may be there from before this program started.
            stirs: AtomicU64::new(1),
            rested: AtomicU64::new(0),
            named: StdMutex::default(),
            putting: Mutex::default(),
        }
    }

    /// The same, of a bot that does other things elsewhere.
    pub fn of(self, doing: Arc<Doing>) -> Self {
        Self { doing, ..self }
    }

    /// The same, of a bot in this generation.
    pub fn in_generation(self, generation: u64) -> Self {
        Self { generation, ..self }
    }

    /// Others are in the channel too, which has this name.
    pub fn is_among(&self, channel: &str) {
        let mut among = self.among.lock().unwrap_or_else(PoisonError::into_inner);
        *among = Some(clean(channel));
    }

    /// The title of its next thread. A bot has one in each of its channels.
    fn title(&self) -> String {
        let among = self.among.lock().unwrap_or_else(PoisonError::into_inner);
        match &*among {
            Some(channel) => format!("{} · {channel}", self.name()),
            None => self.name(),
        }
    }

    /// This turn, its last, met the usage limit, or its last did not.
    pub fn is_limited(&self, by: Option<RunId>) {
        *self.limited.lock().unwrap_or_else(PoisonError::into_inner) = by;
    }

    fn limited(&self) -> Option<RunId> {
        let limited = self.limited.lock();
        limited.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Something works here, so the provider has a session open.
    pub fn is_stirred(&self) {
        if self.stirs.load(Ordering::SeqCst) == self.rested.load(Ordering::SeqCst) {
            self.stir();
        }
    }

    /// Something is about to begin here.
    pub fn stir(&self) {
        self.stirs.fetch_add(1, Ordering::SeqCst);
    }

    /// Whether its instance may be named now.
    fn may_name(&self) -> bool {
        let mut named = self.named.lock().unwrap_or_else(PoisonError::into_inner);
        let may = named.is_none_or(|last| last.elapsed() >= NAMES_EVERY);
        if may {
            *named = Some(Instant::now());
        }
        may
    }

    pub fn name(&self) -> String {
        let name = self.name.lock().unwrap_or_else(PoisonError::into_inner);
        name.clone()
    }

    pub fn rename(&self, name: String) {
        *self.name.lock().unwrap_or_else(PoisonError::into_inner) = name;
    }

    /// From the moment this returns, nothing is sent to a bot that is paused.
    pub fn pause(&self, paused: bool) {
        self.paused.send_if_modified(|now| {
            let changes = now.0 != paused;
            if changes {
                *now = (paused, Some(Instant::now()));
            }
            changes
        });
    }

    /// Nothing more goes on here. That it is paused from here on keeps back what is on its way, and is no pause
    /// of the owner's: who follows the thread can still be in the middle of a look, and may not stop it.
    pub fn ends(&self) {
        self.over.store(true, Ordering::SeqCst);
    }

    /// Whether the thread is to stand still since the owner paused the bot, and since when.
    pub fn stands_still(&self) -> (bool, Option<Instant>) {
        let (paused, since) = *self.paused.borrow();
        (paused && !self.over.load(Ordering::SeqCst), since)
    }

    pub fn is_paused(&self) -> bool {
        self.paused.borrow().0
    }

    /// Tells of each time the owner pauses the bot or resumes it.
    pub fn pauses(&self) -> watch::Receiver<(bool, Option<Instant>)> {
        self.paused.subscribe()
    }

    /// Whether the owner has it paused, or resumed it a moment ago.
    fn comes_back(&self) -> bool {
        let (paused, since) = *self.paused.borrow();
        paused || since.is_some_and(|since| since.elapsed() < COMES_BACK)
    }

    pub fn thread(&self) -> ThreadId {
        self.nth_thread(self.nth())
    }

    fn nth(&self) -> u32 {
        self.nth.load(Ordering::SeqCst)
    }

    fn nth_thread(&self, n: u32) -> ThreadId {
        ids::thread(&self.channel, &self.bot, self.generation, n)
    }

    /// Whether this is the bot's own instance, and no other.
    pub fn owns(&self, instance: Option<&ProviderInstanceId>) -> bool {
        instance == Some(&self.selection.instance_id)
    }

    /// Whether the next turn of the thread asks the owner first, or not, as their file says.
    pub fn in_its_mode(&self, thread: &ThreadSummary) -> bool {
        thread.runtime_mode == self.mode.as_str()
    }

    /// Whether the owner has the bot ask before it acts.
    pub fn asks_first(&self) -> bool {
        matches!(self.mode, RuntimeMode::ApprovalRequired)
    }

    pub fn say(&self, line: &str) {
        say(&self.line(line));
    }

    /// Says a line about this one thing, once for as long as the program runs.
    pub fn tell_once(&self, about: String, line: &str) {
        if self.told().insert(about) {
            self.say(line);
        }
    }

    /// Counts it as told, since it was before this program started.
    pub fn count_as_told(&self, about: String) {
        self.told().insert(about);
    }

    pub fn was_told(&self, about: &str) -> bool {
        self.told().contains(about)
    }

    fn told(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.told.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The messages this program sent whose turn it did not see end.
    pub fn awaited(&self) -> std::sync::MutexGuard<'_, HashSet<MessageId>> {
        self.awaited.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// For as long as this is held, the message may get to T3 Code at any moment.
    pub fn sends(&self, message: MessageId) -> Sending<'_> {
        *self.sending_now().entry(message.clone()).or_default() += 1;
        Sending {
            place: self,
            message,
        }
    }

    fn sending_now(&self) -> std::sync::MutexGuard<'_, HashMap<MessageId, usize>> {
        self.sending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a message that begins this turn is being sent.
    pub fn is_sending(&self, turn: &Turn) -> bool {
        let sending = self.sending_now();
        let mut ids = ids::of_turn(turn, &self.bot, self.generation).into_iter();
        ids.any(|id| sending.contains_key(&id))
    }

    pub fn turns(&self) -> std::sync::MutexGuard<'_, Names> {
        self.turns.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn say_deleted(&self, thread: &ThreadId) {
        let about = format!("deleted {}", thread.as_str());
        self.tell_once(about, &Trouble::Deleted.to_string());
    }

    pub fn line(&self, line: &str) -> String {
        format!("bot {}: {line}", self.bot.0)
    }

    fn attempts(&self) -> std::sync::MutexGuard<'_, HashMap<CommandId, u32>> {
        self.refused.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The thread of an id, as T3 Code has it.
#[derive(Debug)]
pub(super) enum Held {
    Here(Box<ThreadSummary>),
    /// It was there, and is gone for ever.
    Deleted,
    Never,
}

/// See [`Place::sends`].
pub(super) struct Sending<'a> {
    place: &'a Place,
    message: MessageId,
}

impl Drop for Sending<'_> {
    fn drop(&mut self) {
        let mut sending = self.place.sending_now();
        if let Some(left) = sending.get_mut(&self.message) {
            *left -= 1;
            if *left == 0 {
                sending.remove(&self.message);
            }
        }
    }
}

/// The connection to T3 Code by the node service's gate, made when it is first needed and again after it closed.
#[derive(Debug)]
pub(super) struct Link {
    gate: PathBuf,
    client: Mutex<Option<Connection>>,
    /// Who is told of the bots' turns.
    pub hears: Arc<dyn Hears>,
    /// An untested version was said once.
    untested: Said,
}

impl Link {
    /// By the gate at this socket.
    pub fn new(gate: PathBuf, hears: Arc<dyn Hears>) -> Self {
        Self {
            gate,
            client: Mutex::default(),
            hears,
            untested: Said::default(),
        }
    }

    pub async fn client(&self) -> Result<Connection, Trouble> {
        let mut held = self.client.lock().await;
        if let Some(client) = held.as_ref().filter(|client| client.is_open()) {
            return Ok(client.clone());
        }
        *held = None;
        let connected = tokio::time::timeout(2 * CALL, self.connect()).await;
        let client = connected.unwrap_or(Err(Trouble::Unreachable("it does not answer")))?;
        Ok(held.insert(client).clone())
    }

    async fn connect(&self) -> Result<Connection, Trouble> {
        let trouble = |error| Trouble::of("the connection", &error);
        let client = gate::connect(&self.gate, CALL).await;
        let client = client.map_err(|_| Trouble::NoNode)?;
        let environment = client.call(AskEnvironment {}).await.map_err(trouble)?;
        match known(&environment) {
            EngineVersion::Tested(_) => {}
            EngineVersion::Untested(version) => self.untested.once(format!(
                "T3 Code {} was not tested with this program",
                clean(&version)
            )),
            EngineVersion::Incompatible { version, .. } => {
                return Err(Trouble::Incompatible(clean(&version)));
            }
        }
        Ok(client)
    }

    /// Lets the connection go after a trouble that may be its own.
    pub async fn after(&self, trouble: &Trouble) {
        if trouble.is_of_the_connection() {
            *self.client.lock().await = None;
        }
    }

    /// Whether the bot's own instance is there, on, and starts the bot confined.
    pub async fn is_registered(&self, client: &Connection, place: &Place) -> Result<bool, Trouble> {
        let settings = client.call(GetSettings {}).await;
        let settings = settings.map_err(|error| Trouble::of("its settings", &error))?;
        let instance = settings
            .provider_instances
            .get(&place.selection.instance_id);
        let ours = |instance: &&Value| {
            instance["enabled"] == true
                && instance["driver"] == BOT_DRIVER
                && program_of(instance).as_ref() == Some(&place.program)
        };
        let Some(instance) = instance.filter(ours) else {
            return Ok(false);
        };
        if instance["displayName"] != shown_as(&place.name()) && place.may_name() {
            let name = NameInstance {
                instance_id: place.selection.instance_id.clone(),
                name: place.name(),
            };
            // How it is called stands in nobody's way.
            client.call(name).await.ok();
        }
        Ok(true)
    }

    /// Whether what T3 Code begins by itself in the thread now runs as the bot, confined, and in the
    /// bot's own mode.
    pub async fn runs_here(
        &self,
        client: &Connection,
        place: &Place,
        id: &ThreadId,
    ) -> Result<bool, Trouble> {
        if !self.is_registered(client, place).await? {
            return Ok(false);
        }
        let own = |thread: &ThreadSummary| {
            place.owns(Some(&thread.model_selection.instance_id)) && place.in_its_mode(thread)
        };
        let held = self.thread(client, id).await?;
        Ok(matches!(held, Held::Here(thread) if own(&thread)))
    }

    /// The picture that a bot shows in this message of the thread, as the node service reads it.
    pub async fn file(
        &self,
        thread_id: ThreadId,
        message_id: MessageId,
        path: String,
    ) -> Result<Result<Vec<u8>, FileMissing>, Trouble> {
        let what = "a picture of the bot's";
        let asked = AskFile {
            thread_id,
            message_id,
            path,
        };
        let answer = self.client().await?.call(asked).await;
        let answer = answer.map_err(|error| Trouble::of(what, &error))?;
        answer.into_bytes().ok_or(Trouble::NoAnswer(what))
    }

    /// Whether nothing runs or waits in the thread.
    pub async fn is_idle(&self, client: &Connection, id: &ThreadId) -> Result<bool, Trouble> {
        let now = self.work(client, id).await?;
        let mut runs = now.iter().flat_map(|now| &now.runs);
        Ok(runs.all(|run| run.status.ended()))
    }

    pub async fn thread(&self, client: &Connection, id: &ThreadId) -> Result<Held, Trouble> {
        match client.call(GetThreadSummary::new(id.clone())).await {
            Ok(answer) if answer.thread.deleted_at.is_some() => Ok(Held::Deleted),
            Ok(answer) => Ok(Held::Here(Box::new(answer.thread))),
            Err(T3Error::Rejected { cause, .. }) if thread_deleted(&cause) => Ok(Held::Deleted),
            Err(T3Error::Rejected { cause, .. }) if thread_not_found(&cause) => Ok(Held::Never),
            Err(error) => Err(Trouble::of("to read the thread", &error)),
        }
    }

    /// Looks for the thread the bot goes on in, among those after the one it was in last. Without
    /// one the bot stays at the last that was deleted, and the next message makes another.
    pub async fn find(&self, client: &Connection, place: &Place) -> Result<(), Trouble> {
        let from = place.nth();
        for n in from..from + AHEAD {
            match self.thread(client, &place.nth_thread(n)).await? {
                Held::Here(_) => {
                    place.nth.fetch_max(n, Ordering::SeqCst);
                    break;
                }
                Held::Deleted => {
                    place.nth.fetch_max(n, Ordering::SeqCst);
                }
                Held::Never => {}
            }
        }
        Ok(())
    }

    /// Has T3 Code take what the owner wrote. It returns once T3 Code has it for good, and not when
    /// the bot answered. Again for the same message, it changes nothing.
    ///
    /// The order matters. The thread is on the bot's own instance before this program puts it in
    /// the bot's mode, so that it opens `full-access` for no other. All that T3 Code begins there on
    /// its own then runs where this message does. A thread can still be in that mode on another
    /// instance: a message of any other client moves it there, in the mode it has, and it stays
    /// until this program sees that and puts it back. See `follow.rs`.
    pub async fn send(
        &self,
        place: &Place,
        message: &OwnerMessage,
        text: &str,
        images: &[Vec<u8>],
    ) -> Result<bool, Trouble> {
        let id = ids::send(message, place.generation);
        let message = ids::message(message, place.generation);
        self.send_as(place, id, message, text, images).await
    }

    /// Sends a message of the owner's that the bot had in a folder before this one, under the id it has here.
    pub async fn send_moved(
        &self,
        place: &Place,
        message: MessageId,
        text: &str,
        images: &[Vec<u8>],
    ) -> Result<bool, Trouble> {
        let id = ids::command(Does::Send, message.as_str());
        self.send_as(place, id, message, text, images).await
    }

    /// `false` when T3 Code had it already in a thread that was deleted.
    async fn send_as(
        &self,
        place: &Place,
        id: CommandId,
        message: MessageId,
        text: &str,
        images: &[Vec<u8>],
    ) -> Result<bool, Trouble> {
        let client = self.ready(place).await?;
        let thread = self.current(&client, place).await?;
        self.make_fit(&client, place, thread).await?;
        // Before it goes: its turn may end before the thread is followed, and is news all the same.
        place.awaited().insert(message.clone());
        let command = message_of(place, &place.thread(), message.clone(), words(text));
        place.stir();
        let sent = if images.is_empty() {
            self.dispatch(&client, place, id, command, "the message")
                .await
        } else {
            use base64::Engine;
            let pictures: Vec<_> = images
                .iter()
                .map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes))
                .collect();
            let make = |command_id, _| {
                let mut value = serde_json::json!(DispatchCommand {
                    command_id,
                    command: command.clone()
                });
                value["attachments"] = serde_json::json!(pictures);
                WithPictures(value)
            };
            self.chain(&client, place, &id, "the message", make)
                .await
                .map(|_| {
                    place.attempts().remove(&id);
                })
        };
        match sent {
            // The gate refuses for other reasons too. Where nothing runs or waits, it was one of those.
            Err(Trouble::NotLet(_)) if !self.is_idle(&client, &place.thread()).await? => {
                Err(Trouble::Theirs)
            }
            // T3 Code took it there, and must not get it again. The bot may have had no turn for it.
            Err(Trouble::Elsewhere(_)) => {
                let line = "T3 Code took a message you wrote in the thread that was then deleted, \
                            and does not take it again. If the app shows no answer to it, the answer \
                            is lost with that thread: write it again";
                place.tell_once(format!("elsewhere {}", message.as_str()), line);
                place.awaited().remove(&message);
                Ok(false)
            }
            sent => sent.map(|()| true),
        }
    }

    /// Lets go on what T3 Code holds of the bot's messages since it was paused, in the order they were
    /// written. A message that goes there first would be answered before them. `of` is the delivery that
    /// says so.
    ///
    /// Behind a turn that met the usage limit T3 Code lets nothing go on, however often it is asked. The next message
    /// or new try does it, so this must not stand in the way of that, and it is done. So it is by the words of the
    /// refusal, and by the bot's last turn if T3 Code says it in others. When T3 Code goes on by itself
    /// instead, what is still held is told once more: see [`Turns::end`](super::turns::Turns::end).
    pub async fn go_on(&self, place: &Place, of: u64) -> Result<(), Trouble> {
        let client = self.ready(place).await?;
        self.find(&client, place).await?;
        let Held::Here(thread) = self.thread(&client, &place.thread()).await? else {
            // Nothing waits in a thread that is not there.
            return Ok(());
        };
        let thread_id = thread.id.clone();
        self.make_fit(&client, place, *thread).await?;
        let of = format!("{} {of}", thread_id.as_str());
        let id = ids::command(Does::GoOn, &of);
        place.stir();
        let command = Command::QueueResume { thread_id };
        let what = "to let its thread go on";
        match self.dispatch(&client, place, id, command, what).await {
            Err(Trouble::AtTheLimit) => Ok(()),
            Err(Trouble::Refused(_)) if place.limited().is_some() => Ok(()),
            asked => asked,
        }
    }

    /// Waits until this program may send something to the bot: its own instance is there, and this program
    /// sees what it does.
    async fn ready(&self, place: &Place) -> Result<Connection, Trouble> {
        let client = self.client().await?;
        if !self.is_registered(&client, place).await? {
            return Err(Trouble::NotRegistered);
        }
        if seen(place).await? == View::Blind {
            return Err(Trouble::Unseen);
        }
        // For the order alone, so not for ever.
        let mut unsettled = place.unsettled.subscribe();
        let settled = unsettled.wait_for(|unsettled| !unsettled);
        tokio::time::timeout(CALL, settled).await.ok();
        Ok(client)
    }

    /// Sees that what begins in the thread runs as the owner has the bot run. It is the last look before
    /// something goes there, so it is here that one the owner paused meanwhile gets nothing.
    async fn make_fit(
        &self,
        client: &Connection,
        place: &Place,
        thread: ThreadSummary,
    ) -> Result<(), Trouble> {
        if thread.archived_at.is_some() {
            return Err(Trouble::Archived);
        }
        self.check_folder(client, place, &thread).await?;
        self.put_right(client, place, thread).await
    }

    /// Sees that the bot is at work in this one of its channels no longer, and has T3 Code end the session
    /// that the provider keeps open for it. A bot is confined in one session at a time, so what goes to it in
    /// another channel begins only after this. The thread goes on in another session with the next message.
    ///
    /// What T3 Code holds there stays held, and is no work, and so is what waits behind the usage limit. It is while a
    /// turn that was stopped for its mode is
    /// not settled: what comes of its message begins by itself, and would cross with the other channel's.
    pub async fn let_go(&self, place: &Place) -> Result<(), Trouble> {
        if *place.unsettled.borrow() {
            return Err(Trouble::AtWork);
        }
        let stirs = place.stirs.load(Ordering::SeqCst);
        if place.rested.load(Ordering::SeqCst) == stirs {
            return Ok(());
        }
        let client = self.client().await?;
        self.find(&client, place).await?;
        if let Some(now) = self.work(&client, &place.thread()).await? {
            // After a start of this program only the thread says that a turn is not settled, or that one met the
            // usage limit. And a turn that ran above a moment ago can have been stopped since.
            seen(place).await?;
            let limited = place.limited();
            let works = |run: &RunStands| {
                let limited = limited.as_ref();
                let rests = limited.is_some_and(|by| waits_behind(run, by, &now.runs));
                !run.status.ended() && !is_held(run) && !rests
            };
            if now.runs.iter().any(works) {
                return Err(Trouble::AtWork);
            }
            if *place.unsettled.borrow() {
                return Err(Trouble::AtWork);
            }
            self.detach(&client, place, &now.provider_sessions).await?;
        }
        place.rested.store(stirs, Ordering::SeqCst);
        Ok(())
    }

    /// Whether messages of the owner wait in the thread that no turn began for.
    pub async fn waits(&self, place: &Place) -> Result<bool, Trouble> {
        let client = self.client().await?;
        self.find(&client, place).await?;
        let now = self.work(&client, &place.thread()).await?;
        let mut runs = now.iter().flat_map(|now| &now.runs);
        Ok(runs.any(|run| run.status == RunStatus::Queued))
    }

    /// Ends all that the bot does at this place, and has T3 Code hold what waits there. No session of the
    /// provider is left open for it.
    pub async fn end_all(&self, place: &Place) -> Result<(), Trouble> {
        let client = self.client().await?;
        self.find(&client, place).await?;
        let id = place.thread();
        for look in 0..STOPS {
            let Some(now) = self.work(&client, &id).await? else {
                return Ok(());
            };
            if now
                .runs
                .iter()
                .all(|run| run.status.ended() || is_held(run))
            {
                return self.detach(&client, place, &now.provider_sessions).await;
            }
            if look == 0 {
                self.hush(&client, place, &id).await?;
            }
            tokio::time::sleep(STOPPING).await;
        }
        Err(Trouble::AtWork)
    }

    /// Ends all that the bot does in a channel it left, and takes back what waits for it there: nothing of
    /// that begins when it comes again.
    pub async fn leave(&self, place: &Place) -> Result<(), Trouble> {
        let client = self.client().await?;
        self.find(&client, place).await?;
        let id = place.thread();
        for look in 0..STOPS {
            let Some(now) = self.work(&client, &id).await? else {
                return Ok(());
            };
            let mut open = now.runs;
            // T3 Code goes on by itself with one that its restart cut or that met the usage limit, unless the
            // thread was stopped since.
            let last = open.iter().rfind(|run| run.status != RunStatus::Queued);
            let may_go_on = last
                .is_some_and(|run| matches!(run.status, RunStatus::Failed | RunStatus::Cancelled));
            open.retain(|run| !run.status.ended());
            if open.is_empty() {
                if look == 0 && may_go_on {
                    self.hush(&client, place, &id).await?;
                }
                return self.detach(&client, place, &now.provider_sessions).await;
            }
            if look == 0 {
                // One that waits is held by this, so that none begins once another is taken back.
                self.hush(&client, place, &id).await?;
            } else {
                for run in open.iter().filter(|run| is_held(run)) {
                    self.take_back(&client, place, &id, &run.id).await?;
                }
            }
            tokio::time::sleep(STOPPING).await;
        }
        Err(Trouble::AtWork)
    }

    /// The thread of this place.
    pub async fn held(&self, place: &Place) -> Result<Held, Trouble> {
        let client = self.client().await?;
        self.find(&client, place).await?;
        self.thread(&client, &place.thread()).await
    }

    /// The owner's messages in a halted thread that the bot did not answer, in order: those that wait, and
    /// those whose turn was stopped or failed since then. T3 Code keeps none whose turn was taken back. One that
    /// went again has the id it had first: it is the same message of the owner's.
    pub async fn unanswered(&self, place: &Place, since: i64) -> Result<Vec<Message>, Trouble> {
        let client = self.client().await?;
        let turns = client.call(GetThreadTurns::new(place.thread())).await;
        let turns = turns.map_err(|error| Trouble::of("to read its thread", &error))?;
        Ok(unanswered(turns, since))
    }

    /// Puts a thread away where nothing goes on any more. The owner can take it out again in T3 Code.
    pub async fn archive(&self, place: &Place) -> Result<(), Trouble> {
        let client = self.client().await?;
        let thread_id = place.thread();
        let id = ids::command(Does::Archive, thread_id.as_str());
        let command = Command::ThreadArchive { thread_id };
        self.dispatch(
            &client,
            place,
            id,
            command,
            "to put its old thread in the archive",
        )
        .await
    }

    /// How the turns of the thread stand, or `None` for one that is not there.
    async fn work(
        &self,
        client: &Connection,
        id: &ThreadId,
    ) -> Result<Option<ThreadWork>, Trouble> {
        match client.call(GetThreadWork::new(id.clone())).await {
            Ok(work) => Ok(Some(work)),
            Err(T3Error::Rejected { cause, .. })
                if thread_deleted(&cause) || thread_not_found(&cause) =>
            {
                Ok(None)
            }
            Err(error) => Err(Trouble::of("to read how its thread stands", &error)),
        }
    }

    /// Whether a turn is under way in the thread, as T3 Code has it now.
    pub async fn is_at_work(&self, client: &Connection, id: &ThreadId) -> Result<bool, Trouble> {
        let now = self.work(client, id).await?;
        let mut runs = now.iter().flat_map(|now| &now.runs);
        Ok(runs.any(|run| !run.status.ended() && run.status != RunStatus::Queued))
    }

    /// Whether T3 Code has a message that begins this turn, in this thread.
    pub async fn has(
        &self,
        client: &Connection,
        place: &Place,
        thread: &ThreadId,
        turn: &Turn,
    ) -> Result<bool, Trouble> {
        let ids = ids::of_turn(turn, &place.bot, place.generation);
        let now = self.work(client, thread).await?;
        let mut runs = now.iter().flat_map(|now| &now.runs);
        Ok(runs.any(|run| run.message_id.as_ref().is_some_and(|id| ids.contains(id))))
    }

    /// Whether T3 Code took what began this turn, asked while the bot has no thread: it was then in one that was
    /// deleted, of which nothing can be read.
    ///
    /// The command that sends the message goes under its own id, as something else for a thread that never is. T3
    /// Code says of an id it took that it was for another thread. One it did not take it refuses, and the message
    /// goes under the next id when it comes.
    pub async fn had(
        &self,
        client: &Connection,
        place: &Place,
        turn: &Turn,
    ) -> Result<bool, Trouble> {
        for message in ids::sent_as(turn, &place.bot) {
            let id = ids::send(&message, place.generation);
            let nothing = Command::ThreadRename {
                thread_id: ids::no_thread(),
                title: "none".into(),
            };
            let what = "to ask whether it had a message";
            match self.dispatch(client, place, id, nothing, what).await {
                Err(Trouble::Elsewhere(_)) => return Ok(true),
                Ok(()) | Err(Trouble::Refused(_)) => {}
                Err(trouble) => return Err(trouble),
            }
        }
        Ok(false)
    }

    async fn detach(
        &self,
        client: &Connection,
        place: &Place,
        sessions: &[ProviderSession],
    ) -> Result<(), Trouble> {
        for session in sessions.iter().filter(|session| !session.stopped()) {
            let command = Command::ProviderSessionDetach {
                thread_id: place.thread(),
                provider_session_id: session.id.clone(),
            };
            let id = ids::command(Does::Detach, &once(session.id.as_str()));
            let what = "to end the session of its other channel";
            self.dispatch(client, place, id, command, what).await?;
        }
        Ok(())
    }

    /// Stops all that the bot does in its thread, and has T3 Code hold what waits there.
    pub async fn hush(
        &self,
        client: &Connection,
        place: &Place,
        id: &ThreadId,
    ) -> Result<(), Trouble> {
        self.stop_now(client, place, id, None).await
    }

    /// Keeps T3 Code from going on by itself with the last turn, which its restart cut: it looks whether the thread
    /// was stopped since. `false` when it refuses.
    pub async fn halt(
        &self,
        client: &Connection,
        place: &Place,
        id: &ThreadId,
    ) -> Result<bool, Trouble> {
        taken(self.stop_now(client, place, id, None).await)
    }

    /// Keeps T3 Code from going on by itself with this turn once the usage limit is over, also when it did not plan
    /// to yet. To stop the thread would do so too, and T3 Code would then hold what waits there for as long as this
    /// is the last turn. `false` when it refuses, as where it cannot go on with it.
    pub async fn stay_after_limit(
        &self,
        client: &Connection,
        place: &Place,
        thread: &ThreadId,
        run: &RunId,
        until: &str,
    ) -> Result<bool, Trouble> {
        let id = ids::command(Does::StayAfterLimit, run.as_str());
        let command = Command::ThreadAfterLimit {
            thread_id: thread.clone(),
            limit_recovery: AfterLimit {
                run_id: run.clone(),
                reset_at: until.to_owned(),
                auto_resume: false,
            },
        };
        let what = "to leave a turn at the usage limit";
        taken(self.dispatch(client, place, id, command, what).await)
    }

    /// Each time under an id of its own: T3 Code does nothing for one it had, and it can take a stop without
    /// ending the turn.
    async fn stop_now(
        &self,
        client: &Connection,
        place: &Place,
        id: &ThreadId,
        reason: Option<&'static str>,
    ) -> Result<(), Trouble> {
        let command = Command::ThreadStop {
            thread_id: id.clone(),
            reason,
        };
        let id = ids::command(Does::Hush, &once(id.as_str()));
        self.dispatch(client, place, id, command, "to stop its thread")
            .await
    }

    /// Ends one turn, and what it left in the background. `false` when T3 Code refuses, as for one
    /// that waits or is over.
    ///
    /// The turn alone: to stop the thread would end whatever turn began there meanwhile, and T3
    /// Code would then hold the owner's message that waits behind it until they write another.
    ///
    /// `of` names the occasion. For one it had before, T3 Code does nothing and says it is done.
    pub async fn interrupt(
        &self,
        client: &Connection,
        place: &Place,
        thread: &ThreadId,
        run: &RunId,
        of: &str,
    ) -> Result<bool, Trouble> {
        let id = ids::command(Does::Stop, of);
        let command = Command::RunInterrupt {
            thread_id: thread.clone(),
            run_id: run.clone(),
        };
        let ended = self.dispatch(client, place, id, command, "to end a turn");
        taken(ended.await)
    }

    /// Stops all of the thread, for a turn that has no id to end it by. `of` names the occasion.
    pub async fn stop(
        &self,
        client: &Connection,
        place: &Place,
        thread: &ThreadId,
        of: &str,
    ) -> Result<(), Trouble> {
        let id = ids::command(Does::Stop, of);
        let command = Command::ThreadStop {
            thread_id: thread.clone(),
            reason: None,
        };
        self.dispatch(client, place, id, command, "to stop its thread")
            .await
    }

    /// Stops the thread for a turn in a mode in which the bot does not ask, and has T3 Code hold what waits
    /// behind it: to end the turn alone would let the next begin in the same mode. `false` when T3 Code
    /// refuses. [`CUT`] is then at the turn it ended, which can be the next one.
    pub async fn cut(
        &self,
        client: &Connection,
        place: &Place,
        thread: &ThreadId,
    ) -> Result<bool, Trouble> {
        taken(self.stop_now(client, place, thread, Some(CUT)).await)
    }

    /// Sends once more a message whose turn was stopped before the provider got anything of it. T3 Code lets
    /// what it holds go on behind it.
    pub async fn send_again(
        &self,
        client: &Connection,
        place: &Place,
        thread: &ThreadId,
        message: &Message,
    ) -> Result<(), Trouble> {
        let message_id = ids::again(&message.id);
        place.awaited().insert(message_id.clone());
        let command = message_of(place, thread, message_id, message.text.clone());
        place.stir();
        let id = ids::command(Does::Again, message.id.as_str());
        let what = "a message once more";
        self.dispatch(client, place, id, command, what).await
    }

    /// Lets go on what the [`cut`](Self::cut) for this turn holds.
    pub async fn go_on_behind(
        &self,
        client: &Connection,
        place: &Place,
        thread: &ThreadId,
        run: &RunId,
    ) -> Result<(), Trouble> {
        let id = ids::command(Does::GoOn, run.as_str());
        place.stir();
        let command = Command::QueueResume {
            thread_id: thread.clone(),
        };
        let what = "to let its thread go on";
        self.dispatch(client, place, id, command, what).await
    }

    /// Takes a turn back that waits to begin. `false` when T3 Code refuses, as for one that began.
    pub async fn take_back(
        &self,
        client: &Connection,
        place: &Place,
        thread: &ThreadId,
        run: &RunId,
    ) -> Result<bool, Trouble> {
        let id = ids::command(Does::TakeBack, run.as_str());
        let command = Command::QueuedRunCancel {
            thread_id: thread.clone(),
            run_id: run.clone(),
        };
        let back = self.dispatch(client, place, id, command, "to take a turn back");
        taken(back.await)
    }

    /// The thread the bot is in, made when there is none. One that T3 Code says was made and does
    /// not have was deleted, and the bot goes on in the next.
    async fn current(&self, client: &Connection, place: &Place) -> Result<ThreadSummary, Trouble> {
        for _ in 0..ATTEMPTS {
            let nth = place.nth();
            let id = place.nth_thread(nth);
            match self.thread(client, &id).await? {
                Held::Here(thread) => return Ok(*thread),
                Held::Deleted => {}
                Held::Never => {
                    self.make_thread(client, place, &id).await?;
                    place.nudge.notify_one();
                    if let Held::Here(thread) = self.thread(client, &id).await? {
                        return Ok(*thread);
                    }
                }
            }
            place.say_deleted(&id);
            place.nth.fetch_max(nth + 1, Ordering::SeqCst);
        }
        Err(Trouble::Deleted)
    }

    async fn make_thread(
        &self,
        client: &Connection,
        place: &Place,
        thread: &ThreadId,
    ) -> Result<(), Trouble> {
        let project = self.project(client, place, thread).await?;
        let command = Command::ThreadCreate(ThreadCreate {
            thread_id: thread.clone(),
            project_id: project,
            title: place.title(),
            title_renamed: true,
            model_selection: place.selection.clone(),
            runtime_mode: place.mode,
            interaction_mode: InteractionMode::Default,
            branch: None,
            worktree_path: None,
            created_by: Actor::User,
            creation_source: CreationSource::Web,
        });
        let id = ids::command(Does::MakeThread, thread.as_str());
        self.dispatch(client, place, id, command, "to make the thread")
            .await
    }

    /// The projects of the bots' folders: the node service tells of no other.
    async fn projects(&self, client: &Connection) -> Result<Vec<ListedProject>, Trouble> {
        let listed = client.call(AskProjects {}).await;
        listed
            .map(|listed| listed.projects)
            .map_err(|error| Trouble::of("to list the projects", &error))
    }

    /// The project of the bot's folder. T3 Code has one project for a folder, and the owner may
    /// have made it.
    async fn project(
        &self,
        client: &Connection,
        place: &Place,
        thread: &ThreadId,
    ) -> Result<ProjectId, Trouble> {
        let first = ids::command(Does::MakeProject, thread.as_str());
        for _ in 0..ATTEMPTS {
            let mut listed = self.projects(client).await?.into_iter();
            let of_the_folder = listed.find(|project| {
                project.deleted_at.is_none() && project.workspace_root == place.folder
            });
            if let Some(project) = of_the_folder {
                return Ok(project.id);
            }
            let make = |command_id, n| CreateProject {
                command_id,
                project_id: ids::project(thread, n),
                title: place.name(),
                workspace_root: place.folder.clone(),
                create_workspace_root_if_missing: false,
                default_model_selection: place.selection.clone(),
            };
            let what = "to make a project for the bot's folder";
            let n = self.chain(client, place, &first, what, make).await?;
            // One that was made and is not there was deleted.
            place.attempts().insert(first.clone(), n + 1);
        }
        Err(Trouble::NotKept)
    }

    /// Sees that the thread works in the bot's folder. The launcher refuses every turn elsewhere,
    /// and the owner would never have an answer.
    async fn check_folder(
        &self,
        client: &Connection,
        place: &Place,
        thread: &ThreadSummary,
    ) -> Result<(), Trouble> {
        let mut listed = self.projects(client).await?.into_iter();
        let project = listed.find(|project| project.id == thread.project_id);
        let folder = |folder: &PathBuf| *folder == place.folder;
        let here = project.is_some_and(|project| folder(&project.workspace_root))
            && thread.worktree_path.as_ref().is_none_or(folder);
        if here { Ok(()) } else { Err(Trouble::Folder) }
    }

    /// Sees that the thread itself is on the bot's instance, since T3 Code begins turns there that
    /// no message of the connector names one for; that its next turn runs in the bot's own mode; and
    /// that T3 Code writes no title from what the owner wrote.
    ///
    /// Before each step it looks whether the bot is paused, as one is too that goes on at another place since
    /// the owner edited it: the mode it had must not go over the one it has now.
    async fn put_right(
        &self,
        client: &Connection,
        place: &Place,
        mut thread: ThreadSummary,
    ) -> Result<(), Trouble> {
        for _ in 0..ROUNDS {
            if place.is_paused() {
                return Err(Trouble::Paused);
            }
            if !place.owns(Some(&thread.model_selection.instance_id)) {
                self.put_instance(client, place, &thread).await?;
            } else if !place.in_its_mode(&thread) {
                self.put_mode(client, place, &thread).await?;
            } else if !thread.title_renamed {
                let command = Command::ThreadRename {
                    thread_id: thread.id.clone(),
                    title: thread.title.clone(),
                };
                self.put(
                    client,
                    place,
                    &thread,
                    Does::KeepTitle,
                    command,
                    "the title",
                )
                .await?;
            } else {
                return Ok(());
            }
            let Held::Here(now) = self.thread(client, &thread.id).await? else {
                place.say_deleted(&thread.id);
                return Err(Trouble::Deleted);
            };
            thread = *now;
        }
        Err(Trouble::NotKept)
    }

    /// Puts the thread back on the bot's own instance.
    pub async fn put_instance(
        &self,
        client: &Connection,
        place: &Place,
        thread: &ThreadSummary,
    ) -> Result<(), Trouble> {
        let command = Command::ThreadModelSelectionSet {
            thread_id: thread.id.clone(),
            model_selection: place.selection.clone(),
        };
        let does = Does::SetSelection;
        self.put(client, place, thread, does, command, "the provider")
            .await
    }

    /// Puts the thread in the mode the owner gave the bot.
    pub async fn put_mode(
        &self,
        client: &Connection,
        place: &Place,
        thread: &ThreadSummary,
    ) -> Result<(), Trouble> {
        let command = Command::ThreadRuntimeModeSet {
            thread_id: thread.id.clone(),
            runtime_mode: place.mode,
        };
        self.put(client, place, thread, Does::SetMode, command, "the mode")
            .await
    }

    /// Sets something of the thread as it is since it last changed, unless it was set since the caller
    /// looked. An id T3 Code took once does nothing again, so the next try goes under another.
    async fn put(
        &self,
        client: &Connection,
        place: &Place,
        thread: &ThreadSummary,
        does: Does,
        command: Command,
        what: &'static str,
    ) -> Result<(), Trouble> {
        let _turn = place.putting.lock().await;
        let now = match self.thread(client, &thread.id).await? {
            Held::Here(now) => now,
            // The caller finds that out by itself.
            _ => Box::new(thread.clone()),
        };
        let is_so = match does {
            Does::SetSelection => place.owns(Some(&now.model_selection.instance_id)),
            Does::SetMode => place.in_its_mode(&now),
            Does::KeepTitle => now.title_renamed,
            _ => false,
        };
        if is_so {
            return Ok(());
        }
        let since = format!("{} {}", now.id.as_str(), now.updated_at);
        let first = ids::command(does, &since);
        let make = |command_id, _| DispatchCommand {
            command_id,
            command: command.clone(),
        };
        match self.chain(client, place, &first, what, make).await {
            Ok(n) => {
                place.attempts().insert(first, n + 1);
                Ok(())
            }
            // The gate lets no mode be set while what waits there is for another instance.
            Err(Trouble::Refused(what) | Trouble::NotLet(what)) => Err(Trouble::Busy(what)),
            Err(trouble) => Err(trouble),
        }
    }

    async fn dispatch(
        &self,
        client: &Connection,
        place: &Place,
        first: CommandId,
        command: Command,
        what: &'static str,
    ) -> Result<(), Trouble> {
        let make = |command_id, _| DispatchCommand {
            command_id,
            command: command.clone(),
        };
        self.chain(client, place, &first, what, make).await?;
        place.attempts().remove(&first);
        Ok(())
    }

    /// Sends one command under the id made for it, or under the next of its chain when T3 Code
    /// refused it before, and says which one T3 Code took. After any other error the same id goes
    /// again: T3 Code may have taken the command and failed only to say so.
    async fn chain<R: Rpc>(
        &self,
        client: &Connection,
        place: &Place,
        first: &CommandId,
        what: &'static str,
        make: impl Fn(CommandId, u32) -> R,
    ) -> Result<u32, Trouble> {
        for _ in 0..ATTEMPTS {
            let n = place.attempts().get(first).copied().unwrap_or(1);
            match client.call(make(ids::attempt(first, n), n)).await {
                Ok(_) => return Ok(n),
                Err(T3Error::Rejected { cause, .. }) if says(&cause, refused_before) => {
                    place.attempts().insert(first.clone(), n + 1);
                }
                Err(error) => return Err(Trouble::of(what, &error)),
            }
        }
        // The next call goes on from here.
        Err(Trouble::Refused(what))
    }
}

/// Private shape on the node socket. Only the gate constructs engine attachments.
#[derive(serde::Serialize)]
struct WithPictures(Value);
impl Rpc for WithPictures {
    const TAG: &'static str = DispatchCommand::TAG;
    type Response = <DispatchCommand as Rpc>::Response;
}

/// The owner's message to the bot, on its own instance.
fn message_of(place: &Place, thread: &ThreadId, message_id: MessageId, text: String) -> Command {
    Command::MessageDispatch(MessageDispatch {
        thread_id: thread.clone(),
        message_id,
        text,
        attachments: Vec::new(),
        created_by: Actor::User,
        creation_source: CreationSource::Web,
        dispatch_mode: DispatchMode::StartImmediately,
        fresh_context: None,
        model_selection: Some(place.selection.clone()),
    })
}

/// See [`Link::unanswered`].
fn unanswered(turns: ThreadTurns, since: i64) -> Vec<Message> {
    let mut messages: HashMap<_, _> = turns
        .messages
        .into_iter()
        .map(|m| (m.id.clone(), m))
        .collect();
    let sent = turns.runs.iter().map(|run| &run.message_id);
    let first: HashMap<_, _> = sent.map(|id| (ids::again(id), id.clone())).collect();
    let mut unanswered = Vec::new();
    for run in &turns.runs {
        // One that went again is answered there, or goes on as that one.
        let went_again = messages.contains_key(&ids::again(&run.message_id));
        if run.status == RunStatus::Completed || run.ended_before(since) || went_again {
            continue;
        }
        let message = messages.remove(&run.message_id).filter(is_the_owners);
        unanswered.extend(message.map(|mut message| {
            if let Some(id) = first.get(&message.id) {
                message.id = id.clone();
            }
            message
        }));
    }
    unanswered
}

/// Whether this program sent it for the owner, under an id of its own.
fn is_the_owners(message: &Message) -> bool {
    message.role == Role::User
        && message.created_by == Actor::User
        && message.id.as_str().starts_with(ids::OURS)
}

/// How the thread shows, once it was read.
async fn seen(place: &Place) -> Result<View, Trouble> {
    let mut view = place.view.subscribe();
    let seen = tokio::time::timeout(CALL, view.wait_for(|view| *view != View::NotYet));
    match seen.await {
        Ok(Ok(view)) => Ok(*view),
        _ => Err(Trouble::Unreachable("its thread was not read yet")),
    }
}

/// What the owner wrote, as words. T3 Code reads some messages as commands of its own, by how they
/// begin: `/compact` and `/goal` act on the thread, and `/logout` signs the provider out. The
/// provider reads others, which T3 Code then knows nothing of. A mark that nobody sees goes before
/// the slash, the one T3 Code itself puts in for this.
fn words(text: &str) -> String {
    let blank = |c: char| c.is_whitespace() || c == '\u{feff}';
    if text.trim_start_matches(blank).starts_with('/') {
        format!("\u{2060}{text}")
    } else {
        text.to_owned()
    }
}

/// The thing now, and not at any other time: for a command that does no harm once more.
pub(super) fn once(of: &str) -> String {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    format!("{of} {}", now.unwrap_or_default().as_nanos())
}

/// Whether T3 Code holds the turn, which then begins only when someone says so.
fn is_held(run: &RunStands) -> bool {
    run.held && run.status == RunStatus::Queued
}

/// Whether the turn waits behind this one, which met the usage limit. T3 Code marks it as held only after a stop or a
/// restart, and begins it only after another turn. One that was asked for since may be that other, and where T3 Code
/// does not say when, it is taken for it: a bot is confined in one session at a time.
fn waits_behind(run: &RunStands, limited: &RunId, runs: &[RunStands]) -> bool {
    let limited = runs.iter().find(|run| run.id == *limited);
    let Some(over) = limited.and_then(|run| run.completed_at.as_ref()) else {
        return false;
    };
    let went_on = |run: &RunStands| run.started_at.as_ref().is_some_and(|at| at > over);
    run.status == RunStatus::Queued
        && run.requested_at.as_ref().is_some_and(|at| at < over)
        && !runs.iter().any(went_on)
}

/// Whether T3 Code took the command, or refused it.
fn taken(sent: Result<(), Trouble>) -> Result<bool, Trouble> {
    match sent {
        Ok(()) => Ok(true),
        Err(Trouble::Refused(_)) => Ok(false),
        Err(trouble) => Err(trouble),
    }
}

/// Whether the cause of a refusal says this.
fn says(cause: &Value, this: impl Fn(&Value) -> bool) -> bool {
    let parts = cause.as_array().map(Vec::as_slice).unwrap_or_default();
    parts
        .iter()
        .any(|part| part["_tag"] == "Fail" && this(&part["error"]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// It goes to the other folder under the id the owner's message has there, by whichever way it comes.
    #[test]
    fn a_message_that_went_again_is_the_one_it_was() {
        let sent = MessageId::new(format!("{}1", ids::OURS));
        let again = ids::again(&sent);
        let run = |id: &str, message: &MessageId, status: &str| {
            json!({
                "id": id, "threadId": "t", "userMessageId": message, "status": status,
                "completedAt": "2026-12-22T05:00:00.000Z"
            })
        };
        let said = |id: &MessageId| {
            json!({
                "id": id, "threadId": "t", "role": "user", "text": "go", "createdBy": "user",
                "creationSource": "web", "attachments": [], "streaming": false
            })
        };
        let turns = json!({
            "runs": [run("1", &sent, "interrupted"), run("2", &again, "interrupted")],
            "messages": [said(&sent), said(&again)]
        });
        let turns = serde_json::from_value(turns).expect("a thread");
        let ids: Vec<_> = unanswered(turns, 0).into_iter().map(|m| m.id).collect();
        assert_eq!(ids, [sent]);
    }

    /// Its reason can quote this message or one before it, so no word of it is shown.
    #[test]
    fn nothing_t3_code_says_is_in_a_trouble() {
        let secret = "4711";
        for error in [
            T3Error::Rejected {
                tag: "orchestration.dispatchCommand",
                cause: json!([{ "_tag": "Fail", "error": { "detail": secret } }]),
            },
            T3Error::Decode {
                tag: "orchestration.getThreadProjection",
                detail: secret.into(),
            },
            T3Error::Defect {
                tag: "orchestration.getThreadProjection",
                defect: json!(secret),
            },
            T3Error::Connection {
                context: "websocket",
                detail: secret.into(),
            },
        ] {
            let trouble = Trouble::of("the message", &error);
            assert!(!trouble.to_string().contains(secret), "{trouble}");
        }
    }

    #[test]
    fn what_begins_like_a_command_goes_as_words() {
        for (text, changed) in [
            ("hello", false),
            ("and/or", false),
            ("", false),
            ("/compact", true),
            (" \n/LOGOUT ", true),
            ("\u{feff}/goal eat", true),
            ("/home/lia is full", true),
        ] {
            let sent = words(text);
            assert_eq!(sent != text, changed, "{text:?}");
            assert!(sent.ends_with(text));
            let read = sent.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
            assert!(!read.starts_with('/'), "{text:?}");
        }
    }
}
