//! What T3 Code says of a bot's thread, reduced to what its owner is shown: what the bot does now,
//! and of each message whether it still grows, is whole, or was cut. It asks nothing and sends
//! nothing.

use std::collections::{HashMap, HashSet};

use client_contract::BotActivity;

use crate::ids::{MessageId, RunId};
use crate::model::{Message, Role};
use crate::requests::FreeText;
use crate::turn::{Failure, FailureClass, Run, RunStatus, TurnChange};

/// How a message of the bot stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fate {
    Growing,
    Whole,
    /// Its turn ended before it was whole.
    Cut,
}

/// Why a turn failed, for the terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Why {
    pub class: FailureClass,
    pub message: FreeText,
    /// What the owner wrote to begin the turn, which the terminal must not show.
    pub asked: Option<String>,
}

/// Something of the thread that the app has no place for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Note {
    Failed(Why),
    /// A message that waited when T3 Code stopped is held until the owner's next one.
    Held,
    /// T3 Code took an answer and could not confirm that the bot got it.
    AnswerUnconfirmed,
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
}

#[derive(Debug)]
pub(super) struct Story {
    /// In the order T3 Code told them, which is that of the thread.
    turns: Vec<Turn>,
    at: HashMap<RunId, usize>,
    /// What the bot does while no turn is under way.
    rests: BotActivity,
    failures: HashMap<RunId, Failure>,
    /// The turns whose failure and whose hold were noted.
    noted: HashSet<RunId>,
    /// What the owner wrote to begin the turns that did not end.
    asked: HashMap<MessageId, String>,
    notes: Vec<Note>,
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
            asked: HashMap::new(),
            notes: Vec::new(),
            begun: false,
        }
    }

    /// Takes one change, and gives back a message of the bot.
    pub fn take(&mut self, change: TurnChange) -> Option<Message> {
        match change {
            TurnChange::Run(run) => self.turn(run),
            TurnChange::Message(message) => match message.role {
                Role::Assistant => {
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
                Role::User => {
                    self.asked.insert(message.id, message.text);
                }
                _ => {}
            },
            TurnChange::Failure(failure) => {
                if let Some(run) = failure.run_id.clone() {
                    self.failures.insert(run, failure);
                }
            }
            TurnChange::AnswerUnconfirmed(_) if self.begun => {
                self.notes.push(Note::AnswerUnconfirmed);
            }
            TurnChange::AnswerUnconfirmed(_) | TurnChange::Tool(_) | TurnChange::Request(_) => {}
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
            } else if let Some(failure) = self.failures.remove(&run.id) {
                self.noted.insert(run.id.clone());
                self.notes.push(Note::Failed(Why {
                    class: failure.class,
                    message: failure.message,
                    asked: self.asked.get(&run.message_id).cloned(),
                }));
            }
        }
        self.begun = true;
        let over = |message: &MessageId| {
            let mut turns = self.turns.iter();
            turns.any(|t| t.run.message_id == *message && t.run.status.ended())
        };
        let done: Vec<_> = self.asked.keys().filter(|m| over(m)).cloned().collect();
        for message in done {
            self.asked.remove(&message);
        }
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
        let under_way = |turn: &Turn| turn.works() && turn.run.status != RunStatus::Queued;
        self.turns.iter().any(under_way)
    }

    /// How the message stands. T3 Code says that a text no longer comes also when it was cut, so
    /// only the turn's end tells, or another message of the same turn after it: the bot does not
    /// begin one before it ended the one before.
    pub fn fate(&self, message: &MessageId, run: Option<&RunId>, streaming: bool) -> Fate {
        let Some(turn) = run
            .and_then(|run| self.at.get(run))
            .map(|at| &self.turns[*at])
        else {
            return if streaming {
                Fate::Growing
            } else {
                Fate::Whole
            };
        };
        let followed = turn.said.last().is_some_and(|last| last != message);
        match &turn.run.status {
            _ if followed && !streaming => Fate::Whole,
            RunStatus::Completed => Fate::Whole,
            status if status.ended() => Fate::Cut,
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

    fn asks(run: &str, text: &str) -> Value {
        json!({
            "id": format!("asks-{run}"), "threadId": "t", "runId": run, "role": "user",
            "text": text, "createdBy": "user", "creationSource": "web", "attachments": [],
            "streaming": false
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
        let why = [failure("r1", "first"), failure("r2", "second")];
        let mut story = Story::new();
        let runs = [run("r1", "failed"), run("r2", "failed")];
        snapshot(&mut story, &runs, &[], &why);
        assert_eq!(story.activity(), BotActivity::Error);
        let notes = story.notes();
        let [Note::Failed(why)] = &notes[..] else {
            panic!("{} notes", notes.len());
        };
        assert_eq!(why.message.as_str(), "second");

        let mut story = Story::new();
        let runs = [run("r1", "failed"), run("r2", "completed")];
        snapshot(&mut story, &runs, &[], &[failure("r1", "first")]);
        assert_eq!(story.activity(), BotActivity::Idle);
        assert_eq!(story.notes(), []);
    }

    /// The failure comes before or after the turn's end, and again with every snapshot.
    #[test]
    fn a_failure_is_noted_once_with_what_the_owner_had_asked() {
        for why_first in [true, false] {
            let mut story = Story::new();
            let messages = [asks("r", "my words")];
            snapshot(&mut story, &[run("r", "running")], &messages, &[]);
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
            snapshot(&mut story, &runs, &messages, &[failure("r", "it broke")]);
            let notes = story.notes();
            let [Note::Failed(why)] = &notes[..] else {
                panic!("{} notes", notes.len());
            };
            assert_eq!(why.message.as_str(), "it broke");
            assert_eq!(why.asked.is_some(), why_first);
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
