//! What T3 Code says of a bot's thread, reduced to what its owner is shown: what the bot does now,
//! and of each message whether it still grows, is whole, or was cut. It asks nothing and sends
//! nothing.

use std::collections::{HashMap, HashSet};

use client_contract::BotActivity;

use super::sight::{Kind, Record, Sight, Unread};
use crate::ids::{MessageId, RunId, RuntimeRequestId};
use crate::model::{Message, Role};
use crate::turn::{FailureClass, Run, RunStatus, TurnChange};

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
    /// A message that waited when T3 Code stopped is held until the owner's next one.
    Held,
    /// Something of a turn that is over could not be read, so the app does not have it.
    Missed,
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
    /// In the order T3 Code told them, which is that of the thread.
    turns: Vec<Turn>,
    at: HashMap<RunId, usize>,
    /// What the bot does while no turn is under way.
    rests: BotActivity,
    failures: HashMap<RunId, FailureClass>,
    /// The turns whose failure and whose hold were noted.
    noted: HashSet<RunId>,
    /// The requests whose answer may not have reached the bot, and their turns.
    unconfirmed: Vec<(RuntimeRequestId, Option<RunId>)>,
    unread: HashMap<Record, Unread>,
    /// The unread requests whose turn was stopped for them.
    settled: HashSet<String>,
    /// The unread records whose loss was noted.
    missed: HashSet<Record>,
    notes: Vec<Note>,
    /// The thread was deleted.
    gone: bool,
    /// Until the first snapshot was read whole, what it tells is old.
    begun: bool,
}

impl Story {
    pub fn new() -> Self {
        Self {
            turns: Vec::new(),
            at: HashMap::new(),
            rests: BotActivity::Idle,
            failures: HashMap::new(),
            noted: HashSet::new(),
            unconfirmed: Vec::new(),
            unread: HashMap::new(),
            settled: HashSet::new(),
            missed: HashSet::new(),
            notes: Vec::new(),
            gone: false,
            begun: false,
        }
    }

    /// The story of a thread that is not there: all that was open in it is cut.
    pub fn over() -> Self {
        Self {
            gone: true,
            ..Self::new()
        }
    }

    /// Takes one change, and gives back a message of the bot.
    pub fn take(&mut self, change: TurnChange) -> Option<Message> {
        match change {
            TurnChange::Run(run) => self.turn(run),
            TurnChange::Message(message) if message.role == Role::Assistant => {
                let turn = message.run_id.as_ref().and_then(|run| self.at.get(run));
                if let Some(turn) = turn.map(|at| &mut self.turns[*at]) {
                    if !turn.said.contains(&message.id) {
                        turn.said.push(message.id.clone());
                    }
                    if turn.said.last() == Some(&message.id) {
                        turn.streaming = message.streaming;
                    }
                }
                return Some(message);
            }
            TurnChange::Failure(failure) => {
                if let Some(run) = failure.run_id.clone() {
                    self.failures.insert(run, failure.class);
                }
            }
            TurnChange::AnswerUnconfirmed { request, run_id } => {
                if !self.unconfirmed.iter().any(|(known, _)| *known == request) {
                    self.unconfirmed.push((request, run_id));
                }
            }
            TurnChange::Message(_) | TurnChange::Tool(_) | TurnChange::Request(_) => {}
        }
        None
    }

    fn turn(&mut self, run: Run) {
        let ended = run.status.ended();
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
        if ended && news {
            self.rests = rest_after(&run.status, self.begun);
        }
    }

    /// Everything a stream item says was taken: what is left to note can be judged now.
    pub fn read(&mut self) {
        let latest = self.turns.iter().rposition(|turn| turn.run.status.ended());
        for (at, turn) in self.turns.iter().enumerate() {
            let run = &turn.run;
            if run.held && run.status == RunStatus::Queued && self.noted.insert(run.id.clone()) {
                self.notes.push(Note::Held);
            }
            if run.status != RunStatus::Failed || self.noted.contains(&run.id) {
                continue;
            }
            // Before the first snapshot, only the thread's latest word is still news.
            let old = !self.begun && Some(at) != latest;
            if old {
                self.noted.insert(run.id.clone());
            } else if let Some(class) = self.failures.remove(&run.id) {
                self.noted.insert(run.id.clone());
                self.notes.push(Note::Failed(class));
            }
        }
        let over: Vec<_> = self
            .unread
            .values()
            .filter(|unread| !self.blinds(unread) && !self.missed.contains(&unread.record))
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
        self.unread.values().any(|unread| self.blinds(unread))
    }

    fn blinds(&self, unread: &Unread) -> bool {
        let of = unread.run.as_ref().map(|run| {
            let known = self.at.get(&RunId::new(run.as_str()));
            known.is_some_and(|at| self.turns[*at].run.status.ended())
        });
        match unread.record.kind {
            Kind::Thread | Kind::Run => true,
            Kind::Request => {
                let settled = |id: &String| self.settled.contains(id);
                of != Some(true) && !unread.record.id.as_ref().is_some_and(settled)
            }
            // T3 Code names the turn of all the bot says and does in one.
            Kind::Message | Kind::Item => of == Some(false),
        }
    }

    /// The requests that wait and cannot be read, by T3 Code's ids. They cannot be refused either.
    pub fn unread_requests(&self) -> Vec<String> {
        let unread = self.unread.values().filter(|unread| self.blinds(unread));
        let requests = unread.filter(|unread| unread.record.kind == Kind::Request);
        requests.filter_map(|r| r.record.id.clone()).collect()
    }

    /// The turn of this request was stopped, so nothing waits for it any longer.
    pub fn settle(&mut self, request: &str) {
        self.settled.insert(request.to_owned());
    }

    /// The requests whose answer may not have reached the bot while its turn goes on. It may wait
    /// for one for ever.
    pub fn unconfirmed(&self) -> Vec<RuntimeRequestId> {
        let goes_on = |run: &Option<RunId>| match run {
            Some(run) => self
                .at
                .get(run)
                .is_some_and(|at| self.turns[*at].under_way()),
            None => self.is_at_work(),
        };
        let unconfirmed = self.unconfirmed.iter();
        let waiting = unconfirmed.filter(|(_, run)| goes_on(run));
        waiting.map(|(request, _)| request.clone()).collect()
    }

    /// The turns that did not end, with whether each began.
    pub fn open_turns(&self) -> impl Iterator<Item = (&Run, bool)> {
        let open = self.turns.iter().filter(|t| !t.run.status.ended());
        open.map(|turn| (&turn.run, turn.run.status != RunStatus::Queued))
    }

    /// The thread is gone: what was not whole in it never will be.
    pub fn end(&mut self) {
        self.gone = true;
    }

    pub fn notes(&mut self) -> Vec<Note> {
        std::mem::take(&mut self.notes)
    }

    /// What the bot does now. A message that waits its turn behind another changes nothing, and
    /// one that is held counts for nothing: nothing works on it.
    pub fn activity(&self) -> BotActivity {
        let at_work = |turn: &&Turn| {
            turn.works()
                && !matches!(
                    turn.run.status,
                    RunStatus::Preparing | RunStatus::Queued | RunStatus::Starting
                )
        };
        match self.turns.iter().rfind(at_work) {
            Some(turn) if turn.streaming => BotActivity::Writing,
            Some(_) => BotActivity::Working,
            None if self.turns.iter().any(Turn::works) => BotActivity::Thinking,
            None => self.rests.clone(),
        }
    }

    /// Whether a turn is under way.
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

/// What a bot does after a turn that ended so. A turn that ended before the connector began to
/// read is no news but for a failure, which stands until the bot does something else.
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
            "id": id, "threadId": "t", "userMessageId": format!("asks-{id}"), "status": status
        })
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
            let mut story = Story::new();
            snapshot(&mut story, &[], &[], &[]);
            assert_eq!(story.activity(), BotActivity::Idle);
            event(&mut story, "run.created", run("r", status));
            assert_eq!(story.activity(), activity, "{status}");
        }
    }

    #[test]
    fn a_bot_writes_while_the_last_message_of_its_turn_comes() {
        let mut story = Story::new();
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
        let mut story = Story::new();
        let runs = [run("r1", "running"), run("r2", "queued")];
        snapshot(&mut story, &runs, &[], &[]);
        assert_eq!(story.activity(), BotActivity::Working);
        event(&mut story, "run.updated", run("r1", "completed"));
        assert_eq!(story.activity(), BotActivity::Thinking);
    }

    #[test]
    fn a_held_message_is_noted_once_and_the_bot_is_free() {
        let mut story = Story::new();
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
        let mut story = Story::new();
        let runs = [run("r1", "failed"), run("r2", "failed")];
        snapshot(&mut story, &runs, &[], &why);
        assert_eq!(story.activity(), BotActivity::Error);
        let notes = story.notes();
        assert_eq!(notes, [Note::Failed(FailureClass::UsageLimit)]);

        let mut story = Story::new();
        let runs = [run("r1", "failed"), run("r2", "completed")];
        snapshot(&mut story, &runs, &[], &[failure("r1", "first")]);
        assert_eq!(story.activity(), BotActivity::Idle);
        assert_eq!(story.notes(), []);
    }

    /// The failure comes before or after the turn's end, and again with every snapshot.
    #[test]
    fn a_failure_is_noted_once_and_without_a_word_of_t3_codes() {
        for why_first in [true, false] {
            let mut story = Story::new();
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
        let mut story = Story::new();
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
        let mut story = Story::new();
        snapshot(&mut story, &[run("r", "running")], &[], &[]);
        event(&mut story, "message.updated", said("m1", "r", "a", false));
        event(&mut story, "message.updated", said("m2", "r", "b", true));
        story.end();
        assert!(!story.is_at_work());
        assert_eq!(fate(&story, "m1", "r", false), Fate::Whole);
        assert_eq!(fate(&story, "m2", "r", true), Fate::Cut);
        assert_eq!(fate(&Story::over(), "m2", "r", true), Fate::Cut);
    }

    /// The mark stays in the thread for ever, and says something only of a turn that goes on.
    #[test]
    fn an_answer_that_may_not_have_arrived_counts_while_its_turn_goes_on() {
        let mut lost = failure("r1", "");
        lost["id"] = json!("turn-item:runtime-request-delivery-failure:q");
        let mut story = Story::new();
        let runs = [run("r1", "running")];
        snapshot(&mut story, &runs, &[], std::slice::from_ref(&lost));
        assert_eq!(story.unconfirmed(), [RuntimeRequestId::new("q")]);
        let runs = [run("r1", "completed"), run("r2", "running")];
        snapshot(&mut story, &runs, &[], &[lost]);
        assert_eq!(story.unconfirmed(), []);
    }

    /// A record that cannot be read hides what the bot does unless it is of a turn that is over.
    #[test]
    fn what_cannot_be_read_blinds_while_it_can_matter() {
        let sees = |story: &mut Story, value: Value| {
            let sight: Sight = serde_json::from_value(value).expect("a sight never fails");
            story.sees(&sight);
            let mut watch = TurnWatch::new(ThreadId::new("t"));
            let turns = sight.turns.as_ref().map(|item| watch.apply(item));
            for change in turns.into_iter().flat_map(|t| t.expect("of the thread")) {
                story.take(change);
            }
            story.read();
        };
        let event = |kind: &str, payload: Value| json!({ "kind": "event", "event": { "threadId": "t", "type": kind, "payload": payload } });
        let mut story = Story::new();
        snapshot(&mut story, &[run("r", "running")], &[], &[]);
        let broken = json!({ "id": "m", "runId": "r" });
        sees(&mut story, event("message.updated", broken));
        assert!(story.is_blind());
        sees(&mut story, event("run.updated", run("r", "completed")));
        assert!(!story.is_blind());
        assert_eq!(story.notes(), [Note::Missed]);

        let asks = |status: &str| json!({ "id": "q", "status": status });
        sees(
            &mut story,
            event("runtime-request.updated", asks("pending")),
        );
        assert!(story.is_blind());
        assert_eq!(story.unread_requests(), ["q"]);
        sees(
            &mut story,
            event("runtime-request.updated", asks("cancelled")),
        );
        assert!(!story.is_blind());

        sees(&mut story, event("run.updated", json!({ "id": "r2" })));
        assert!(story.is_blind());
        sees(&mut story, event("run.updated", run("r2", "running")));
        assert!(!story.is_blind());
    }

    /// A turn T3 Code goes on with after its own restart: the one that was cut is over, and the
    /// bot is at work.
    #[test]
    fn a_turn_that_goes_on_after_a_restart_keeps_the_bot_at_work() {
        let mut story = Story::new();
        snapshot(&mut story, &[run("r1", "running")], &[], &[]);
        let mut goes_on = run("r2", "running");
        goes_on["restartContinuationOfRunId"] = json!("r1");
        let runs = [run("r1", "interrupted"), goes_on];
        snapshot(&mut story, &runs, &[], &[]);
        assert_eq!(story.activity(), BotActivity::Working);
    }
}
