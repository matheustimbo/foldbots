//! Tells the central service of each turn it asked for: that it began, the steps the bot gives in it, and how
//! it ended.
//!
//! T3 Code can make several runs of one turn: the one of the message, one that goes in its place, and those by
//! which it goes on by itself, after a restart, after an answer and after a usage limit. For the service all of
//! them are one turn, which ends with the last: see [`Chain`]. So nothing is said to be over while T3 Code may
//! still go on with it, or the service would send the bot a second try beside that:
//!
//! | The last run | What is told |
//! |---|---|
//! | waits, and T3 Code holds it | held |
//! | the same, behind one that met the usage limit | nothing: T3 Code lets it go on only once another turn began |
//! | completed | completed |
//! | this program stopped it, for the owner | stopped |
//! | this program stopped it for its mode | cut, unless its message goes once more |
//! | interrupted | stopped |
//! | taken back before it began | stopped |
//! | cancelled, and its question still waits | nothing: the answer goes on with it |
//! | cancelled otherwise, by a restart of T3 Code | cut, once T3 Code had [`GOES_ON`] to go on with it |
//! | failed at the usage limit, and T3 Code is to go on after it | held by the limit, and that it began once more when it goes on |
//! | failed at the usage limit otherwise | the limit, once T3 Code had [`PLANS`] to say that it goes on |
//! | failed | failed |
//! | not over, in a thread that was deleted | cut |

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use central::Reports;
use central::engine::{GivenStep, RawText, Refused, Report, Turn, TurnEnd};
use client_contract::{BotId, ChannelId};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde::Deserialize;
use tokio::time::Instant;

use super::ids;
use super::story::Story;
use crate::ids::{MessageId, RunId};
use crate::turn::{FailureClass, Run, RunStatus, Tool, ToolAction, ToolStatus};

/// How long T3 Code has to go on by itself with a turn that its restart cut.
const GOES_ON: Duration = Duration::from_secs(30);

/// How long it has to say that it goes on after a usage limit. The service waits much longer before it does.
const PLANS: Duration = Duration::from_secs(60);

/// How long the reason of a failure may come after the failure.
const REASON: Duration = Duration::from_secs(5);

/// The broker's tool, by the name the provider has for it.
const STEPS: &str = "mcp__foldbots__task_steps";

/// Who is told of the turns. In the tests, somebody else than the service.
#[doc(hidden)]
pub trait Hears: std::fmt::Debug + Send + Sync + 'static {
    fn report<'a>(&'a self, bot: &'a BotId, report: Report) -> BoxFuture<'a, Result<(), Refused>>;

    /// The turns whose end was not heard.
    fn open_turns<'a>(
        &'a self,
        bot: &'a BotId,
        channel: &'a ChannelId,
    ) -> BoxFuture<'a, Result<Vec<Turn>, Refused>>;
}

/// The central service itself.
pub(super) struct Service(pub Reports);

impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Service")
    }
}

impl Hears for Service {
    fn report<'a>(&'a self, bot: &'a BotId, report: Report) -> BoxFuture<'a, Result<(), Refused>> {
        self.0.report(bot, report).boxed()
    }

    fn open_turns<'a>(
        &'a self,
        bot: &'a BotId,
        channel: &'a ChannelId,
    ) -> BoxFuture<'a, Result<Vec<Turn>, Refused>> {
        self.0.open_turns(bot, channel).boxed()
    }
}

/// The turns of one bot in one channel that are still to be told of, by the messages that can begin them.
#[derive(Debug, Default)]
pub(super) struct Names {
    of: HashMap<MessageId, Turn>,
    /// Those that are to end.
    stopped: HashSet<Turn>,
}

impl Names {
    /// `generation` is the one the bot is in there.
    pub fn add(&mut self, turn: &Turn, bot: &BotId, generation: u64) {
        let sent = ids::of_turn(turn, bot, generation).into_iter();
        self.of.extend(sent.map(|id| (id, turn.clone())));
    }

    pub fn of(&self, message: &MessageId) -> Option<&Turn> {
        self.of.get(message)
    }

    /// Nothing goes on with this turn from here on, whoever begins it.
    pub fn stop(&mut self, turn: &Turn, bot: &BotId, generation: u64) {
        self.add(turn, bot, generation);
        self.stopped.insert(turn.clone());
    }

    pub fn is_stopped(&self, turn: &Turn) -> bool {
        self.stopped.contains(turn)
    }

    /// Whether this message begins a turn that is to end.
    pub fn is_to_end(&self, message: &MessageId) -> bool {
        self.of(message).is_some_and(|turn| self.is_stopped(turn))
    }

    pub fn has_stopped(&self) -> bool {
        !self.stopped.is_empty()
    }

    pub fn forget(&mut self, turn: &Turn) {
        self.of.retain(|_, known| known != turn);
        self.stopped.remove(turn);
    }
}

/// A turn, and the runs T3 Code made of it, in their order. There is at least one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Chain {
    pub turn: Turn,
    pub runs: Vec<RunId>,
}

/// The steps as the bot gave them.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Given {
    title: String,
    steps: Vec<GivenOne>,
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
struct GivenOne {
    text: String,
    done: bool,
}

/// What a bot writes stays out of logs.
impl std::fmt::Debug for Given {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Given({} steps)", self.steps.len())
    }
}

impl Given {
    /// What this use of a tool says of the steps. Nothing before the broker took it, which checks it, and
    /// nothing when T3 Code cut the input short.
    pub fn by(tool: &Tool) -> Option<Self> {
        let ToolAction::Other { name, input } = tool.action() else {
            return None;
        };
        let ours = name.as_ref().is_some_and(|name| name.as_str() == STEPS);
        if !ours || *tool.status() != ToolStatus::Completed {
            return None;
        }
        Self::deserialize(input.as_json()).ok()
    }

    fn report(&self, turn: Turn) -> Report {
        let step = |step: &GivenOne| GivenStep {
            text: RawText::from(step.text.as_str()),
            done: step.done,
        };
        Report::Steps {
            turn,
            title: RawText::from(self.title.as_str()),
            steps: self.steps.iter().map(step).collect(),
        }
    }
}

/// How the thread stands, for what is told of its turns.
pub(super) struct Stands<'a> {
    pub story: &'a Story,
    /// The owner has the bot paused.
    pub paused: bool,
    /// The turns that asked the owner something that their answer goes on with.
    pub asking: HashSet<RunId>,
    /// The turn that T3 Code is to go on with after the usage limit.
    pub goes_on_after_limit: Option<&'a RunId>,
    /// What this program ended.
    pub ended: HashSet<RunId>,
    /// This program had T3 Code hold what waits, and lets it go on in a moment.
    pub unsettled: bool,
    /// The turns that are to end and are over, while T3 Code may still go on with them by itself.
    pub loose: HashSet<RunId>,
    /// The bot went to another folder, and nothing goes on in this thread any more.
    pub closed: Option<Closed>,
}

impl<'a> Stands<'a> {
    /// Of a thread that the bot left with its folder.
    pub fn closed(story: &'a Story, closed: Closed) -> Self {
        Self {
            story,
            paused: false,
            asking: HashSet::new(),
            goes_on_after_limit: None,
            ended: HashSet::new(),
            unsettled: false,
            loose: HashSet::new(),
            closed: Some(closed),
        }
    }
}

/// When the bot left a thread with its folder, or that it left the channel too.
#[derive(Clone, Copy, Debug)]
pub(super) enum Closed {
    /// In milliseconds since 1970. What was stopped from then on was cut by the move.
    Since(i64),
    /// There is nothing to go on with where it is.
    Left,
}

impl Closed {
    /// How a turn is over that does not go along.
    fn end(self, now: Now, run: &Run, stopped: bool) -> TurnEnd {
        let how = match now {
            Now::Over(how) | Now::Unless(how, _) => how,
            Now::LimitHeld => TurnEnd::Limit,
            Now::Open | Now::Held => TurnEnd::Cut,
        };
        match (self, how) {
            (Self::Left, TurnEnd::Cut) => TurnEnd::Stopped,
            (Self::Since(_), TurnEnd::Cut) if stopped => TurnEnd::Stopped,
            (Self::Since(since), TurnEnd::Stopped) if !stopped && !run.ended_before(since) => {
                TurnEnd::Cut
            }
            _ => how,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Now {
    Open,
    Held,
    LimitHeld,
    Over(TurnEnd),
    /// So it ended, unless T3 Code says something else before this is over.
    Unless(TurnEnd, Duration),
}

impl Stands<'_> {
    /// Whether what T3 Code holds goes on when the service asks for that. This program lets it go on by itself when it
    /// is not settled, and behind the usage limit T3 Code refuses it.
    fn can_go_on(&self) -> bool {
        !self.unsettled && self.story.at_the_limit().is_none()
    }

    fn judge(&self, run: &Run, stopped: bool, prepared: bool) -> Now {
        let id = &run.id;
        if !run.status.ended() {
            return match run.status {
                _ if self.story.is_gone() => Now::Over(TurnEnd::Cut),
                RunStatus::Queued if run.held && self.can_go_on() => Now::Held,
                _ => Now::Open,
            };
        }
        if run.status == RunStatus::Completed {
            return Now::Over(TurnEnd::Completed);
        }
        if stopped {
            return match run.status {
                _ if self.loose.contains(id) => Now::Open,
                // It may have met the usage limit.
                RunStatus::Failed if self.story.failure(id).is_none() => {
                    Now::Unless(TurnEnd::Stopped, REASON)
                }
                _ => Now::Over(TurnEnd::Stopped),
            };
        }
        if self.story.was_stopped(id) {
            let goes_again = self.story.asked(id).is_some() && self.story.unbegun().contains(id);
            return if goes_again && !self.story.is_gone() {
                Now::Open
            } else {
                Now::Over(TurnEnd::Cut)
            };
        }
        if self.paused || self.ended.contains(id) {
            return Now::Over(TurnEnd::Stopped);
        }
        match run.status {
            RunStatus::Failed => match self.story.failure(id) {
                None => Now::Unless(TurnEnd::Failed, REASON),
                Some(FailureClass::UsageLimit) => {
                    // T3 Code goes on with the last turn of a thread alone.
                    let last = self.story.latest().is_some_and(|last| last.id == *id);
                    match self.goes_on_after_limit {
                        Some(run) if run == id && last => Now::LimitHeld,
                        _ if last => Now::Unless(TurnEnd::Limit, PLANS),
                        _ => Now::Over(TurnEnd::Limit),
                    }
                }
                Some(_) => Now::Over(TurnEnd::Failed),
            },
            RunStatus::Cancelled if self.asking.contains(id) => Now::Open,
            RunStatus::Cancelled if run.started_at.is_some() || prepared => {
                Now::Unless(TurnEnd::Cut, GOES_ON)
            }
            _ => Now::Over(TurnEnd::Stopped),
        }
    }
}

/// What the service has of one turn.
#[derive(Debug, Default)]
struct Told {
    began: bool,
    steps: Option<Given>,
    held: bool,
    /// The run that met the usage limit, while T3 Code is to go on after it.
    limited: Option<RunId>,
    /// The run it ended with.
    over: Option<RunId>,
    /// The provider was being started, so a run that ended without having begun was not taken back.
    prepared: bool,
}

#[derive(Debug, Default)]
pub(super) struct Turns {
    told: HashMap<Turn, Told>,
    /// Since when a run stands as one that T3 Code may still go on with.
    since: HashMap<RunId, Instant>,
    /// Those that T3 Code did not have when it was asked, while the bot has no thread.
    unsent: HashSet<Turn>,
}

/// What became of a report.
enum Went {
    Taken,
    /// The service takes nothing now.
    Later,
    /// It wants to hear nothing more of the turn.
    Over,
}

async fn say(hears: &dyn Hears, bot: &BotId, report: Report) -> Went {
    match hears.report(bot, report).await {
        Ok(()) => Went::Taken,
        Err(Refused::Unavailable | Refused::TooMany) => Went::Later,
        Err(_) => Went::Over,
    }
}

impl Turns {
    /// T3 Code is there again. While it was not, it could go on with nothing.
    pub fn connected(&mut self) {
        self.since.clear();
    }

    /// The bot has a thread, which says of each turn how it stands.
    pub fn has_thread(&mut self) {
        self.unsent.clear();
    }

    /// Whether it is known what became of this turn, while the bot has no thread.
    pub fn is_settled(&self, turn: &Turn) -> bool {
        let over = self.told.get(turn).is_some_and(|told| told.over.is_some());
        over || self.unsent.contains(turn)
    }

    /// Whether the end of a turn of this thread was not taken yet.
    pub fn owes(&self, names: &std::sync::Mutex<Names>, story: &Story) -> bool {
        let mut chains = chains(story, names).into_iter();
        chains.any(|chain| {
            let told = self.told.get(&chain.turn);
            told.is_none_or(|told| told.over.is_none())
        })
    }

    /// T3 Code never had this one. It is still to come.
    pub fn is_unsent(&mut self, turn: Turn) {
        self.unsent.insert(turn);
    }

    /// Tells of a turn that was in a thread that was deleted.
    pub async fn is_lost(
        &mut self,
        hears: &dyn Hears,
        bot: &BotId,
        names: &std::sync::Mutex<Names>,
        turn: Turn,
    ) {
        let how = TurnEnd::Cut;
        let cut = Report::Ended {
            turn: turn.clone(),
            how,
        };
        match say(hears, bot, cut).await {
            Went::Later => {}
            Went::Taken => {
                let told = self.told.entry(turn).or_default();
                // No run is left to name.
                told.over = Some(RunId::new(""));
            }
            Went::Over => self.forget(&turn, names),
        }
    }

    /// Tells of the turns that began. This comes before what the bot wrote in them.
    pub async fn begin(
        &mut self,
        hears: &dyn Hears,
        bot: &BotId,
        names: &std::sync::Mutex<Names>,
        stands: &Stands<'_>,
    ) {
        for Chain { turn, runs } in chains(stands.story, names) {
            let told = self.told.entry(turn.clone()).or_default();
            let stood = told.over.as_ref().or(told.limited.as_ref());
            if stood.is_some() && stood != runs.last() {
                // T3 Code went on with it.
                *told = Told::default();
            }
            let last = runs.last().and_then(|run| stands.story.run(run));
            told.prepared |= last.is_some_and(|run| {
                matches!(run.status, RunStatus::Preparing | RunStatus::Starting)
            });
            let began = |run: &RunId| {
                let run = stands.story.run(run);
                run.is_some_and(|run| {
                    let works = matches!(run.status, RunStatus::Running | RunStatus::Waiting);
                    works || run.status == RunStatus::Completed || run.started_at.is_some()
                })
            };
            // Of one that stands at the usage limit, or that a restart cut, that is told alone: that it began would say
            // that T3 Code went on with it, at each start of this program.
            let stands_still = last.is_some_and(|run| match run.status {
                RunStatus::Failed => {
                    stands.story.failure(&run.id) == Some(&FailureClass::UsageLimit)
                }
                RunStatus::Cancelled => !stands.asking.contains(&run.id),
                _ => false,
            });
            if told.began || told.over.is_some() || stands_still || !runs.iter().any(began) {
                continue;
            }
            match say(hears, bot, Report::Began { turn: turn.clone() }).await {
                Went::Taken => told.began = true,
                Went::Later => return,
                Went::Over => self.forget(&turn, names),
            }
        }
    }

    /// Tells of the steps, and of the turns that are over once all is told that the bot wrote in them: `owes`
    /// says of a run whether something is left.
    pub async fn end(
        &mut self,
        hears: &dyn Hears,
        bot: &BotId,
        names: &std::sync::Mutex<Names>,
        stands: &Stands<'_>,
        owes: impl Fn(&RunId) -> bool,
    ) {
        for Chain { turn, runs } in chains(stands.story, names) {
            let Some(run) = runs.last().and_then(|run| stands.story.run(run)) else {
                continue;
            };
            let told = self.told.entry(turn.clone()).or_default();
            if told.over.is_some() {
                continue;
            }
            let given = runs.iter().rev().find_map(|run| stands.story.given(run));
            if let Some(given) = given.filter(|given| told.steps.as_ref() != Some(given)) {
                match hears.report(bot, given.report(turn.clone())).await {
                    Err(Refused::Unavailable | Refused::TooMany) => return,
                    Err(Refused::Unknown) => {
                        self.forget(&turn, names);
                        continue;
                    }
                    // Whatever else it has against them, it is about them alone.
                    Ok(()) | Err(_) => told.steps = Some(given.clone()),
                }
            }
            let stopped = lock(names).is_stopped(&turn);
            let mut now = stands.judge(run, stopped, told.prepared);
            if let Some(closed) = stands.closed {
                now = Now::Over(closed.end(now, run, stopped));
            }
            let how = match now {
                Now::Open => {
                    told.held = false;
                    continue;
                }
                Now::Held if told.held => continue,
                Now::Held => TurnEnd::Held,
                Now::LimitHeld if told.limited.is_some() => continue,
                Now::LimitHeld => TurnEnd::LimitHeld,
                Now::Over(how) => how,
                Now::Unless(how, wait) => {
                    let since = self
                        .since
                        .entry(run.id.clone())
                        .or_insert_with(Instant::now);
                    if since.elapsed() < wait {
                        continue;
                    }
                    how
                }
            };
            if how != TurnEnd::Held && runs.iter().any(&owes) {
                continue;
            }
            let ended = Report::Ended {
                turn: turn.clone(),
                how,
            };
            match (say(hears, bot, ended).await, how) {
                (Went::Later, _) => return,
                (Went::Taken, TurnEnd::Held) => told.held = true,
                (Went::Taken, TurnEnd::LimitHeld) => told.limited = Some(run.id.clone()),
                // T3 Code can still go on with these, later than it should.
                (Went::Taken, TurnEnd::Cut | TurnEnd::Limit) => {
                    told.over = Some(run.id.clone());
                }
                _ => self.forget(&turn, names),
            }
        }
    }

    fn forget(&mut self, turn: &Turn, names: &std::sync::Mutex<Names>) {
        self.told.remove(turn);
        lock(names).forget(turn);
    }
}

fn lock(names: &std::sync::Mutex<Names>) -> std::sync::MutexGuard<'_, Names> {
    names
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn chains(story: &Story, names: &std::sync::Mutex<Names>) -> Vec<Chain> {
    story.chains(&lock(names))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use client_contract::MessageId as OwnerMessage;
    use serde_json::{Value, json};

    use super::*;
    use crate::central::story::Story;
    use crate::ids::{ProviderInstanceId, ThreadId};
    use crate::turn::{TurnStreamItem, TurnWatch};

    /// Keeps what it is told, or takes nothing.
    #[derive(Debug, Default)]
    struct Ear {
        heard: Mutex<Vec<Report>>,
        deaf: Mutex<Option<Refused>>,
    }

    impl Hears for Ear {
        fn report<'a>(
            &'a self,
            _: &'a BotId,
            report: Report,
        ) -> BoxFuture<'a, Result<(), Refused>> {
            let deaf = *self.deaf.lock().expect("a lock");
            if deaf.is_none() {
                self.heard.lock().expect("a lock").push(report);
            }
            std::future::ready(deaf.map_or(Ok(()), Err)).boxed()
        }

        fn open_turns<'a>(
            &'a self,
            _: &'a BotId,
            _: &'a ChannelId,
        ) -> BoxFuture<'a, Result<Vec<Turn>, Refused>> {
            unreachable!("nothing here asks")
        }
    }

    fn bot() -> BotId {
        BotId("lia".into())
    }

    fn turn(attempt: u32) -> Turn {
        Turn {
            message: OwnerMessage("m".into()),
            attempt,
        }
    }

    /// A thread, and what is told of it.
    struct Lab {
        story: Story,
        names: Mutex<Names>,
        turns: Turns,
        ear: Ear,
        paused: bool,
        asking: HashSet<RunId>,
        goes_on: Option<RunId>,
        owes: bool,
        loose: Option<RunId>,
    }

    impl Lab {
        fn new() -> Self {
            let lab = Self {
                story: Story::new(ProviderInstanceId::new("own")),
                names: Mutex::default(),
                turns: Turns::default(),
                ear: Ear::default(),
                paused: false,
                asking: HashSet::new(),
                goes_on: None,
                owes: false,
                loose: None,
            };
            lab.names.lock().expect("a lock").add(&turn(1), &bot(), 1);
            lab
        }

        fn tell(&mut self, kind: &str, payload: Value) {
            let item = json!({ "kind": "event", "event": {
                "threadId": "t", "type": kind, "payload": payload
            }});
            let item: TurnStreamItem = serde_json::from_value(item).expect("an item");
            let mut watch = TurnWatch::new(ThreadId::new("t"));
            for change in watch.apply(&item).expect("of this thread") {
                self.story.take(change);
            }
            self.story.read();
        }

        /// The run of the first turn, or another with these fields.
        fn run(&mut self, id: &str, status: &str, more: Value) {
            let message = ids::message(&OwnerMessage("m".into()), 1);
            let mut run = json!({
                "id": id, "threadId": "t", "userMessageId": message, "status": status,
                "providerInstanceId": "own"
            });
            for (field, value) in more.as_object().expect("fields") {
                run[field] = value.clone();
            }
            self.tell("run.updated", run);
        }

        fn fails(&mut self, run: &str, class: &str) {
            let why = json!({
                "type": "error", "id": format!("why-{run}"), "threadId": "t", "runId": run,
                "status": "failed", "failure": { "class": class, "message": "words" }
            });
            self.tell("turn-item.updated", why);
        }

        fn steps(&mut self, run: &str, id: &str, status: &str, input: Value) {
            let tool = json!({
                "type": "dynamic_tool", "id": id, "threadId": "t", "runId": run, "status": status,
                "toolName": STEPS, "input": input
            });
            self.tell("turn-item.updated", tool);
        }

        /// What is told now, and not before.
        async fn heard(&mut self) -> Vec<Report> {
            let stands = Stands {
                story: &self.story,
                paused: self.paused,
                asking: self.asking.clone(),
                goes_on_after_limit: self.goes_on.as_ref(),
                ended: HashSet::new(),
                unsettled: false,
                loose: self.loose.iter().cloned().collect(),
                closed: None,
            };
            let (turns, ear, names) = (&mut self.turns, &self.ear, &self.names);
            turns.begin(ear, &bot(), names, &stands).await;
            turns.end(ear, &bot(), names, &stands, |_| self.owes).await;
            std::mem::take(&mut *self.ear.heard.lock().expect("a lock"))
        }
    }

    fn began() -> Report {
        Report::Began { turn: turn(1) }
    }

    fn ended(how: TurnEnd) -> Report {
        Report::Ended { turn: turn(1), how }
    }

    fn started() -> Value {
        json!({ "startedAt": "1" })
    }

    #[tokio::test(start_paused = true)]
    async fn each_end_of_a_run_is_told_as_what_it_is() {
        let long = Duration::from_secs(120);
        for (status, more, class, at_once, at_last) in [
            ("completed", started(), "", Some(TurnEnd::Completed), None),
            ("interrupted", started(), "", Some(TurnEnd::Stopped), None),
            ("rolled_back", started(), "", Some(TurnEnd::Stopped), None),
            // Taken back from the queue.
            ("cancelled", json!({}), "", Some(TurnEnd::Stopped), None),
            // Cut by a restart of T3 Code, which may still go on with it.
            ("cancelled", started(), "", None, Some(TurnEnd::Cut)),
            (
                "failed",
                started(),
                "provider_error",
                Some(TurnEnd::Failed),
                None,
            ),
            ("failed", started(), "", None, Some(TurnEnd::Failed)),
            (
                "failed",
                started(),
                "usage_limit",
                None,
                Some(TurnEnd::Limit),
            ),
        ] {
            let mut lab = Lab::new();
            lab.run("r", "running", started());
            assert_eq!(lab.heard().await, [began()]);
            if !class.is_empty() {
                lab.fails("r", class);
            }
            // One that never began.
            if more == json!({}) {
                lab = Lab::new();
            }
            lab.run("r", status, more);
            let first: Vec<_> = at_once.map(ended).into_iter().collect();
            assert_eq!(lab.heard().await, first, "{status} {class}");
            tokio::time::advance(long).await;
            let last: Vec<_> = at_last.map(ended).into_iter().collect();
            assert_eq!(lab.heard().await, last, "{status} {class} later");
            assert_eq!(lab.heard().await, [], "{status} {class} once more");
        }
    }

    /// T3 Code cut a turn at its restart, before the turn's provider had begun.
    #[tokio::test(start_paused = true)]
    async fn a_run_cut_while_its_provider_started_was_not_taken_back() {
        let mut lab = Lab::new();
        lab.run("r", "starting", json!({}));
        assert_eq!(lab.heard().await, []);
        lab.run("r", "cancelled", json!({}));
        assert_eq!(lab.heard().await, []);
        tokio::time::advance(GOES_ON).await;
        assert_eq!(lab.heard().await, [ended(TurnEnd::Cut)]);
    }

    #[tokio::test(start_paused = true)]
    async fn what_t3_code_goes_on_with_by_itself_is_the_same_turn() {
        for (status, link) in [
            ("cancelled", "restartContinuationOfRunId"),
            ("failed", "usageLimitContinuationOfRunId"),
        ] {
            let mut lab = Lab::new();
            lab.run("r", "running", started());
            lab.heard().await;
            lab.fails("r", "usage_limit");
            lab.run("r", status, started());
            assert_eq!(lab.heard().await, []);
            let next = json!({ "userMessageId": "by-itself", link: "r", "startedAt": "2" });
            lab.run("r2", "running", next.clone());
            tokio::time::advance(PLANS).await;
            assert_eq!(lab.heard().await, [], "{link}");
            lab.run("r2", "completed", next);
            assert_eq!(lab.heard().await, [ended(TurnEnd::Completed)], "{link}");
        }
    }

    /// While T3 Code is to go on after the limit, however long that is, the turn is not over. It is when
    /// another turn came after it: T3 Code then never goes on with this one.
    #[tokio::test(start_paused = true)]
    async fn a_turn_that_waits_for_the_limit_in_t3_code_is_not_over() {
        let mut lab = Lab::new();
        lab.fails("r", "usage_limit");
        lab.run(
            "r",
            "failed",
            json!({ "startedAt": "1", "completedAt": "2" }),
        );
        lab.goes_on = Some(RunId::new("r"));
        assert_eq!(lab.heard().await, [ended(TurnEnd::LimitHeld)]);
        tokio::time::advance(Duration::from_secs(5 * 3600)).await;
        assert_eq!(lab.heard().await, []);
        let other = json!({ "userMessageId": "other", "startedAt": "3", "completedAt": "4" });
        lab.run("r2", "completed", other);
        assert_eq!(lab.heard().await, [ended(TurnEnd::Limit)]);
    }

    /// This program did not see it begin. That it began is told only once T3 Code goes on with it, and not when T3
    /// Code is to do so no longer.
    #[tokio::test(start_paused = true)]
    async fn a_wait_for_the_limit_ends_with_the_turn_that_goes_on_or_with_the_limit() {
        for goes_on in [true, false] {
            let mut lab = Lab::new();
            lab.fails("r", "usage_limit");
            lab.run("r", "failed", started());
            lab.goes_on = Some(RunId::new("r"));
            assert_eq!(lab.heard().await, [ended(TurnEnd::LimitHeld)]);
            lab.goes_on = None;
            if goes_on {
                let next = json!({
                    "userMessageId": "by-itself", "usageLimitContinuationOfRunId": "r",
                    "startedAt": "2"
                });
                lab.run("r2", "running", next.clone());
                assert_eq!(lab.heard().await, [began()]);
                lab.run("r2", "completed", next);
                assert_eq!(lab.heard().await, [ended(TurnEnd::Completed)]);
            } else {
                assert_eq!(lab.heard().await, []);
                tokio::time::advance(PLANS).await;
                assert_eq!(lab.heard().await, [ended(TurnEnd::Limit)]);
            }
        }
    }

    /// It went on later than this program waited. The service hears of the same turn once more.
    #[tokio::test(start_paused = true)]
    async fn a_turn_told_as_cut_that_goes_on_is_told_anew() {
        let mut lab = Lab::new();
        lab.run("r", "running", started());
        assert_eq!(lab.heard().await, [began()]);
        lab.run("r", "cancelled", started());
        assert_eq!(lab.heard().await, []);
        tokio::time::advance(GOES_ON).await;
        assert_eq!(lab.heard().await, [ended(TurnEnd::Cut)]);
        let next = json!({ "userMessageId": "own", "restartContinuationOfRunId": "r" });
        lab.run("r2", "running", next);
        assert_eq!(lab.heard().await, [began()]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_answer_to_a_question_of_a_cut_turn_goes_on_with_it() {
        let mut lab = Lab::new();
        lab.run("r", "cancelled", started());
        lab.asking.insert(RunId::new("r"));
        assert_eq!(lab.heard().await, [began()]);
        tokio::time::advance(PLANS).await;
        assert_eq!(lab.heard().await, []);
        lab.asking.clear();
        let words = json!({
            "id": "answers", "threadId": "t", "role": "user", "text": "Red", "createdBy": "user",
            "creationSource": "server", "attachments": [], "streaming": false
        });
        lab.tell("message.updated", words);
        lab.run("r2", "completed", json!({ "userMessageId": "answers" }));
        assert_eq!(lab.heard().await, [ended(TurnEnd::Completed)]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_held_turn_is_told_each_time_it_is_held_and_is_not_over() {
        let mut lab = Lab::new();
        for _ in 0..2 {
            lab.run("r", "queued", json!({ "queueHeld": true }));
            assert_eq!(lab.heard().await, [ended(TurnEnd::Held)]);
            assert_eq!(lab.heard().await, []);
            lab.run("r", "queued", json!({}));
            assert_eq!(lab.heard().await, []);
        }
        lab.run("r", "running", started());
        assert_eq!(lab.heard().await, [began()]);
    }

    /// T3 Code lets it go on only once another turn followed the one at the limit, so that it is held is told then.
    #[tokio::test(start_paused = true)]
    async fn a_turn_held_behind_the_usage_limit_is_told_as_held_once_it_can_go_on() {
        let mut lab = Lab::new();
        let other =
            |id: &str, at: &str| json!({ "userMessageId": id, "startedAt": at, "completedAt": at });
        lab.run("r", "queued", json!({ "queueHeld": true }));
        assert_eq!(lab.heard().await, [ended(TurnEnd::Held)]);
        lab.fails("limited", "usage_limit");
        lab.run("limited", "failed", other("before", "1"));
        assert_eq!(lab.heard().await, []);
        lab.run("next", "completed", other("after", "2"));
        assert_eq!(lab.heard().await, [ended(TurnEnd::Held)]);
    }

    /// At the limit T3 Code does not mark it. It then goes on by itself behind the next turn, so nothing is told.
    #[tokio::test(start_paused = true)]
    async fn a_turn_that_waits_behind_the_usage_limit_with_no_mark_is_open() {
        let mut lab = Lab::new();
        let other =
            |id: &str, at: &str| json!({ "userMessageId": id, "startedAt": at, "completedAt": at });
        lab.run("r", "queued", json!({}));
        lab.fails("limited", "usage_limit");
        lab.run("limited", "failed", other("before", "1"));
        assert_eq!(lab.heard().await, []);
        lab.run("next", "completed", other("after", "2"));
        assert_eq!(lab.heard().await, []);
        lab.run("r", "running", started());
        assert_eq!(lab.heard().await, [began()]);
    }

    #[tokio::test(start_paused = true)]
    async fn what_the_owner_stopped_is_stopped_however_t3_code_has_it() {
        for by_name in [true, false] {
            let mut lab = Lab::new();
            lab.fails("r", "provider_error");
            lab.run("r", "failed", started());
            if by_name {
                lab.names.lock().expect("a lock").stop(&turn(1), &bot(), 1);
            } else {
                lab.paused = true;
            }
            assert_eq!(lab.heard().await, [began(), ended(TurnEnd::Stopped)]);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_last_steps_that_the_broker_took_are_told_once() {
        let of = |done| json!({ "title": "Links", "steps": [{ "text": "Read", "done": done }] });
        let told = |done| Report::Steps {
            turn: turn(1),
            title: "Links".into(),
            steps: vec![GivenStep {
                text: "Read".into(),
                done,
            }],
        };
        let mut lab = Lab::new();
        lab.run("r", "running", started());
        lab.steps("r", "a", "running", of(false));
        assert_eq!(lab.heard().await, [began()]);
        lab.steps("r", "a", "completed", of(false));
        assert_eq!(lab.heard().await, [told(false)]);
        assert_eq!(lab.heard().await, []);
        lab.steps("r", "b", "failed", of(true));
        lab.steps(
            "r",
            "c",
            "completed",
            json!({ "title": "Links", "steps": "cut" }),
        );
        assert_eq!(lab.heard().await, []);
        lab.steps("r", "d", "completed", of(true));
        lab.run("r", "completed", started());
        let end = ended(TurnEnd::Completed);
        assert_eq!(lab.heard().await, [told(true), end]);
    }

    /// The end comes after all that the bot said, and what the service did not take goes again.
    #[tokio::test(start_paused = true)]
    async fn an_end_waits_for_the_words_and_for_the_service() {
        let mut lab = Lab::new();
        lab.run("r", "completed", started());
        *lab.ear.deaf.lock().expect("a lock") = Some(Refused::Unavailable);
        assert_eq!(lab.heard().await, []);
        *lab.ear.deaf.lock().expect("a lock") = None;
        lab.owes = true;
        assert_eq!(lab.heard().await, [began()]);
        lab.owes = false;
        assert_eq!(lab.heard().await, [ended(TurnEnd::Completed)]);
    }

    /// A new try is another turn. One the service does not know is told no more.
    #[tokio::test(start_paused = true)]
    async fn a_new_try_is_told_as_its_own_and_an_unknown_turn_not_at_all() {
        let mut lab = Lab::new();
        lab.names.lock().expect("a lock").add(&turn(2), &bot(), 1);
        let message = ids::message(&ids::new_try(&turn(2), &bot()), 1);
        let own = json!({ "userMessageId": message, "startedAt": "1" });
        lab.run("r", "completed", own);
        lab.run(
            "other",
            "completed",
            json!({ "userMessageId": "of-somebody" }),
        );
        let (turn, how) = (turn(2), TurnEnd::Completed);
        let told = [
            Report::Began { turn: turn.clone() },
            Report::Ended { turn, how },
        ];
        assert_eq!(lab.heard().await, told);

        let mut lab = Lab::new();
        *lab.ear.deaf.lock().expect("a lock") = Some(Refused::Unknown);
        lab.run("r", "running", started());
        assert_eq!(lab.heard().await, []);
        *lab.ear.deaf.lock().expect("a lock") = None;
        lab.run("r", "completed", started());
        assert_eq!(lab.heard().await, []);
    }

    #[tokio::test(start_paused = true)]
    async fn what_was_open_in_a_deleted_thread_is_cut() {
        let mut lab = Lab::new();
        lab.run("r", "running", started());
        lab.story.end();
        assert_eq!(lab.heard().await, [began(), ended(TurnEnd::Cut)]);
    }

    /// Steps that the service cannot take are lost alone. What it does not know, it hears no more of.
    #[tokio::test(start_paused = true)]
    async fn steps_the_service_refuses_leave_the_turn_its_end() {
        for (refused, end) in [
            (Refused::Invalid, vec![ended(TurnEnd::Completed)]),
            (Refused::Full, vec![ended(TurnEnd::Completed)]),
            (Refused::Unknown, vec![]),
        ] {
            let mut lab = Lab::new();
            lab.run("r", "running", started());
            assert_eq!(lab.heard().await, [began()]);
            let given = json!({ "title": "Links", "steps": [{ "text": "Read", "done": true }] });
            lab.steps("r", "a", "completed", given);
            *lab.ear.deaf.lock().expect("a lock") = Some(refused);
            assert_eq!(lab.heard().await, []);
            *lab.ear.deaf.lock().expect("a lock") = None;
            // They are not told again and again.
            assert_eq!(lab.heard().await, []);
            lab.run("r", "completed", started());
            assert_eq!(lab.heard().await, end, "{refused:?}");
        }
    }

    /// While T3 Code is away it cannot go on with anything, so that time does not count.
    #[tokio::test(start_paused = true)]
    async fn a_connection_gives_t3_code_its_time_again() {
        let mut lab = Lab::new();
        lab.run("r", "cancelled", started());
        assert_eq!(lab.heard().await, []);
        tokio::time::advance(GOES_ON * 2).await;
        lab.turns.connected();
        assert_eq!(lab.heard().await, []);
        tokio::time::advance(GOES_ON).await;
        assert_eq!(lab.heard().await, [ended(TurnEnd::Cut)]);
    }

    /// Said to be stopped, a turn goes on no more. So it is not said while T3 Code may still go on with it, nor
    /// before it is known why the turn failed.
    #[tokio::test(start_paused = true)]
    async fn a_turn_that_may_go_on_is_not_told_as_stopped() {
        for class in ["usage_limit", "provider_error"] {
            let mut lab = Lab::new();
            lab.run("r", "running", started());
            assert_eq!(lab.heard().await, [began()]);
            lab.names.lock().expect("a lock").stop(&turn(1), &bot(), 1);
            lab.run("r", "failed", started());
            assert_eq!(lab.heard().await, []);
            lab.fails("r", class);
            lab.loose = (class == "usage_limit").then(|| RunId::new("r"));
            if lab.loose.is_some() {
                assert_eq!(lab.heard().await, []);
                lab.loose = None;
            }
            assert_eq!(lab.heard().await, [ended(TurnEnd::Stopped)]);
        }
    }

    /// For the service, that a turn began after it was cut or met the limit says that T3 Code went on with it. So a
    /// start of this program does not say it of one that stands still, however often it starts.
    #[tokio::test(start_paused = true)]
    async fn a_start_does_not_say_of_a_turn_that_stands_still_that_it_began() {
        for (status, class, planned, at_once, at_last) in [
            ("cancelled", "", false, None, Some(TurnEnd::Cut)),
            ("failed", "usage_limit", false, None, Some(TurnEnd::Limit)),
            (
                "failed",
                "usage_limit",
                true,
                Some(TurnEnd::LimitHeld),
                None,
            ),
        ] {
            let mut lab = Lab::new();
            lab.run("r", status, started());
            if !class.is_empty() {
                lab.fails("r", class);
            }
            lab.goes_on = planned.then(|| RunId::new("r"));
            let told = |how: Option<TurnEnd>| how.map(ended).into_iter().collect::<Vec<_>>();
            for start in 0..2 {
                lab.turns = Turns::default();
                assert_eq!(lab.heard().await, told(at_once), "{status} {start}");
                tokio::time::advance(PLANS).await;
                assert_eq!(lab.heard().await, told(at_last), "{status} {start}");
            }
            // It goes on after all.
            let link = match status {
                "cancelled" => "restartContinuationOfRunId",
                _ => "usageLimitContinuationOfRunId",
            };
            let next = json!({ "userMessageId": "own", link: "r" });
            lab.run("r2", "running", next);
            assert_eq!(lab.heard().await, [began()], "{status}");
        }
    }
}
