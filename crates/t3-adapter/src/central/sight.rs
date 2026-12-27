//! The thread's stream, read record by record: one that this program cannot read hides nothing of
//! the others.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

use super::link::CUT;
use crate::ids::{ProviderInstanceId, RunId, ThreadId};
use crate::model::ThreadSummary;
use crate::rpc::StreamRpc;
use crate::turn::{Run, RunStatus, TurnStreamItem};

/// The thread stream, as [`SubscribeTurns`](crate::rpc::SubscribeTurns) opens it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SubscribeSight {
    pub thread_id: ThreadId,
}

impl StreamRpc for SubscribeSight {
    const TAG: &'static str = "orchestration.subscribeThread";
    type Item = Sight;
}

/// What a record is of, in T3 Code's lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    Thread,
    Run,
    Message,
    Request,
    Item,
}

impl Kind {
    /// The kind of the record an event of this type carries, for those this program reads.
    fn of_event(event: &str) -> Option<Self> {
        match event {
            "run.created" | "run.updated" => Some(Self::Run),
            "message.updated" => Some(Self::Message),
            "runtime-request.updated" => Some(Self::Request),
            "turn-item.updated" => Some(Self::Item),
            _ => None,
        }
    }
}

/// The name of a record, which `Debug` and the terminal never show.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Record {
    pub kind: Kind,
    pub id: Option<String>,
}

/// A record this program cannot read, and the turn it says it is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Unread {
    pub record: Record,
    pub run: Option<String>,
    /// It says itself that it no longer waits for anything.
    pub over: bool,
    /// What a turn still says of itself.
    pub told: Option<Told>,
}

/// Where a turn runs and how it stands. Of one that cannot be read, what does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Told {
    pub instance: Option<ProviderInstanceId>,
    pub status: Option<RunStatus>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
}

impl Told {
    pub fn of(run: &Run) -> Self {
        Self {
            instance: run.instance.clone(),
            status: Some(run.status.clone()),
            started_at: run.started_at.clone(),
            completed_at: run.completed_at.clone(),
        }
    }

    fn read(record: &Value) -> Self {
        Self {
            instance: text(&record["providerInstanceId"]).map(ProviderInstanceId::new),
            status: RunStatus::deserialize(&record["status"]).ok(),
            started_at: text(&record["startedAt"]),
            completed_at: text(&record["completedAt"]),
        }
    }

    /// The same turn, told of once more. What cannot be read now is as it was.
    pub fn or(self, was: Self) -> Self {
        Self {
            instance: self.instance.or(was.instance),
            status: self.status.or(was.status),
            started_at: self.started_at.or(was.started_at),
            completed_at: self.completed_at.or(was.completed_at),
        }
    }

    pub fn ended(&self) -> bool {
        self.status.as_ref().is_some_and(RunStatus::ended)
    }
}

/// One item of the stream.
#[derive(Debug)]
pub(super) struct Sight {
    /// Whether it tells the whole thread anew.
    pub snapshot: bool,
    /// What could be read. `None` when nothing could.
    pub turns: Option<TurnStreamItem>,
    pub thread: Option<ThreadSummary>,
    /// The records that were read, of an event.
    pub read: Option<Record>,
    pub unread: Vec<Unread>,
    /// The turns somebody had T3 Code end, each with whether it was this program, for the turn's mode.
    pub stopped: Vec<(RunId, bool)>,
}

/// The turn this item says somebody ended, and whether that was this program for its mode.
fn stopped(item: &Value) -> Option<(RunId, bool)> {
    if item["type"] != "run_interrupt_request" {
        return None;
    }
    let ours = item["message"] == CUT;
    Some((RunId::new(item["runId"].as_str()?), ours))
}

const LISTS: [(&str, Kind); 4] = [
    ("runs", Kind::Run),
    ("messages", Kind::Message),
    ("runtimeRequests", Kind::Request),
    ("turnItems", Kind::Item),
];

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn unread(kind: Kind, record: &Value) -> Unread {
    let id = &record["id"];
    let ended = ["resolved", "expired", "cancelled"];
    Unread {
        record: Record { kind, id: text(id) },
        run: match kind {
            Kind::Run => text(id),
            _ => text(&record["runId"]),
        },
        over: kind == Kind::Request
            && record["status"]
                .as_str()
                .is_some_and(|s| ended.contains(&s)),
        told: (kind == Kind::Run).then(|| Told::read(record)),
    }
}

fn turns(value: &Value) -> Option<TurnStreamItem> {
    TurnStreamItem::deserialize(value).ok()
}

/// The snapshot with only the records that can be read, and the others.
fn sift(value: &Value) -> (Option<TurnStreamItem>, Vec<Unread>) {
    let thread = &value["projection"]["thread"];
    let with = |lists: &serde_json::Map<String, Value>| {
        let mut projection = lists.clone();
        projection.insert("thread".into(), thread.clone());
        json!({ "kind": "snapshot", "projection": projection })
    };
    let empty: serde_json::Map<String, Value> = LISTS
        .iter()
        .map(|(list, _)| ((*list).to_owned(), json!([])))
        .collect();
    let mut kept = empty.clone();
    let mut dropped = Vec::new();
    for (list, kind) in LISTS {
        let Some(records) = value["projection"][list].as_array() else {
            return (None, dropped);
        };
        let reads = |record: &Value| {
            let mut one = empty.clone();
            one[list] = json!([record]);
            turns(&with(&one)).is_some()
        };
        let (good, bad): (Vec<_>, Vec<_>) = records.iter().partition(|record| reads(record));
        kept[list] = good.into_iter().cloned().collect();
        dropped.extend(bad.into_iter().map(|record| unread(kind, record)));
    }
    (turns(&with(&kept)), dropped)
}

impl<'de> Deserialize<'de> for Sight {
    /// It never fails over what a record holds: that is in [`Sight::unread`].
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let snapshot = value["kind"] == "snapshot";
        let event = value["event"]["type"].as_str().unwrap_or_default();
        let payload = &value["event"]["payload"];
        let summary = if snapshot {
            Some(&value["projection"]["thread"])
        } else {
            // Not every event of a thread carries the thread.
            (event.starts_with("thread.") && payload["runtimeMode"].is_string()).then_some(payload)
        };
        let thread = summary.map(|thread| ThreadSummary::deserialize(thread).ok());
        let mut hidden = Vec::new();
        if thread.as_ref().is_some_and(Option::is_none) {
            hidden.push(Unread {
                record: Record {
                    kind: Kind::Thread,
                    id: None,
                },
                run: None,
                over: false,
                told: None,
            });
        }
        let kind = Kind::of_event(event);
        let items = if snapshot {
            value["projection"]["turnItems"]
                .as_array()
                .map(Vec::as_slice)
        } else {
            (kind == Some(Kind::Item)).then_some(std::slice::from_ref(payload))
        };
        let stopped = items
            .unwrap_or_default()
            .iter()
            .filter_map(stopped)
            .collect();
        let mut read = None;
        let mut told = turns(&value);
        if told.is_some() {
            read = kind.map(|kind| unread(kind, payload).record);
        } else if snapshot {
            let (kept, dropped) = sift(&value);
            told = kept;
            hidden.extend(dropped);
        } else if let Some(kind) = kind {
            hidden.push(unread(kind, payload));
        }
        let thread = thread.flatten();
        if thread.is_some() && !snapshot {
            read = Some(Record {
                kind: Kind::Thread,
                id: None,
            });
        }
        Ok(Self {
            snapshot,
            turns: told,
            thread,
            read,
            unread: hidden,
            stopped,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::turn::{TurnChange, TurnWatch};

    fn sight(value: Value) -> Sight {
        serde_json::from_value(value).expect("a sight never fails")
    }

    fn run(id: &str) -> Value {
        json!({ "id": id, "threadId": "t", "userMessageId": "m", "status": "running" })
    }

    fn thread() -> Value {
        json!({
            "id": "t", "projectId": "p", "title": "T", "runtimeMode": "full-access",
            "modelSelection": { "instanceId": "i", "model": "m" }, "archivedAt": null,
            "settledAt": null, "updatedAt": "2026-12-22T00:00:00.000Z"
        })
    }

    #[test]
    fn one_record_that_does_not_read_hides_no_other() {
        let mut request = json!({ "id": "q", "status": "pending", "kind": 5 });
        let seen = sight(json!({ "kind": "snapshot", "projection": {
            "thread": thread(), "runs": [run("r1"), { "id": "r2" }],
            "messages": [{ "id": "m", "runId": "r1" }],
            "runtimeRequests": [request.clone()], "turnItems": []
        }}));
        let turns = seen.turns.expect("the rest reads");
        let changes = TurnWatch::new(ThreadId::new("t")).apply(&turns);
        let [TurnChange::Run(read)] = &changes.expect("of the thread")[..] else {
            panic!("another thing was read")
        };
        assert_eq!(read.id.as_str(), "r1");
        assert_eq!(seen.thread.expect("a thread").title, "T");
        let of = |kind, id: &str, run: Option<&str>| Unread {
            record: Record {
                kind,
                id: Some(id.into()),
            },
            run: run.map(str::to_owned),
            over: false,
            told: (kind == Kind::Run).then(Told::default),
        };
        let hidden = [
            of(Kind::Run, "r2", Some("r2")),
            of(Kind::Message, "m", Some("r1")),
            of(Kind::Request, "q", None),
        ];
        assert_eq!(seen.unread, hidden);

        // An event tells of one record, and of one that ended nothing is missed.
        request["status"] = json!("resolved");
        let seen = sight(json!({ "kind": "event", "event": {
            "threadId": "t", "type": "runtime-request.updated", "payload": request
        }}));
        assert!(seen.unread[0].over);
    }

    #[test]
    fn a_thread_that_does_not_read_is_no_silence() {
        let mut broken = thread();
        broken["modelSelection"] = Value::Null;
        for (payload, unread) in [(thread(), 0), (broken, 1)] {
            let seen = sight(json!({ "kind": "event", "event": {
                "threadId": "t", "type": "thread.model-selection-updated", "payload": payload
            }}));
            assert_eq!(seen.unread.len(), unread);
            assert_eq!(seen.thread.is_some(), unread == 0);
        }
        // This one carries no thread.
        let visit = json!({ "kind": "event", "event": {
            "threadId": "t", "type": "thread.visit-recorded", "payload": { "at": "now" }
        }});
        assert!(sight(visit).unread.is_empty());
    }
}
