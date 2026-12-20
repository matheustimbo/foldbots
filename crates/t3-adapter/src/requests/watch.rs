//! Requests as they arrive and go away on the thread stream.

use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::{PendingRequest, RequestRecord, RequestStatus, TurnItem, pending};
use crate::ids::{RuntimeRequestId, ThreadId};

/// One item of `orchestration.subscribeThread`, read only for the requests it carries. Feed each
/// one to a [`RequestWatch`].
#[derive(Clone, Debug)]
pub struct RequestStreamItem(Part);

#[derive(Clone, Debug)]
enum Part {
    Snapshot {
        records: Vec<RequestRecord>,
        items: Vec<TurnItem>,
    },
    Record(RequestRecord),
    Item(TurnItem),
    Other,
}

impl<'de> Deserialize<'de> for RequestStreamItem {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Projection {
            runtime_requests: Vec<RequestRecord>,
            turn_items: Vec<TurnItem>,
        }
        #[derive(Deserialize)]
        struct Event {
            #[serde(rename = "type")]
            kind: String,
            #[serde(default)]
            payload: Value,
        }
        #[derive(Deserialize)]
        #[serde(tag = "kind", rename_all = "camelCase")]
        enum Raw {
            Snapshot {
                projection: Projection,
            },
            Event {
                event: Event,
            },
            #[serde(other)]
            Other,
        }
        let part = match Raw::deserialize(deserializer)? {
            Raw::Snapshot { projection } => Part::Snapshot {
                records: projection.runtime_requests,
                items: projection.turn_items,
            },
            Raw::Event { event } => match event.kind.as_str() {
                "runtime-request.updated" => serde_json::from_value(event.payload)
                    .map(Part::Record)
                    .map_err(serde::de::Error::custom)?,
                "turn-item.updated" => serde_json::from_value(event.payload)
                    .map(Part::Item)
                    .map_err(serde::de::Error::custom)?,
                _ => Part::Other,
            },
            Raw::Other => Part::Other,
        };
        Ok(Self(part))
    }
}

/// What changed for the requests of a thread.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(
    clippy::large_enum_variant,
    reason = "a change is made once per stream item and read at once"
)]
pub enum RequestChange {
    /// The request waits for an answer. It comes again for the same request when more of it is
    /// known, such as what it asks once its turn item arrives.
    Raised(PendingRequest),
    /// The request no longer waits: it was answered, by any client, or it ended. `status` is
    /// `None` when T3 Code no longer lists the request at all.
    Ended {
        id: RuntimeRequestId,
        status: Option<RequestStatus>,
    },
}

/// Follows the requests of one thread through its stream, from [`crate::rpc::SubscribeRequests`].
/// It keeps every request record and every request's turn item it has seen.
#[derive(Clone, Debug)]
pub struct RequestWatch {
    thread_id: ThreadId,
    records: Vec<RequestRecord>,
    items: Vec<TurnItem>,
    waiting: Vec<PendingRequest>,
}

impl RequestWatch {
    pub fn new(thread_id: ThreadId) -> Self {
        Self {
            thread_id,
            records: Vec::new(),
            items: Vec::new(),
            waiting: Vec::new(),
        }
    }

    /// Takes one stream item and says what changed.
    pub fn apply(&mut self, item: &RequestStreamItem) -> Vec<RequestChange> {
        match &item.0 {
            Part::Snapshot { records, items } => {
                self.records.clone_from(records);
                self.items = items
                    .iter()
                    .filter(|item| item.request_id().is_some())
                    .cloned()
                    .collect();
            }
            Part::Record(record) => {
                match self.records.iter_mut().find(|known| known.id == record.id) {
                    Some(known) => *known = record.clone(),
                    None => self.records.push(record.clone()),
                }
            }
            Part::Item(item) => {
                let Some(request) = item.request_id() else {
                    return Vec::new();
                };
                match self
                    .items
                    .iter_mut()
                    .find(|known| known.request_id() == Some(request))
                {
                    Some(known) => *known = item.clone(),
                    None => self.items.push(item.clone()),
                }
            }
            Part::Other => return Vec::new(),
        }
        let now = pending(&self.thread_id, &self.records, &self.items);
        let ended = self
            .waiting
            .iter()
            .filter(|before| !now.iter().any(|request| request.id == before.id))
            .map(|before| RequestChange::Ended {
                id: before.id.clone(),
                status: self
                    .records
                    .iter()
                    .find(|record| record.id == before.id)
                    .map(|record| record.status.clone()),
            });
        let raised = now
            .iter()
            .filter(|request| !self.waiting.contains(request))
            .cloned()
            .map(RequestChange::Raised);
        let changes = ended.chain(raised).collect();
        self.waiting = now;
        changes
    }

    /// The requests that wait now.
    pub fn pending(&self) -> &[PendingRequest] {
        &self.waiting
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::requests::tests::{REQUEST, THREAD, approval_item, question_item, record};
    use crate::requests::{Ask, ResponseCapability};
    use serde_json::json;

    fn item(value: Value) -> RequestStreamItem {
        serde_json::from_value(value).expect("stream item decodes")
    }

    fn snapshot(records: Vec<Value>, items: Vec<Value>) -> RequestStreamItem {
        item(json!({
            "kind": "snapshot",
            "snapshotSequence": 3,
            "projection": {
                "thread": { "id": THREAD, "title": "Lab thread" },
                "messages": [],
                "runtimeRequests": records,
                "turnItems": items
            }
        }))
    }

    fn event(kind: &str, payload: Value) -> RequestStreamItem {
        item(json!({
            "kind": "event",
            "sequence": 7,
            "event": { "id": "e", "threadId": THREAD, "type": kind, "payload": payload }
        }))
    }

    fn watch() -> RequestWatch {
        RequestWatch::new(ThreadId::new(THREAD))
    }

    fn raised(change: &RequestChange) -> &PendingRequest {
        match change {
            RequestChange::Raised(request) => request,
            other => panic!("expected Raised, got {other:?}"),
        }
    }

    #[test]
    fn a_snapshot_raises_each_request_that_waits() {
        let mut watch = watch();
        let changes = watch.apply(&snapshot(
            vec![
                record(REQUEST, "command", "pending"),
                record("r-old", "command", "resolved"),
            ],
            vec![approval_item(REQUEST), approval_item("r-old")],
        ));
        let [change] = changes.as_slice() else {
            panic!("one change: {changes:?}");
        };
        let request = raised(change);
        assert_eq!(request.id.as_str(), REQUEST);
        assert_eq!(request.thread_id.as_str(), THREAD);
        assert!(matches!(request.ask, Ask::Approval(_)));
        assert_eq!(watch.pending(), std::slice::from_ref(request));
    }

    #[test]
    fn a_request_is_raised_when_it_arrives_and_ends_when_answered() {
        let mut watch = watch();
        assert_eq!(watch.apply(&snapshot(vec![], vec![])), []);
        assert_eq!(
            watch.apply(&event("turn-item.updated", question_item(REQUEST))),
            []
        );
        let changes = watch.apply(&event(
            "runtime-request.updated",
            record(REQUEST, "user_input", "pending"),
        ));
        let [change] = changes.as_slice() else {
            panic!("one change: {changes:?}");
        };
        assert!(matches!(&raised(change).ask, Ask::Questions(q) if q.len() == 1));
        assert_eq!(
            raised(change).response_capability,
            ResponseCapability::Live {
                supports_feedback: false
            }
        );

        assert_eq!(
            watch.apply(&event(
                "runtime-request.updated",
                record(REQUEST, "user_input", "resolved"),
            )),
            [RequestChange::Ended {
                id: RuntimeRequestId::new(REQUEST),
                status: Some(RequestStatus::Resolved),
            }]
        );
        assert_eq!(watch.pending(), []);
        let mut done = question_item(REQUEST);
        done["status"] = json!("completed");
        assert_eq!(watch.apply(&event("turn-item.updated", done)), []);
    }

    #[test]
    fn a_request_whose_item_comes_later_is_raised_again_with_what_it_asks() {
        let mut watch = watch();
        watch.apply(&snapshot(vec![], vec![]));
        let first = watch.apply(&event(
            "runtime-request.updated",
            record(REQUEST, "command", "pending"),
        ));
        assert_eq!(first.len(), 1);
        assert_eq!(raised(&first[0]).ask, Ask::Unread);
        let second = watch.apply(&event("turn-item.updated", approval_item(REQUEST)));
        assert_eq!(second.len(), 1);
        assert!(matches!(raised(&second[0]).ask, Ask::Approval(_)));
    }

    #[test]
    fn an_update_that_changes_nothing_raises_nothing() {
        let mut watch = watch();
        watch.apply(&snapshot(
            vec![record(REQUEST, "command", "pending")],
            vec![approval_item(REQUEST)],
        ));
        assert_eq!(
            watch.apply(&event(
                "runtime-request.updated",
                record(REQUEST, "command", "pending"),
            )),
            []
        );
    }

    #[test]
    fn a_request_a_new_snapshot_no_longer_lists_ends_without_a_status() {
        let mut watch = watch();
        watch.apply(&snapshot(
            vec![record(REQUEST, "command", "pending")],
            vec![approval_item(REQUEST)],
        ));
        assert_eq!(
            watch.apply(&snapshot(vec![], vec![])),
            [RequestChange::Ended {
                id: RuntimeRequestId::new(REQUEST),
                status: None,
            }]
        );
    }

    #[test]
    fn other_stream_items_change_nothing() {
        let mut watch = watch();
        watch.apply(&snapshot(
            vec![record(REQUEST, "command", "pending")],
            vec![approval_item(REQUEST)],
        ));
        for other in [
            item(json!({ "kind": "synchronized" })),
            item(json!({ "kind": "textDelta", "itemId": "x", "delta": "hi" })),
            event("message.updated", json!({ "id": "m", "text": "hi" })),
            event(
                "turn-item.updated",
                json!({ "type": "assistant_message", "id": "i" }),
            ),
        ] {
            assert_eq!(watch.apply(&other), [], "{other:?}");
        }
        assert_eq!(watch.pending().len(), 1);
    }

    #[test]
    fn a_snapshot_without_runtime_requests_fails_to_decode() {
        let decoded = serde_json::from_value::<RequestStreamItem>(json!({
            "kind": "snapshot",
            "snapshotSequence": 3,
            "projection": { "thread": { "id": THREAD }, "turnItems": [] }
        }));
        assert!(decoded.is_err());
    }
}
