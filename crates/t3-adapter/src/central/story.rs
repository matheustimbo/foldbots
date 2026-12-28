//! What T3 Code says of a bot's thread, reduced to what its owner is shown: what the bot does now,
//! and of each message whether it still grows, is whole, or was cut. It asks nothing and sends
//! nothing.
//!
//! **Only a turn that names the bot's own instance is the bot's.** What any other says is no message
//! of the bot, and no client of the central service has a place for it, so it is not shown at all:
//! [`Story::strangers`] tells of the turn.

use std::collections::{HashMap, HashSet};

use central::engine::Turn as Work;
use client_contract::BotActivity;

use super::ids;
use super::sight::{Kind, Record, Sight, Told, Unread};
use super::turns::{Chain, Given, Names};
use crate::ids::{MessageId, ProviderInstanceId, RunId, RuntimeRequestId, ThreadId};
use crate::model::{Actor, Message, Role};
use crate::turn::{FailureClass, Run, RunStatus, TurnChange, TurnStreamItem};

/// How a message of the bot stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fate {
    Growing,
    Whole,
    /// Its turn ended before it was whole.
    Cut,
}

/// Something of the thread that the app has no place for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Note {
    /// A turn failed. T3 Code's own words on it can quote the owner, so only their kind is here.
    Failed(FailureClass),
    /// T3 Code holds a message until the owner's next one, as when its thread was stopped.
    Held,
    /// Something of a turn that is over could not be read, so the app does not have it.
    Missed,
}

/// A turn on an instance that is not the bot's, or of which T3 Code does not say that it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stranger {
    pub id: Option<RunId>,
    pub stands: Stands,
    /// What it answers names no instance, and T3 Code begins it on the one the thread is on.
    pub names_none: bool,
    pub ended_at: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Stands {
    /// That instance got nothing yet.
    Waits,
    /// It waits no longer, and that instance still got nothing of the conversation: T3 Code writes
    /// when a turn started just before it gives the turn to its provider.
    Begins,
    Runs,
    Over,
    /// It ended before that instance got anything of the conversation.
    Never,
}

/// What a record that cannot be read does to the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Weight {
    /// It may be of what the bot does now, or will do.
    Blinds,
    /// It is of something that is over.
    Lost,
    /// It is not of the bot.
    Nothing,
}

#[derive(Debug)]
struct Turn {
    run: Run,
    /// The bot's messages in it, in order.
    said: Vec<MessageId>,
    /// Whether the text of the last one still comes.
    streaming: bool,
}

impl Turn {
    fn works(&self) -> bool {
        !self.run.status.ended() && !self.run.held
    }

    fn under_way(&self) -> bool {
        self.works() && self.run.status != RunStatus::Queued
    }
}

#[derive(Debug)]
pub(super) struct Story {
    /// The bot's own instance.
    own: ProviderInstanceId,
    /// In the order T3 Code told them, which is that of the thread.
    turns: Vec<Turn>,
    at: HashMap<RunId, usize>,
    /// What the bot does while no turn is under way.
    rests: BotActivity,
    failures: HashMap<RunId, FailureClass>,
    /// When the usage limit is over that a turn met.
    resets: HashMap<RunId, String>,
    /// The turns whose failure and whose hold were noted.
    noted: HashSet<RunId>,
    /// The messages whose turn begins where the thread is by then.
    follow: HashSet<MessageId>,
    /// The requests whose answer may not have reached the bot, and their turns.
    unconfirmed: Vec<(RuntimeRequestId, Option<RunId>)>,
    unread: HashMap<Record, Unread>,
    /// The unread requests whose turn was stopped for them.
    settled: HashSet<String>,
    /// The unread records whose loss was noted.
    missed: HashSet<Record>,
    /// What an agent said in a turn this program does not know.
    unplaced: Vec<Message>,
    notes: Vec<Note>,
    /// The thread was deleted.
    gone: bool,
    /// Until the first snapshot was read whole, what it tells is old, but for the turns of `awaited`.
    begun: bool,
    /// The messages this program sent whose turn it did not see end.
    awaited: HashSet<MessageId>,
    /// What the users of T3 Code wrote whose turn's provider did not begin, as far as this program knows.
    asked: HashMap<MessageId, Message>,
    /// The turns this program had T3 Code stop for the mode they were in, as T3 Code tells.
    stopped: HashSet<RunId>,
    /// Those of them that were cut: the owner is to know.
    cut: HashSet<RunId>,
    /// The requests that no turn waited for, by the message this program sends of an answer to each.
    replies: HashMap<MessageId, RuntimeRequestId>,
    /// When each of them was asked.
    asked_at: HashMap<RuntimeRequestId, String>,
    /// The turn that asked, as far as T3 Code still tells.
    asked_by: HashMap<RuntimeRequestId, RunId>,
    /// The steps the bot gave last in each turn.
    given: HashMap<RunId, Given>,
}

impl Story {
    pub fn new(own: ProviderInstanceId) -> Self {
        Self {
            own,
            turns: Vec::new(),
            at: HashMap::new(),
            rests: BotActivity::Idle,
            failures: HashMap::new(),
            resets: HashMap::new(),
            noted: HashSet::new(),
            follow: HashSet::new(),
            unconfirmed: Vec::new(),
            unread: HashMap::new(),
            settled: HashSet::new(),
            missed: HashSet::new(),
            unplaced: Vec::new(),
            notes: Vec::new(),
            gone: false,
            begun: false,
            awaited: HashSet::new(),
            asked: HashMap::new(),
            stopped: HashSet::new(),
            cut: HashSet::new(),
            replies: HashMap::new(),
            asked_at: HashMap::new(),
            asked_by: HashMap::new(),
            given: HashMap::new(),
        }
    }

    /// The story of a thread that is not there: all that was open in it is cut.
    pub fn over(own: ProviderInstanceId) -> Self {
        Self {
            gone: true,
            ..Self::new(own)
        }
    }

    /// Until the first snapshot was read, a turn of one of these is news also when it is over there.
    pub fn awaits(&mut self, sent: &HashSet<MessageId>) {
        if !self.begun {
            self.awaited.clone_from(sent);
        }
    }

    /// Takes which turn asked what and when, for the turns that the answers begin.
    pub fn asks(&mut self, thread: &ThreadId, generation: u64, item: &TurnStreamItem) {
        for (request, run) in item.asked_in() {
            self.asked_by.insert(request.clone(), run.clone());
        }
        for (request, at) in item.asides() {
            let answer = ids::answer(&ids::request(thread, request));
            let id = ids::message(&answer, generation);
            for id in [ids::again(&id), id] {
                self.replies.insert(id, request.clone());
            }
            let at = at.as_str().to_owned();
            self.asked_at.insert(request.clone(), at);
        }
    }

    /// The turn that asked what this message answers, if it is the answer to a question that no turn waited for.
    /// Of a long thread T3 Code can leave out which turn asked. It is then the one that ran when it was asked:
    /// T3 Code runs one turn at a time in a thread.
    fn asker(&self, message: &MessageId) -> Option<RunId> {
        let there = ids::answered_there(message);
        let request = self.replies.get(message).or(there.as_ref())?;
        if let Some(run) = self.asked_by.get(request) {
            return Some(run.clone());
        }
        let then = self.asked_at.get(request)?.as_str();
        let mut ran = self.all().filter(|(_, told)| {
            let began = told.started_at.as_deref().is_some_and(|at| at <= then);
            let went_on = told.completed_at.as_deref().is_none_or(|at| at >= then);
            began && went_on
        });
        // With two of them it is not known.
        let (run, None) = (ran.next()?.0, ran.next()) else {
            return None;
        };
        run
    }

    /// Whether T3 Code has a turn of this message.
    pub fn has(&self, message: &MessageId) -> bool {
        self.turns
            .iter()
            .any(|turn| turn.run.message_id == *message)
    }

    /// Whether the turn of this message is over.
    pub fn has_ended(&self, message: &MessageId) -> bool {
        let mut turns = self.turns.iter();
        turns.any(|turn| turn.run.message_id == *message && turn.run.status.ended())
    }

    /// Takes one change, and gives back the messages of the bot it tells of.
    pub fn take(&mut self, change: TurnChange) -> Vec<Message> {
        match change {
            TurnChange::Run(run) => {
                self.turn(run);
                let unplaced = std::mem::take(&mut self.unplaced).into_iter();
                return unplaced.filter_map(|said| self.said(said)).collect();
            }
            TurnChange::Message(message) if message.role == Role::Assistant => {
                return self.said(message).into_iter().collect();
            }
            TurnChange::Failure(failure) => {
                if let Some(run) = failure.run_id.clone() {
                    if let Some(at) = failure.resets_at {
                        self.resets.insert(run.clone(), at);
                    }
                    self.failures.insert(run, failure.class);
                }
            }
            TurnChange::AnswerUnconfirmed { request, run_id } => {
                if !self.unconfirmed.iter().any(|(known, _)| *known == request) {
                    self.unconfirmed.push((request, run_id));
                }
            }
            TurnChange::Message(message) if message.follows_the_thread() => {
                self.asked.remove(&message.id);
                self.follow.insert(message.id);
            }
            TurnChange::Message(message) => {
                self.follow.remove(&message.id);
                let began = |turn: &Turn| {
                    turn.run.message_id == message.id && turn.run.started_at.is_some()
                };
                if !self.turns.iter().any(began) {
                    self.asked.insert(message.id.clone(), message);
                }
            }
            TurnChange::Tool(tool) => {
                if let (Some(run), Some(given)) = (tool.run_id(), Given::by(&tool)) {
                    self.given.insert(run.clone(), given);
                }
            }
            TurnChange::Request(_) => {}
        }
        Vec::new()
    }

    /// Gives the message back if the bot said it.
    fn said(&mut self, message: Message) -> Option<Message> {
        self.unplaced.retain(|known| known.id != message.id);
        let told = message.run_id.as_ref().and_then(|run| self.told(run));
        let Some(told) = told else {
            self.unplaced.push(message);
            return None;
        };
        if !self.owns(&told) {
            // A turn that does not read may yet turn out to be the bot's.
            let known = message
                .run_id
                .as_ref()
                .is_some_and(|run| self.at.contains_key(run));
            if !known && told.instance.is_none() {
                self.unplaced.push(message);
            }
            return None;
        }
        let at = message.run_id.as_ref().and_then(|run| self.at.get(run));
        if let Some(turn) = at.map(|at| &mut self.turns[*at]) {
            if !turn.said.contains(&message.id) {
                turn.said.push(message.id.clone());
            }
            if turn.said.last() == Some(&message.id) {
                turn.streaming = message.streaming;
            }
        }
        Some(message)
    }

    /// What is known of a turn, also when T3 Code last told of it in a way that does not read.
    fn told(&self, run: &RunId) -> Option<Told> {
        let known = self.at.get(run).map(|at| Told::of(&self.turns[*at].run));
        let record = Record {
            kind: Kind::Run,
            id: Some(run.as_str().to_owned()),
        };
        let hidden = self.unread.get(&record).and_then(|u| u.told.clone());
        match (hidden, known) {
            (Some(hidden), Some(known)) => Some(hidden.or(known)),
            (hidden, known) => hidden.or(known),
        }
    }

    fn owns(&self, told: &Told) -> bool {
        told.instance.as_ref() == Some(&self.own)
    }

    fn is_own(&self, run: &Run) -> bool {
        self.owns(&Told::of(run))
    }

    fn own_turns(&self) -> impl DoubleEndedIterator<Item = &Turn> {
        self.turns.iter().filter(|turn| self.is_own(&turn.run))
    }

    /// Every turn there is, in the order of the thread and those that do not read last.
    fn all(&self) -> impl Iterator<Item = (Option<RunId>, Told)> {
        let known = self.turns.iter().map(|turn| turn.run.id.clone());
        let known = known.filter_map(|id| Some((Some(id.clone()), self.told(&id)?)));
        known.chain(self.hidden())
    }

    /// The turns that never were read.
    fn hidden(&self) -> impl Iterator<Item = (Option<RunId>, Told)> {
        let turns = self.unread.values().filter_map(|unread| {
            let id = unread.run.as_ref().map(RunId::new);
            Some((id, unread.told.clone()?))
        });
        turns.filter(|(id, _)| !id.as_ref().is_some_and(|id| self.at.contains_key(id)))
    }

    /// Whether the turn, while it waits, begins on the instance the thread is on by then.
    fn follows_the_thread(&self, run: Option<&RunId>) -> bool {
        let at = run.and_then(|run| self.at.get(run));
        at.is_some_and(|at| self.follow.contains(&self.turns[*at].run.message_id))
    }

    /// The turns that are not the bot's, or would not be once they begin, with the thread on the
    /// instance `on`. Those that wait come first: T3 Code begins the next of them as soon as the one
    /// that runs is stopped.
    pub fn strangers(&self, on: Option<&ProviderInstanceId>) -> Vec<Stranger> {
        let away = on.is_some_and(|on| *on != self.own);
        let strangers = self.all().filter(|(id, told)| {
            let waits = told.status == Some(RunStatus::Queued);
            !self.owns(told) || away && waits && self.follows_the_thread(id.as_ref())
        });
        let stands = |told: &Told| match &told.status {
            Some(RunStatus::Queued) => Stands::Waits,
            Some(RunStatus::Completed) => Stands::Over,
            Some(RunStatus::Preparing | RunStatus::Starting) if told.started_at.is_none() => {
                Stands::Begins
            }
            Some(status) if status.ended() && told.started_at.is_none() => Stands::Never,
            Some(status) if status.ended() => Stands::Over,
            _ => Stands::Runs,
        };
        let told = strangers.map(|(id, told)| Stranger {
            names_none: self.follows_the_thread(id.as_ref()),
            id,
            stands: stands(&told),
            ended_at: told.completed_at,
        });
        let mut told: Vec<_> = told.collect();
        told.sort_by_key(|stranger| stranger.stands != Stands::Waits);
        told
    }

    /// What the bot said in turns that began after `then`, the last first.
    pub fn said_since(&self, then: &str) -> Vec<MessageId> {
        let after = |turn: &&Turn| turn.run.started_at.as_deref().is_some_and(|at| at > then);
        let turns = self.own_turns().rev().filter(after);
        turns
            .flat_map(|turn| turn.said.iter().rev())
            .cloned()
            .collect()
    }

    /// The turn under way, whoever's it is. T3 Code runs one at a time in a thread.
    pub fn under_way(&self) -> Option<RunId> {
        let known = self.turns.iter().rfind(|turn| turn.under_way());
        known.map(|turn| turn.run.id.clone()).or_else(|| {
            let waits = |told: &Told| told.status == Some(RunStatus::Queued);
            let runs = |(_, told): &(_, Told)| !told.ended() && !waits(told);
            self.hidden().find(runs)?.0
        })
    }

    /// The turn under way, or the first of those that are to begin and that T3 Code does not hold.
    pub fn works_on(&self) -> Option<RunId> {
        let waits = || self.turns.iter().find(|turn| turn.works());
        self.under_way()
            .or_else(|| waits().map(|turn| turn.run.id.clone()))
    }

    /// The bot's turn under way, if it began before `then`. What was asked then, it asked: T3 Code runs
    /// one turn at a time in a thread.
    pub fn under_way_since(&self, then: &str) -> Option<RunId> {
        let run = self.under_way()?;
        let told = self.told(&run)?;
        let before = told.started_at.as_deref().is_some_and(|at| at < then);
        (before && self.owns(&told)).then_some(run)
    }

    pub fn status(&self, run: &RunId) -> Option<RunStatus> {
        self.told(run)?.status
    }

    pub fn is_the_bots(&self, run: &RunId) -> bool {
        self.told(run).is_some_and(|told| self.owns(&told))
    }

    /// Whether the turn did not end, as far as this program knows.
    pub fn is_open(&self, run: &RunId) -> bool {
        self.told(run).is_some_and(|told| !told.ended())
    }

    /// The turn under way, or else the last that ended. T3 Code moves what waits behind what comes later, so
    /// the order in which it told them does not say.
    pub fn latest(&self) -> Option<&Run> {
        let open = |run: &&Run| !run.status.ended() && run.status != RunStatus::Queued;
        let mut turns = self.turns.iter().map(|turn| &turn.run);
        turns.rfind(open).or_else(|| self.last_ended())
    }

    /// The last turn that ended. One taken back from the queue never was a turn.
    fn last_ended(&self) -> Option<&Run> {
        let turns = self.turns.iter().map(|turn| &turn.run);
        let ended = turns.filter(|run| {
            let taken_back = run.status == RunStatus::Cancelled && run.started_at.is_none();
            run.status.ended() && !taken_back
        });
        ended.max_by(|a, b| a.completed_at.cmp(&b.completed_at))
    }

    /// Whether this program had T3 Code stop the turn for its mode, also before it started anew.
    pub fn was_stopped(&self, run: &RunId) -> bool {
        self.stopped.contains(run)
    }

    /// The bot's turns that this program stopped before its provider got anything, but for those whose message
    /// went again.
    pub fn unbegun(&self) -> Vec<RunId> {
        let unbegun = self.own_turns().map(|turn| &turn.run).filter(|run| {
            matches!(run.status, RunStatus::Interrupted | RunStatus::Failed)
                && run.started_at.is_none()
                && self.was_stopped(&run.id)
                && !self.went_again(run)
        });
        unbegun.map(|run| run.id.clone()).collect()
    }

    /// The turns this program has names for, each with what T3 Code made of it: the turn of the message itself,
    /// the one that went in its place, those that T3 Code began to go on with it by itself, and those that an
    /// answer to a question of it began. An answer whose turn is not known is of none: a task left open is better
    /// than one said to be done.
    pub fn chains(&self, names: &Names) -> Vec<Chain> {
        let mut chains: Vec<Chain> = Vec::new();
        for turn in self.own_turns() {
            let run = &turn.run;
            let before = run.continues.clone().or_else(|| run.after_limit.clone());
            let before = before.or_else(|| self.asker(&run.message_id));
            let of = |chain: &&Chain| before.as_ref().is_some_and(|run| chain.runs.contains(run));
            let work: Option<Work> = names.of(&run.message_id).cloned();
            let work = work.or_else(|| chains.iter().find(of).map(|chain| chain.turn.clone()));
            let Some(work) = work else {
                continue;
            };
            match chains.iter_mut().find(|chain| chain.turn == work) {
                Some(chain) => chain.runs.push(run.id.clone()),
                None => chains.push(Chain {
                    turn: work,
                    runs: vec![run.id.clone()],
                }),
            }
        }
        chains
    }

    pub fn run(&self, run: &RunId) -> Option<&Run> {
        self.at.get(run).map(|at| &self.turns[*at].run)
    }

    pub fn failure(&self, run: &RunId) -> Option<&FailureClass> {
        self.failures.get(run)
    }

    /// When the usage limit is over that this turn met, if T3 Code knows. Without that it never goes on by itself.
    pub fn limited_until(&self, run: &RunId) -> Option<&str> {
        let limited = self.failure(run) == Some(&FailureClass::UsageLimit);
        self.resets.get(run).filter(|_| limited).map(String::as_str)
    }

    pub fn given(&self, run: &RunId) -> Option<&Given> {
        self.given.get(run)
    }

    pub fn is_gone(&self) -> bool {
        self.gone
    }

    /// Whether the message of this turn went once more. T3 Code lets go on behind it what it held.
    pub fn went_again(&self, run: &Run) -> bool {
        let again = ids::again(&run.message_id);
        self.turns.iter().any(|turn| turn.run.message_id == again)
    }

    /// What the owner asked in this turn, if it can go again as it was.
    pub fn asked(&self, run: &RunId) -> Option<&Message> {
        let run = &self.turns[*self.at.get(run)?].run;
        let message = self.asked.get(&run.message_id)?;
        let whole = message.created_by == Actor::User && message.attachments.is_empty();
        (whole && run.continues.is_none()).then_some(message)
    }

    /// Whether T3 Code holds a turn of the bot back.
    pub fn is_held(&self) -> bool {
        let held = |turn: &Turn| turn.run.held && turn.run.status == RunStatus::Queued;
        self.own_turns().any(held)
    }

    /// This program stopped the turn for its mode, and the owner is to know: the task was cut.
    pub fn is_cut(&mut self, run: &RunId) {
        if !self.cut.insert(run.clone()) {
            return;
        }
        if self.last_ended().is_some_and(|last| last.id == *run) {
            self.rests = BotActivity::Error;
        }
    }

    /// T3 Code holds what waits because this program had it do so. That is no news.
    pub fn holds_for_us(&mut self) {
        self.notes.retain(|note| !matches!(note, Note::Held));
    }

    fn turn(&mut self, run: Run) {
        let ended = run.status.ended();
        if run.started_at.is_some() {
            self.asked.remove(&run.message_id);
        }
        let news = match self.at.get(&run.id) {
            Some(&at) => {
                let was = std::mem::replace(&mut self.turns[at].run, run.clone());
                was.status != run.status
            }
            None => {
                self.at.insert(run.id.clone(), self.turns.len());
                self.turns.push(Turn {
                    run: run.clone(),
                    said: Vec::new(),
                    streaming: false,
                });
                true
            }
        };
        if ended && news && self.is_own(&run) {
            let news = self.begun || self.awaited.contains(&run.message_id);
            let cut = self.cut.contains(&run.id) && run.status != RunStatus::Completed;
            self.rests = if cut {
                BotActivity::Error
            } else {
                rest_after(&run.status, news)
            };
        }
    }

    /// Everything a stream item says was taken: what is left to note can be judged now.
    pub fn read(&mut self) {
        let latest = self.own_turns().rfind(|turn| turn.run.status.ended());
        let latest = latest.map(|turn| turn.run.id.clone());
        for turn in &self.turns {
            if turn.run.instance.as_ref() != Some(&self.own) {
                continue;
            }
            let run = &turn.run;
            if run.held && run.status == RunStatus::Queued && self.noted.insert(run.id.clone()) {
                self.notes.push(Note::Held);
            }
            if run.status != RunStatus::Failed || self.noted.contains(&run.id) {
                continue;
            }
            // Before the first snapshot, only the thread's latest word is still news.
            let old = !self.begun && Some(&run.id) != latest.as_ref();
            if old {
                self.noted.insert(run.id.clone());
            } else if let Some(class) = self.failures.get(&run.id).cloned() {
                self.noted.insert(run.id.clone());
                self.notes.push(Note::Failed(class));
            }
        }
        for message in &self.unplaced {
            let record = Record {
                kind: Kind::Message,
                id: Some(message.id.as_str().to_owned()),
            };
            let unread = Unread {
                record: record.clone(),
                run: None,
                over: false,
                told: None,
            };
            self.unread.insert(record, unread);
        }
        // T3 Code does not say of which turn a request is.
        let under_way = self.under_way();
        let requests = |unread: &&mut Unread| unread.record.kind == Kind::Request;
        for unread in self.unread.values_mut().filter(requests) {
            let under_way = || under_way.as_ref().map(|run| run.as_str().to_owned());
            unread.run = unread.run.take().or_else(under_way);
        }
        let over: Vec<_> = self
            .unread
            .values()
            .filter(|unread| self.weighs(unread) == Weight::Lost)
            .filter(|unread| !self.missed.contains(&unread.record))
            .map(|unread| unread.record.clone())
            .collect();
        for record in over {
            // What was over before the first snapshot is no news.
            if self.begun {
                self.notes.push(Note::Missed);
            }
            self.missed.insert(record);
        }
        self.begun = true;
    }

    /// Takes what an item of the stream could not be read for. A record that was read since is no
    /// longer among them.
    pub fn sees(&mut self, sight: &Sight) {
        if sight.snapshot {
            self.unread.clear();
        }
        for (run, ours) in &sight.stopped {
            if *ours {
                self.stopped.insert(run.clone());
            } else {
                self.stopped.remove(run);
            }
        }
        if let Some(record) = &sight.read {
            self.unread.remove(record);
        }
        for unread in &sight.unread {
            if unread.over {
                self.unread.remove(&unread.record);
            } else {
                self.unread.insert(unread.record.clone(), unread.clone());
            }
        }
    }

    /// Whether something that could not be read may be of what the bot does now, or will do.
    pub fn is_blind(&self) -> bool {
        self.unread
            .values()
            .any(|unread| self.weighs(unread) == Weight::Blinds)
    }

    fn weighs(&self, unread: &Unread) -> Weight {
        let run = unread.run.as_ref().map(RunId::new);
        let told = run.and_then(|run| self.told(&run));
        let ended = told.as_ref().map(Told::ended);
        let anothers = told.is_some_and(|told| !self.owns(&told));
        match unread.record.kind {
            Kind::Thread => Weight::Blinds,
            Kind::Run if anothers && ended == Some(true) => Weight::Nothing,
            Kind::Run => Weight::Blinds,
            _ if anothers => Weight::Nothing,
            Kind::Request if ended == Some(true) || self.settled.contains(&asked(unread)) => {
                Weight::Lost
            }
            Kind::Request => Weight::Blinds,
            // T3 Code names the turn of all the bot says and does in one.
            Kind::Message | Kind::Item if ended == Some(false) => Weight::Blinds,
            Kind::Message | Kind::Item => Weight::Lost,
        }
    }

    /// The requests that wait and cannot be read, by a name for [`Story::settle`], with their turn.
    /// They cannot be refused either.
    pub fn unread_requests(&self) -> Vec<(String, Option<RunId>)> {
        let unread = self.unread.values();
        let requests = unread.filter(|unread| unread.record.kind == Kind::Request);
        let waiting = requests.filter(|unread| self.weighs(unread) == Weight::Blinds);
        waiting
            .map(|unread| (asked(unread), unread.run.as_ref().map(RunId::new)))
            .collect()
    }

    /// The turn of this request was stopped, so nothing waits for it any longer.
    pub fn settle(&mut self, request: &str) {
        self.settled.insert(request.to_owned());
    }

    /// The requests whose answer may not have reached the bot while its turn goes on. It may wait
    /// for one for ever.
    pub fn unconfirmed(&self) -> Vec<(RuntimeRequestId, RunId)> {
        let own = |run: &RunId| {
            let turn = self.at.get(run).map(|at| &self.turns[*at]);
            turn.is_some_and(|turn| turn.under_way() && self.is_own(&turn.run))
        };
        let of = |(request, run): &(RuntimeRequestId, Option<RunId>)| {
            let run = run.clone().or_else(|| self.under_way())?;
            own(&run).then(|| (request.clone(), run))
        };
        self.unconfirmed.iter().filter_map(of).collect()
    }

    /// The thread is gone: what was not whole in it never will be.
    pub fn end(&mut self) {
        self.gone = true;
    }

    /// What ended just now was stopped by the owner, however T3 Code has it: it may say that the turn failed,
    /// since the bot's instance goes with a pause. So it is no news, and the bot rests as after any other stop.
    pub fn is_stopped(&mut self) {
        self.rests = BotActivity::Idle;
        self.notes
            .retain(|note| !matches!(note, Note::Failed(_) | Note::Held));
    }

    pub fn notes(&mut self) -> Vec<Note> {
        std::mem::take(&mut self.notes)
    }

    /// What the bot does now. A message that waits its turn behind another changes nothing, and
    /// one that is held counts for nothing: nothing works on it. Nor on one behind the usage limit, which T3 Code
    /// does not say that it holds.
    pub fn activity(&self) -> BotActivity {
        let at_work = |turn: &&Turn| {
            turn.works()
                && !matches!(
                    turn.run.status,
                    RunStatus::Preparing | RunStatus::Queued | RunStatus::Starting
                )
        };
        match self.own_turns().rfind(at_work) {
            Some(turn) if turn.streaming => BotActivity::Writing,
            Some(_) => BotActivity::Working,
            None if self.at_the_limit().is_none() && self.own_turns().any(Turn::works) => {
                BotActivity::Thinking
            }
            None => self.rests.clone(),
        }
    }

    /// Whether the bot rests until the usage limit is over, and `next` is the turn T3 Code then goes on with.
    pub fn waits_for_the_limit(&self, next: Option<&RunId>) -> bool {
        self.at_the_limit().is_some_and(|run| Some(&run.id) == next)
    }

    /// The bot's last turn, when that met the usage limit. T3 Code lets go on nothing that it holds behind one.
    pub fn at_the_limit(&self) -> Option<&Run> {
        self.latest().filter(|run| {
            self.is_own(run)
                && run.status == RunStatus::Failed
                && self.failure(&run.id) == Some(&FailureClass::UsageLimit)
        })
    }

    /// Whether a turn is under way, whoever's it is: T3 Code changes little of the thread then.
    pub fn is_at_work(&self) -> bool {
        !self.gone && self.turns.iter().any(Turn::under_way)
    }

    /// How the message stands. T3 Code says that a text no longer comes also when it was cut, so
    /// only the turn's end tells, or another message of the same turn after it: the bot does not
    /// begin one before it ended the one before.
    pub fn fate(&self, message: &MessageId, run: Option<&RunId>, streaming: bool) -> Fate {
        let Some(turn) = run
            .and_then(|run| self.at.get(run))
            .map(|at| &self.turns[*at])
        else {
            return if self.gone {
                Fate::Cut
            } else if streaming {
                Fate::Growing
            } else {
                Fate::Whole
            };
        };
        let followed = turn.said.last().is_some_and(|last| last != message);
        match &turn.run.status {
            _ if followed && !streaming => Fate::Whole,
            RunStatus::Completed => Fate::Whole,
            status if status.ended() || self.gone => Fate::Cut,
            _ => Fate::Growing,
        }
    }
}

/// The name of a request that cannot be read: T3 Code's id, or that of its turn when it has none.
fn asked(request: &Unread) -> String {
    let name = request.record.id.as_ref().or(request.run.as_ref());
    name.cloned().unwrap_or_default()
}

/// What a bot does after a turn that ended so. A turn that ended before the connector began to
/// read, and that it did not send, is no news but for a failure, which stands until the bot does
/// something else.
fn rest_after(status: &RunStatus, news: bool) -> BotActivity {
    match status {
        RunStatus::Failed => BotActivity::Error,
        RunStatus::Completed if news => BotActivity::Done,
        _ => BotActivity::Idle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::ThreadId;
    use crate::turn::{TurnStreamItem, TurnWatch};
    use serde_json::{Value, json};

    fn run(id: &str, status: &str) -> Value {
        json!({
            "id": id, "threadId": "t", "userMessageId": format!("asks-{id}"), "status": status,
            "providerInstanceId": "own"
        })
    }

    fn own() -> ProviderInstanceId {
        ProviderInstanceId::new("own")
    }

    fn held(id: &str) -> Value {
        let mut run = run(id, "queued");
        run["queueHeld"] = json!(true);
        run
    }

    fn said(id: &str, run: &str, text: &str, streaming: bool) -> Value {
        json!({
            "id": id, "threadId": "t", "runId": run, "role": "assistant", "text": text,
            "createdBy": "agent", "creationSource": "provider", "attachments": [],
            "streaming": streaming
        })
    }

    fn failure(run: &str, message: &str) -> Value {
        json!({
            "type": "error", "id": format!("why-{run}"), "threadId": "t", "runId": run,
            "status": "failed",
            "failure": { "class": "provider_error", "message": message }
        })
    }

    fn read(story: &mut Story, item: Value) {
        let item: TurnStreamItem = serde_json::from_value(item).expect("an item");
        let mut watch = TurnWatch::new(ThreadId::new("t"));
        for change in watch.apply(&item).expect("of this thread") {
            story.take(change);
        }
        story.read();
    }

    fn snapshot(story: &mut Story, runs: &[Value], messages: &[Value], items: &[Value]) {
        read(
            story,
            json!({ "kind": "snapshot", "projection": {
                "thread": { "id": "t" }, "runs": runs, "messages": messages,
                "runtimeRequests": [], "turnItems": items
            }}),
        );
    }

    fn event(story: &mut Story, kind: &str, payload: Value) {
        read(
            story,
            json!({ "kind": "event", "event": { "threadId": "t", "type": kind, "payload": payload } }),
        );
    }

    fn fate(story: &Story, message: &str, run: &str, streaming: bool) -> Fate {
        story.fate(&MessageId::new(message), Some(&RunId::new(run)), streaming)
    }

    /// T3 Code names the request in the id of the message it makes, and leaves out who asked in a long thread.
    /// Two turns were cut, and each has a question.
    #[test]
    fn an_answer_goes_on_with_the_turn_that_asked_or_with_none() {
        let at = |second: u32| json!(format!("2026-12-22T00:00:0{second}.000Z"));
        let bot = client_contract::BotId("b".into());
        let turn = |id: &str| central::engine::Turn {
            message: client_contract::MessageId(id.into()),
            attempt: 1,
        };
        let request = ids::request(&ThreadId::new("t"), &RuntimeRequestId::new("q1"));
        let ours = ids::message(&ids::answer(&request), 1);
        let (ours, again) = (ours.as_str().to_owned(), ids::again(&ours));
        let (first, second, none) = (Some("one"), Some("two"), None);
        // The message, whether T3 Code tells who asked, when the first asked, and when the second began.
        for (message, told, asked, began, of) in [
            ("async-answer:q1", true, 2, 4, first),
            ("async-answer:q1", false, 2, 4, first),
            ("async-answer:q2", true, 2, 4, second),
            ("async-answer:q2", false, 2, 4, second),
            (&ours, true, 2, 4, first),
            (&ours, false, 2, 4, first),
            (again.as_str(), false, 2, 4, first),
            // Nobody ran by then, or more than one as far as can be told.
            ("async-answer:q1", false, 0, 4, none),
            ("async-answer:q1", false, 2, 1, none),
            // A request that is not known, a form that is not, and a message of another kind.
            ("async-answer:q9", true, 2, 4, none),
            ("async-answer:q1:2", true, 2, 4, none),
            ("q1", true, 2, 4, none),
        ] {
            let run = |id: &str, message: &str, status: &str, began: u32, ended: u32| {
                json!({
                    "id": id, "threadId": "t", "userMessageId": message, "status": status,
                    "providerInstanceId": "own", "startedAt": at(began), "completedAt": at(ended)
                })
            };
            let sent = |id: &str| ids::message(&turn(id).message, 1).as_str().to_owned();
            let runs = [
                run("r1", &sent("one"), "cancelled", 1, 3),
                run("r2", &sent("two"), "cancelled", began, 6),
                run("r3", message, "completed", 7, 8),
            ];
            let asks = |id: &str, asked: u32| {
                json!({
                    "id": id, "kind": "user_input", "status": "resolved", "createdAt": at(asked),
                    "responseCapability": { "type": "message" }
                })
            };
            let item = |id: &str, run: &str| {
                json!({
                    "type": "user_input_request", "id": format!("i-{id}"), "requestId": id, "threadId": "t",
                    "nodeId": "n", "runId": run, "status": "completed", "questions": []
                })
            };
            let items = [item("q1", "r1"), item("q2", "r2")];
            let snapshot: TurnStreamItem = serde_json::from_value(json!({
                "kind": "snapshot", "projection": {
                    "thread": { "id": "t" }, "runs": runs, "messages": [],
                    "runtimeRequests": [asks("q1", asked), asks("q2", 5)],
                    "turnItems": if told { &items[..] } else { &[] }
                }
            }))
            .expect("an item");
            let mut story = Story::new(own());
            story.asks(&ThreadId::new("t"), 1, &snapshot);
            let mut watch = TurnWatch::new(ThreadId::new("t"));
            for change in watch.apply(&snapshot).expect("of this thread") {
                story.take(change);
            }
            story.read();
            let mut names = Names::default();
            names.add(&turn("one"), &bot, 1);
            names.add(&turn("two"), &bot, 1);
            let chains = story.chains(&names);
            let mut with = chains
                .iter()
                .filter(|chain| chain.runs.contains(&RunId::new("r3")));
            let got = with.next().map(|chain| chain.turn.message.0.as_str());
            assert_eq!(got, of, "{message}, {told}, {asked}, {began}");
            assert_eq!(chains.len(), 2);
        }
    }

    /// T3 Code begins nothing behind the limit but what comes next, and does not mark what waits there as held.
    #[test]
    fn a_bot_at_the_usage_limit_does_not_think_while_something_waits() {
        for (class, activity) in [
            ("usage_limit", BotActivity::Error),
            ("provider_error", BotActivity::Thinking),
        ] {
            let mut story = Story::over(own());
            let mut why = failure("one", "words");
            why["failure"]["class"] = json!(class);
            let turns = |third: &str| {
                let mut first = run("one", "failed");
                (first["startedAt"], first["completedAt"]) = (json!("1"), json!("2"));
                [first, run("two", "queued"), run("three", third)]
            };
            snapshot(&mut story, &turns("queued"), &[], &[why.clone()]);
            assert_eq!(story.activity(), activity, "{class}");
            snapshot(&mut story, &turns("starting"), &[], &[why]);
            assert_eq!(story.activity(), BotActivity::Thinking, "{class}");
        }
    }

    #[test]
    fn each_status_of_a_turn_is_something_the_bot_does() {
        for (status, activity) in [
            ("preparing", BotActivity::Thinking),
            ("queued", BotActivity::Thinking),
            ("starting", BotActivity::Thinking),
            ("running", BotActivity::Working),
            ("completed", BotActivity::Done),
            ("interrupted", BotActivity::Idle),
            ("cancelled", BotActivity::Idle),
            ("rolled_back", BotActivity::Idle),
            ("failed", BotActivity::Error),
        ] {
            let mut story = Story::new(own());
            snapshot(&mut story, &[], &[], &[]);
            assert_eq!(story.activity(), BotActivity::Idle);
            event(&mut story, "run.created", run("r", status));
            assert_eq!(story.activity(), activity, "{status}");
        }
    }

    #[test]
    fn a_bot_writes_while_the_last_message_of_its_turn_comes() {
        let mut story = Story::new(own());
        snapshot(&mut story, &[run("r", "running")], &[], &[]);
        for (message, streaming, activity) in [
            ("m1", true, BotActivity::Writing),
            ("m1", false, BotActivity::Working),
            ("m2", true, BotActivity::Writing),
            // An older message changes, and the bot still writes the new one.
            ("m1", false, BotActivity::Writing),
        ] {
            let said = said(message, "r", "text", streaming);
            event(&mut story, "message.updated", said);
            assert_eq!(story.activity(), activity);
        }
    }

    #[test]
    fn a_message_that_waits_behind_a_turn_changes_nothing_of_what_the_bot_does() {
        let mut story = Story::new(own());
        let runs = [run("r1", "running"), run("r2", "queued")];
        snapshot(&mut story, &runs, &[], &[]);
        assert_eq!(story.activity(), BotActivity::Working);
        event(&mut story, "run.updated", run("r1", "completed"));
        assert_eq!(story.activity(), BotActivity::Thinking);
    }

    #[test]
    fn a_held_message_is_noted_once_and_the_bot_is_free() {
        let mut story = Story::new(own());
        for _ in 0..2 {
            let runs = [run("r1", "interrupted"), held("r2")];
            snapshot(&mut story, &runs, &[], &[]);
            assert_eq!(story.activity(), BotActivity::Idle);
            assert!(!story.is_at_work());
        }
        assert_eq!(story.notes(), [Note::Held]);
    }

    /// Of what is over when the connector begins to read, only a failure of the last turn still
    /// says something of the bot.
    #[test]
    fn what_ended_before_the_first_snapshot_is_old() {
        let mut why = [failure("r1", "first"), failure("r2", "second")];
        why[1]["failure"]["class"] = json!("usage_limit");
        let mut story = Story::new(own());
        let runs = [run("r1", "failed"), run("r2", "failed")];
        snapshot(&mut story, &runs, &[], &why);
        assert_eq!(story.activity(), BotActivity::Error);
        let notes = story.notes();
        assert_eq!(notes, [Note::Failed(FailureClass::UsageLimit)]);

        let mut story = Story::new(own());
        let runs = [run("r1", "failed"), run("r2", "completed")];
        snapshot(&mut story, &runs, &[], &[failure("r1", "first")]);
        assert_eq!(story.activity(), BotActivity::Idle);
        assert_eq!(story.notes(), []);
    }

    /// The connector sent a message, and its turn was over before the thread was read.
    #[test]
    fn a_turn_of_what_was_sent_is_news_also_when_it_is_over_at_the_first_snapshot() {
        let sent = HashSet::from([MessageId::new("asks-r2")]);
        let mut story = Story::new(own());
        story.awaits(&sent);
        snapshot(&mut story, &[run("r1", "completed")], &[], &[]);
        assert_eq!(story.activity(), BotActivity::Idle, "another's");
        assert!(!story.has_ended(&MessageId::new("asks-r2")));

        let mut story = Story::new(own());
        story.awaits(&sent);
        let runs = [run("r1", "completed"), run("r2", "completed")];
        snapshot(&mut story, &runs, &[], &[]);
        assert_eq!(story.activity(), BotActivity::Done);
        assert!(story.has_ended(&MessageId::new("asks-r2")));
    }

    /// The failure comes before or after the turn's end, and again with every snapshot.
    #[test]
    fn a_failure_is_noted_once_and_without_a_word_of_t3_codes() {
        for why_first in [true, false] {
            let mut story = Story::new(own());
            snapshot(&mut story, &[run("r", "running")], &[], &[]);
            let mut steps = [
                ("turn-item.updated", failure("r", "it broke")),
                ("run.updated", run("r", "failed")),
            ];
            if !why_first {
                steps.reverse();
            }
            for (kind, payload) in steps {
                event(&mut story, kind, payload);
            }
            let runs = [run("r", "failed")];
            snapshot(&mut story, &runs, &[], &[failure("r", "it broke")]);
            assert_eq!(story.notes(), [Note::Failed(FailureClass::ProviderError)]);
            assert_eq!(story.activity(), BotActivity::Error);
        }
    }

    #[test]
    fn only_the_end_of_the_turn_or_a_later_message_says_that_a_text_is_whole() {
        let mut story = Story::new(own());
        snapshot(&mut story, &[run("r", "running")], &[], &[]);
        event(&mut story, "message.updated", said("m1", "r", "a", false));
        assert_eq!(fate(&story, "m1", "r", false), Fate::Growing);
        event(&mut story, "message.updated", said("m2", "r", "b", true));
        assert_eq!(fate(&story, "m1", "r", false), Fate::Whole);
        assert_eq!(fate(&story, "m1", "r", true), Fate::Growing);
        assert_eq!(fate(&story, "m2", "r", true), Fate::Growing);
        for (status, last) in [
            ("completed", Fate::Whole),
            ("failed", Fate::Cut),
            ("interrupted", Fate::Cut),
            ("cancelled", Fate::Cut),
        ] {
            event(&mut story, "run.updated", run("r", status));
            assert_eq!(fate(&story, "m2", "r", false), last, "{status}");
            assert_eq!(fate(&story, "m1", "r", false), Fate::Whole, "{status}");
        }
    }

    #[test]
    fn what_was_not_whole_in_a_deleted_thread_is_cut() {
        let mut story = Story::new(own());
        snapshot(&mut story, &[run("r", "running")], &[], &[]);
        event(&mut story, "message.updated", said("m1", "r", "a", false));
        event(&mut story, "message.updated", said("m2", "r", "b", true));
        story.end();
        assert!(!story.is_at_work());
        assert_eq!(fate(&story, "m1", "r", false), Fate::Whole);
        assert_eq!(fate(&story, "m2", "r", true), Fate::Cut);
        assert_eq!(fate(&Story::over(own()), "m2", "r", true), Fate::Cut);
    }

    /// The mark stays in the thread for ever, and says something only of a turn that goes on.
    #[test]
    fn an_answer_that_may_not_have_arrived_counts_while_its_turn_goes_on() {
        let mut lost = failure("r1", "");
        lost["id"] = json!("turn-item:runtime-request-delivery-failure:q");
        let mut story = Story::new(own());
        let runs = [run("r1", "running")];
        snapshot(&mut story, &runs, &[], std::slice::from_ref(&lost));
        let waits = (RuntimeRequestId::new("q"), RunId::new("r1"));
        assert_eq!(story.unconfirmed(), [waits]);
        let runs = [run("r1", "completed"), run("r2", "running")];
        snapshot(&mut story, &runs, &[], &[lost]);
        assert_eq!(story.unconfirmed(), []);
    }

    /// Where each turn runs and how it stands, also of one that does not read.
    #[test]
    fn a_turn_is_the_bots_only_if_it_says_so() {
        let turn = |id: &str, instance: Value, status: &str| {
            let mut run = run(id, status);
            run["providerInstanceId"] = instance;
            run
        };
        let other = || json!("other");
        let mut began = turn("cut", other(), "cancelled");
        began["startedAt"] = json!("2026");
        let mut again = turn("again", other(), "starting");
        again["startedAt"] = json!("2026");
        let mut hidden = turn("hidden", other(), "running");
        hidden["userMessageId"] = Value::Null;
        let strange = [
            (turn("own", json!("own"), "running"), None),
            (turn("broke", other(), "failed"), Some(Stands::Never)),
            (turn("early", other(), "interrupted"), Some(Stands::Never)),
            (turn("waits", other(), "queued"), Some(Stands::Waits)),
            (turn("prepares", other(), "preparing"), Some(Stands::Begins)),
            (turn("starts", other(), "starting"), Some(Stands::Begins)),
            (again, Some(Stands::Runs)),
            (turn("new", other(), "a new word"), Some(Stands::Runs)),
            (turn("done", other(), "completed"), Some(Stands::Over)),
            (turn("back", other(), "cancelled"), Some(Stands::Never)),
            (began, Some(Stands::Over)),
            (turn("unnamed", Value::Null, "running"), Some(Stands::Runs)),
            (hidden, Some(Stands::Runs)),
            (json!({ "id": "bare" }), Some(Stands::Runs)),
        ];
        for (run, stands) in strange {
            let mut story = Story::new(own());
            sees(&mut story, event_of("run.updated", run.clone()));
            let found: Vec<_> = story.strangers(None).iter().map(|s| s.stands).collect();
            assert_eq!(found, Vec::from_iter(stands), "{run}");
            let id = run["id"].as_str().expect("an id");
            let said = json!({ "kind": "event", "event": {
                "threadId": "t", "type": "message.updated", "payload": said("m", id, "x", false)
            }});
            let shown = sees(&mut story, said);
            assert_eq!(shown, usize::from(id == "own"), "{run}");
        }
        // What was read before says the rest of one that does not read now, and the other way.
        let mut story = Story::new(own());
        let known = turn("r", json!("own"), "running");
        sees(&mut story, event_of("run.updated", known.clone()));
        let hidden = json!({ "id": "r", "status": "completed" });
        sees(&mut story, event_of("run.updated", hidden));
        assert_eq!(story.strangers(None), []);
        let moved = json!({ "id": "r", "status": "running", "providerInstanceId": "other" });
        sees(&mut story, event_of("run.updated", moved));
        assert_eq!(story.strangers(None)[0].stands, Stands::Runs);
    }

    #[test]
    fn what_waits_elsewhere_comes_before_what_runs() {
        let turns = ["running", "queued", "starting", "queued"].map(|status| {
            let mut run = run(&format!("{status}-{}", status.len()), status);
            run["providerInstanceId"] = json!("other");
            run
        });
        let mut turns = turns.to_vec();
        turns[3]["id"] = json!("last");
        let mut story = Story::new(own());
        snapshot(&mut story, &turns, &[], &[]);
        let strangers = story.strangers(None);
        let ids = strangers.iter().filter_map(|s| s.id.as_ref());
        let ids: Vec<_> = ids.map(RunId::as_str).collect();
        assert_eq!(ids, ["queued-6", "last", "running-7", "starting-8"]);
    }

    /// The record of its turn names the bot's own instance, and T3 Code begins it where the thread is.
    #[test]
    fn what_names_no_instance_begins_where_the_thread_is() {
        let monitor = json!({ "source": { "kind": "monitor" }, "outcome": "unknown" });
        let command = json!({ "source": { "kind": "command" }, "outcome": "completed" });
        let by_provider = json!({
            "createdBy": "agent", "creationSource": "provider", "notification": monitor
        });
        let other = ProviderInstanceId::new("other");
        for (more, follows) in [
            (json!({}), false),
            (json!({ "followsThreadSelection": true }), true),
            (json!({ "delegatedCompletion": { "taskIds": [] } }), true),
            (json!({ "notification": monitor }), true),
            (json!({ "notification": command }), false),
            (by_provider, false),
        ] {
            let mut asks = said("asks-r", "r", "x", false);
            asks["role"] = json!("user");
            asks["createdBy"] = json!("system");
            for (field, value) in more.as_object().expect("fields") {
                asks[field] = value.clone();
            }
            for (status, stands) in [("queued", follows), ("running", false)] {
                let mut story = Story::new(own());
                snapshot(&mut story, &[run("r", status)], &[asks.clone()], &[]);
                let strangers = story.strangers(Some(&other));
                assert_eq!(!strangers.is_empty(), stands, "{status}: {more}");
                assert!(
                    strangers
                        .iter()
                        .all(|s| s.names_none && s.stands == Stands::Waits)
                );
                assert_eq!(story.strangers(Some(&own())), [], "{status}: {more}");
            }
            // T3 Code says of a message that someone changed that it goes elsewhere.
            let mut story = Story::new(own());
            snapshot(&mut story, &[run("r", "queued")], &[asks.clone()], &[]);
            for field in [
                "followsThreadSelection",
                "delegatedCompletion",
                "notification",
            ] {
                asks[field] = Value::Null;
            }
            event(&mut story, "message.updated", asks);
            assert_eq!(story.strangers(Some(&other)), [], "{more}");
        }
    }

    /// Only what the owner wrote goes again, and only whole.
    #[test]
    fn what_cannot_go_again_as_it_was_does_not() {
        let file =
            json!({ "type": "file", "id": "f", "name": "n", "mimeType": "m", "sizeBytes": 1 });
        for (message, turn, goes) in [
            (json!({}), json!({}), true),
            (json!({ "attachments": [file] }), json!({}), false),
            (json!({ "createdBy": "agent" }), json!({}), false),
            (
                json!({}),
                json!({ "restartContinuationOfRunId": "r0" }),
                false,
            ),
        ] {
            let mut asks = said("asks-r", "r", "x", false);
            asks["role"] = json!("user");
            asks["createdBy"] = json!("user");
            let mut ended = run("r", "interrupted");
            ended["startedAt"] = Value::Null;
            for (record, more) in [(&mut asks, &message), (&mut ended, &turn)] {
                for (field, value) in more.as_object().expect("fields") {
                    record[field] = value.clone();
                }
            }
            let mut story = Story::new(own());
            snapshot(&mut story, &[ended], &[asks], &[]);
            let asked = story.asked(&RunId::new("r"));
            assert_eq!(asked.is_some(), goes, "{message} {turn}");
        }
    }

    /// A turn that is under way counts before one that ended later than it began.
    #[test]
    fn the_turn_under_way_is_the_latest() {
        let mut story = Story::new(own());
        let turns = [run("r1", "running"), run("r2", "completed")];
        snapshot(&mut story, &turns, &[], &[]);
        assert_eq!(story.latest().expect("one").id.as_str(), "r1");
    }

    /// Whose stop it was stands at the turn, in a snapshot and in what comes after.
    #[test]
    fn a_stop_is_ours_by_its_reason_alone() {
        let item = |reason: &str| {
            json!({
                "id": "s", "threadId": "t", "runId": "r", "status": "completed",
                "type": "run_interrupt_request", "message": reason
            })
        };
        let turn = RunId::new("r");
        for (reason, ours) in [(super::super::link::CUT, true), ("Stopped by user", false)] {
            let mut story = Story::new(own());
            sees(&mut story, event_of("turn-item.updated", item(reason)));
            assert_eq!(story.was_stopped(&turn), ours);
            let mut story = Story::new(own());
            sees(
                &mut story,
                json!({ "kind": "snapshot", "projection": {
                    "thread": Value::Null, "runs": [], "messages": [], "runtimeRequests": [],
                    "turnItems": [item(reason)]
                }}),
            );
            assert_eq!(story.was_stopped(&turn), ours);
        }
    }

    /// What is said in a turn that does not read is shown once that turn is known to be the bot's.
    #[test]
    fn a_message_waits_until_its_turn_is_known() {
        for (instance, shown) in [("own", 1), ("other", 0)] {
            let mut story = Story::new(own());
            sees(&mut story, event_of("run.updated", json!({ "id": "r" })));
            let message = said("m", "r", "x", false);
            assert_eq!(sees(&mut story, event_of("message.updated", message)), 0);
            let mut known = run("r", "running");
            known["providerInstanceId"] = json!(instance);
            assert_eq!(sees(&mut story, event_of("run.updated", known)), shown);
        }
    }

    #[test]
    fn a_turn_elsewhere_changes_nothing_of_what_the_bot_does() {
        let mut story = Story::new(own());
        snapshot(&mut story, &[run("r1", "completed")], &[], &[]);
        for status in ["queued", "running", "failed"] {
            let mut other = run("r2", status);
            other["providerInstanceId"] = json!("other");
            event(&mut story, "run.updated", other);
            assert_eq!(story.activity(), BotActivity::Idle, "{status}");
            // T3 Code is busy all the same.
            assert_eq!(story.is_at_work(), status == "running");
        }
        event(&mut story, "turn-item.updated", failure("r2", "it broke"));
        assert_eq!(story.notes(), []);
    }

    /// Feeds a stream item as the follower does. Gives back how many messages are to be shown.
    fn sees(story: &mut Story, value: Value) -> usize {
        let sight: Sight = serde_json::from_value(value).expect("a sight never fails");
        story.sees(&sight);
        let mut watch = TurnWatch::new(ThreadId::new("t"));
        let turns = sight.turns.as_ref().map(|item| watch.apply(item));
        let changes = turns.into_iter().flat_map(|t| t.expect("of the thread"));
        let shown = changes.map(|change| story.take(change).len()).sum();
        story.read();
        shown
    }

    fn event_of(kind: &str, payload: Value) -> Value {
        json!({ "kind": "event", "event": { "threadId": "t", "type": kind, "payload": payload } })
    }

    /// A record that cannot be read hides what the bot does unless it is of a turn that is over.
    #[test]
    fn what_cannot_be_read_blinds_while_it_can_matter() {
        let mut story = Story::new(own());
        snapshot(&mut story, &[run("r", "running")], &[], &[]);
        let broken = json!({ "id": "m", "runId": "r" });
        sees(&mut story, event_of("message.updated", broken));
        assert!(story.is_blind());
        sees(&mut story, event_of("run.updated", run("r", "completed")));
        assert!(!story.is_blind());
        assert_eq!(story.notes(), [Note::Missed]);

        let asks = |status: &str| json!({ "id": "q", "status": status });
        sees(
            &mut story,
            event_of("runtime-request.updated", asks("pending")),
        );
        assert!(story.is_blind());
        assert_eq!(story.unread_requests(), [("q".to_owned(), None)]);
        sees(
            &mut story,
            event_of("runtime-request.updated", asks("cancelled")),
        );
        assert!(!story.is_blind());

        sees(&mut story, event_of("run.updated", json!({ "id": "r2" })));
        assert!(story.is_blind());
        sees(&mut story, event_of("run.updated", run("r2", "running")));
        assert!(!story.is_blind());
    }

    /// A turn T3 Code goes on with after its own restart: the one that was cut is over, and the
    /// bot is at work.
    #[test]
    fn a_turn_that_goes_on_after_a_restart_keeps_the_bot_at_work() {
        let mut story = Story::new(own());
        snapshot(&mut story, &[run("r1", "running")], &[], &[]);
        let mut goes_on = run("r2", "running");
        goes_on["restartContinuationOfRunId"] = json!("r1");
        let runs = [run("r1", "interrupted"), goes_on];
        snapshot(&mut story, &runs, &[], &[]);
        assert_eq!(story.activity(), BotActivity::Working);
    }
}
