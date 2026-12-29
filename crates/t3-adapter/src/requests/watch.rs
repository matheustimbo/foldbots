//! Requests as they arrive and go away on the thread stream.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::{
    CreatedAt, EndedRequest, GivenAnswer, PendingRequest, RequestRecord, RequestStatus,
    ResponseCapability, TurnItem, one_per_id, pending,
};
use crate::ids::{RunId, RuntimeRequestId, ThreadId};

/// One item of `orchestration.subscribeThread`, read only for the requests it carries. Feed each
/// one to a [`RequestWatch`].
///
/// A snapshot, or an event about a request or a turn item, that does not decode fails to decode
/// as a whole: the subscription yields the error for it and goes on. An event of any other type
/// decodes, keeps the thread it names, and changes nothing.
#[derive(Clone, Debug)]
pub struct RequestStreamItem(Part);

#[derive(Clone, Debug)]
enum Part {
    Snapshot {
        thread_id: ThreadId,
        records: Vec<RequestRecord>,
        items: Vec<TurnItem>,
    },
    Record {
        thread_id: ThreadId,
        record: RequestRecord,
    },
    Item {
        thread_id: ThreadId,
        item: TurnItem,
    },
    /// Anything else, with the thread its event names, if it is an event that names one.
    Other {
        thread_id: Option<ThreadId>,
    },
}

impl<'de> Deserialize<'de> for RequestStreamItem {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Thread {
            id: ThreadId,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Projection {
            thread: Thread,
            runtime_requests: Vec<RequestRecord>,
            turn_items: Vec<TurnItem>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Event {
            #[serde(rename = "type")]
            kind: String,
            #[serde(default)]
            thread_id: Option<ThreadId>,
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
        fn thread<E: serde::de::Error>(event: &Event) -> Result<ThreadId, E> {
            event
                .thread_id
                .clone()
                .ok_or_else(|| E::missing_field("threadId"))
        }
        let part = match Raw::deserialize(deserializer)? {
            Raw::Snapshot { projection } => Part::Snapshot {
                thread_id: projection.thread.id,
                records: projection.runtime_requests,
                items: projection.turn_items,
            },
            Raw::Event { event } => match event.kind.as_str() {
                "runtime-request.updated" => Part::Record {
                    thread_id: thread(&event)?,
                    record: serde_json::from_value(event.payload)
                        .map_err(serde::de::Error::custom)?,
                },
                "turn-item.updated" => Part::Item {
                    thread_id: thread(&event)?,
                    item: serde_json::from_value(event.payload)
                        .map_err(serde::de::Error::custom)?,
                },
                _ => Part::Other {
                    thread_id: event.thread_id,
                },
            },
            Raw::Other => Part::Other { thread_id: None },
        };
        Ok(Self(part))
    }
}

impl RequestStreamItem {
    /// The requests this item tells as ended. A new watch says nothing of those in a snapshot.
    pub(crate) fn ended(&self) -> impl Iterator<Item = EndedRequest> {
        let records = match &self.0 {
            Part::Snapshot { records, .. } => &records[..],
            Part::Record { record, .. } => std::slice::from_ref(record),
            _ => &[],
        };
        records.iter().filter_map(RequestRecord::ended)
    }

    /// The requests this item tells of that no turn waits for, ended ones too, and when each was asked.
    pub(crate) fn asides(&self) -> impl Iterator<Item = (&RuntimeRequestId, &CreatedAt)> {
        let records = match &self.0 {
            Part::Snapshot { records, .. } => &records[..],
            Part::Record { record, .. } => std::slice::from_ref(record),
            _ => &[],
        };
        let aside =
            |record: &&RequestRecord| record.response_capability == ResponseCapability::Message;
        let told = records.iter().filter(aside);
        told.map(|record| (&record.id, &record.created_at))
    }

    /// The turns of the requests this item tells of, ended ones too.
    pub(crate) fn asked_in(&self) -> impl Iterator<Item = (&RuntimeRequestId, &RunId)> {
        let items = match &self.0 {
            Part::Snapshot { items, .. } => &items[..],
            Part::Item { item, .. } => std::slice::from_ref(item),
            _ => &[],
        };
        items.iter().filter_map(TurnItem::asked_in)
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
        /// The answer it got, when it ended by one and T3 Code says which.
        answer: Option<GivenAnswer>,
    },
}

/// A stream item the watch refuses. The watch is left as it was.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RequestWatchError {
    /// The item is about another thread than the one the watch follows.
    #[error("the stream item is about thread {sent}, not the watched thread {watched}")]
    OtherThread { watched: ThreadId, sent: ThreadId },
}

/// Follows the requests of one thread through its stream, from [`crate::rpc::SubscribeRequests`].
///
/// It keeps only what it needs to say what waits: the records of pending requests, their turn
/// items, and turn items still open whose record has not arrived yet. What has ended is dropped,
/// so a watch can stay open for as long as the thread lives.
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

    /// Takes one stream item and says what changed. An item about another thread is refused
    /// and changes nothing: a snapshot of another thread, an event that names another thread, of
    /// any type, and a turn item that names another thread as its own, in an event or in a
    /// snapshot.
    ///
    /// A snapshot replaces what the watch knows, except that a request the snapshot still lists
    /// as pending keeps the turn items the watch already has for it: a snapshot after a
    /// reconnect can leave an older item out.
    pub fn apply(
        &mut self,
        item: &RequestStreamItem,
    ) -> Result<Vec<RequestChange>, RequestWatchError> {
        match &item.0 {
            Part::Snapshot {
                thread_id,
                records,
                items,
            } => {
                self.check(thread_id)?;
                for item in items {
                    item.thread_id().map_or(Ok(()), |own| self.check(own))?;
                }
                let records = one_per_id(records);
                let still_pending = |known: &TurnItem| {
                    records.iter().any(|record| {
                        known.belongs_to(record) && record.status == RequestStatus::Pending
                    })
                };
                let listed = |known: &TurnItem| {
                    items
                        .iter()
                        .any(|item| item.item_id().is_some() && item.item_id() == known.item_id())
                };
                let kept = self
                    .items
                    .drain(..)
                    .filter(|known| still_pending(known) && !listed(known));
                self.items = kept.chain(one_per_item_id(items)).collect();
                self.records = records;
            }
            Part::Record { thread_id, record } => {
                self.check(thread_id)?;
                match self.records.iter_mut().find(|known| known.id == record.id) {
                    Some(known) => *known = record.clone(),
                    None => self.records.push(record.clone()),
                }
            }
            Part::Item { thread_id, item } => {
                self.check(thread_id)?;
                item.thread_id().map_or(Ok(()), |own| self.check(own))?;
                let Some(id) = item.item_id() else {
                    return Ok(Vec::new());
                };
                match self
                    .items
                    .iter_mut()
                    .find(|known| known.item_id() == Some(id))
                {
                    Some(known) => *known = item.clone(),
                    None => self.items.push(item.clone()),
                }
            }
            Part::Other { thread_id } => {
                thread_id.as_ref().map_or(Ok(()), |sent| self.check(sent))?;
                return Ok(Vec::new());
            }
        }
        let now = pending(&self.thread_id, &self.records, &self.items);
        let ended = self
            .waiting
            .iter()
            .filter(|before| !now.iter().any(|request| request.id == before.id))
            .map(|before| {
                let record = self.records.iter().find(|record| record.id == before.id);
                RequestChange::Ended {
                    id: before.id.clone(),
                    status: record.map(|record| record.status.clone()),
                    answer: record.and_then(RequestRecord::given),
                }
            });
        let raised = now
            .iter()
            .filter(|request| !self.waiting.contains(request))
            .cloned()
            .map(RequestChange::Raised);
        let changes = ended.chain(raised).collect();
        self.waiting = now;
        self.drop_what_ended();
        Ok(changes)
    }

    /// The requests that wait now.
    pub fn pending(&self) -> &[PendingRequest] {
        &self.waiting
    }

    fn check(&self, sent: &ThreadId) -> Result<(), RequestWatchError> {
        if sent == &self.thread_id {
            return Ok(());
        }
        Err(RequestWatchError::OtherThread {
            watched: self.thread_id.clone(),
            sent: sent.clone(),
        })
    }

    /// Drops the records of requests that no longer wait and the items that belong to them. An
    /// item whose record has not arrived stays while it is open.
    fn drop_what_ended(&mut self) {
        let records = &self.records;
        self.items.retain(
            |item| match records.iter().find(|record| item.belongs_to(record)) {
                Some(record) => record.status == RequestStatus::Pending,
                None => !item.ended(),
            },
        );
        self.records
            .retain(|record| record.status == RequestStatus::Pending);
    }
}

/// The items of `items` that ask for a request, one per item id: the last one listed, in its
/// place, as T3 Code's client reads the last item of a request.
fn one_per_item_id(items: &[TurnItem]) -> impl Iterator<Item = TurnItem> {
    let last: BTreeMap<&str, usize> = items
        .iter()
        .enumerate()
        .filter_map(|(at, item)| Some((item.item_id()?, at)))
        .collect();
    items
        .iter()
        .enumerate()
        .filter(move |(at, item)| item.item_id().is_some_and(|id| last[id] == *at))
        .map(|(_, item)| item.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::QuestionId;
    use crate::requests::tests::{REQUEST, THREAD, approval_item, question_item, record};
    use crate::requests::{ApprovalDecision, Ask, ResponseCapability};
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

    fn apply(watch: &mut RequestWatch, item: &RequestStreamItem) -> Vec<RequestChange> {
        watch.apply(item).expect("an item about the watched thread")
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
        let changes = apply(
            &mut watch,
            &snapshot(
                vec![
                    record(REQUEST, "command", "pending"),
                    record("r-old", "command", "resolved"),
                ],
                vec![approval_item(REQUEST), approval_item("r-old")],
            ),
        );
        let [change] = changes.as_slice() else {
            panic!("one change: {changes:?}");
        };
        let request = raised(change);
        assert_eq!(request.id.as_str(), REQUEST);
        assert_eq!(request.thread_id.as_str(), THREAD);
        assert!(matches!(request.ask, Ask::Approval(_)));
        assert_eq!(watch.pending(), std::slice::from_ref(request));
    }

    /// A new watch tells nothing of those a snapshot lists, so the item does.
    #[test]
    fn an_item_says_which_requests_ended_and_how() {
        let mut answered = record("r-yes", "command", "resolved");
        answered["decision"] = json!("accept");
        let gone = record("r-gone", "command", "cancelled");
        let waits = record(REQUEST, "command", "pending");
        let item = snapshot(vec![answered, gone, waits], vec![]);
        let ended: Vec<_> = item
            .ended()
            .map(|ended| (ended.id.as_str().to_owned(), ended.answer))
            .collect();
        let yes = GivenAnswer::Decision {
            decision: ApprovalDecision::Accept,
            feedback: None,
        };
        assert_eq!(
            ended,
            [("r-yes".into(), Some(yes)), ("r-gone".into(), None)]
        );
        let alone = event(
            "runtime-request.updated",
            record("r", "command", "resolved"),
        );
        assert_eq!(alone.ended().count(), 1);
    }

    #[test]
    fn a_request_is_raised_when_it_arrives_and_ends_when_answered() {
        let mut watch = watch();
        assert_eq!(apply(&mut watch, &snapshot(vec![], vec![])), []);
        assert_eq!(
            apply(
                &mut watch,
                &event("turn-item.updated", question_item(REQUEST))
            ),
            []
        );
        let changes = apply(
            &mut watch,
            &event(
                "runtime-request.updated",
                record(REQUEST, "user_input", "pending"),
            ),
        );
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
            apply(
                &mut watch,
                &event(
                    "runtime-request.updated",
                    record(REQUEST, "user_input", "resolved"),
                )
            ),
            [RequestChange::Ended {
                id: RuntimeRequestId::new(REQUEST),
                status: Some(RequestStatus::Resolved),
                answer: None,
            }]
        );
        assert_eq!(watch.pending(), []);
        let mut done = question_item(REQUEST);
        done["status"] = json!("completed");
        assert_eq!(apply(&mut watch, &event("turn-item.updated", done)), []);
    }

    #[test]
    fn a_request_whose_item_comes_later_is_raised_again_with_what_it_asks() {
        let mut watch = watch();
        apply(&mut watch, &snapshot(vec![], vec![]));
        let first = apply(
            &mut watch,
            &event(
                "runtime-request.updated",
                record(REQUEST, "command", "pending"),
            ),
        );
        assert_eq!(first.len(), 1);
        assert_eq!(raised(&first[0]).ask, Ask::Unread);
        let second = apply(
            &mut watch,
            &event("turn-item.updated", approval_item(REQUEST)),
        );
        assert_eq!(second.len(), 1);
        assert!(matches!(raised(&second[0]).ask, Ask::Approval(_)));
    }

    #[test]
    fn an_update_that_changes_nothing_raises_nothing() {
        let mut watch = watch();
        apply(
            &mut watch,
            &snapshot(
                vec![record(REQUEST, "command", "pending")],
                vec![approval_item(REQUEST)],
            ),
        );
        assert_eq!(
            apply(
                &mut watch,
                &event(
                    "runtime-request.updated",
                    record(REQUEST, "command", "pending"),
                )
            ),
            []
        );
    }

    #[test]
    fn a_request_a_new_snapshot_no_longer_lists_ends_without_a_status() {
        let mut watch = watch();
        apply(
            &mut watch,
            &snapshot(
                vec![record(REQUEST, "command", "pending")],
                vec![approval_item(REQUEST)],
            ),
        );
        assert_eq!(
            apply(&mut watch, &snapshot(vec![], vec![])),
            [RequestChange::Ended {
                id: RuntimeRequestId::new(REQUEST),
                status: None,
                answer: None,
            }]
        );
    }

    #[test]
    fn other_stream_items_change_nothing() {
        let mut watch = watch();
        apply(
            &mut watch,
            &snapshot(
                vec![record(REQUEST, "command", "pending")],
                vec![approval_item(REQUEST)],
            ),
        );
        for other in [
            item(json!({ "kind": "synchronized" })),
            item(json!({ "kind": "textDelta", "itemId": "x", "delta": "hi" })),
            event("message.updated", json!({ "id": "m", "text": "hi" })),
            event(
                "turn-item.updated",
                json!({ "type": "assistant_message", "id": "i" }),
            ),
        ] {
            assert_eq!(apply(&mut watch, &other), [], "{other:?}");
        }
        assert_eq!(watch.pending().len(), 1);
    }

    fn prompt_of(request: &PendingRequest) -> Option<&str> {
        match request.ask() {
            Ask::Approval(approval) => approval.prompt(),
            other => panic!("expected an approval, got {other:?}"),
        }
    }

    fn approval_with(request: &str, id: &str, node: Value, prompt: &str) -> Value {
        let mut item = approval_item(request);
        item["id"] = json!(id);
        item["nodeId"] = node;
        item["prompt"] = json!(prompt);
        item
    }

    #[test]
    fn another_threads_request_is_refused_and_changes_nothing() {
        let mut watch = watch();
        apply(
            &mut watch,
            &snapshot(
                vec![record(REQUEST, "command", "pending")],
                vec![approval_item(REQUEST)],
            ),
        );
        let before = watch.clone();
        let elsewhere = |kind: &str, payload: Value| {
            item(json!({
                "kind": "event",
                "sequence": 8,
                "event": { "id": "e", "threadId": "thread:other", "type": kind, "payload": payload }
            }))
        };
        for other in [
            elsewhere(
                "runtime-request.updated",
                record("r-other", "command", "pending"),
            ),
            elsewhere(
                "runtime-request.updated",
                record(REQUEST, "command", "resolved"),
            ),
            elsewhere(
                "turn-item.updated",
                approval_with(REQUEST, "x", Value::Null, "other"),
            ),
            item(json!({
                "kind": "snapshot",
                "snapshotSequence": 9,
                "projection": {
                    "thread": { "id": "thread:other" },
                    "runtimeRequests": [],
                    "turnItems": []
                }
            })),
        ] {
            assert_eq!(
                watch.apply(&other),
                Err(RequestWatchError::OtherThread {
                    watched: ThreadId::new(THREAD),
                    sent: ThreadId::new("thread:other"),
                }),
                "{other:?}"
            );
            assert_eq!(watch.pending(), before.pending());
            assert_eq!(
                format!("{:?}", watch.records),
                format!("{:?}", before.records)
            );
            assert_eq!(format!("{:?}", watch.items), format!("{:?}", before.items));
            assert_eq!(
                prompt_of(&watch.pending()[0]),
                Some("printf lab\ncwd /tmp/lab")
            );
        }
    }

    /// A turn item names its own thread (`threadId` is required in T3 Code's schema). One that
    /// names another thread is refused like an event from another thread, in an event or in a
    /// snapshot, and changes nothing.
    #[test]
    fn a_turn_item_that_names_another_thread_is_refused() {
        let mut watch = watch();
        apply(
            &mut watch,
            &snapshot(
                vec![record(REQUEST, "command", "pending")],
                vec![approval_item(REQUEST)],
            ),
        );
        let before = watch.clone();
        let mut elsewhere = approval_with(REQUEST, "i-other", Value::Null, "other");
        elsewhere["threadId"] = json!("thread:other");
        for other in [
            event("turn-item.updated", elsewhere.clone()),
            snapshot(vec![record(REQUEST, "command", "pending")], vec![elsewhere]),
        ] {
            assert_eq!(
                watch.apply(&other),
                Err(RequestWatchError::OtherThread {
                    watched: ThreadId::new(THREAD),
                    sent: ThreadId::new("thread:other"),
                }),
            );
            assert_eq!(watch.pending(), before.pending());
            assert_eq!(
                prompt_of(&watch.pending()[0]),
                Some("printf lab\ncwd /tmp/lab")
            );
        }
    }

    /// An event of a type the watch does not read is refused too when it names another thread.
    #[test]
    fn an_event_of_any_type_from_another_thread_is_refused() {
        let mut watch = watch();
        let elsewhere = item(json!({
            "kind": "event",
            "sequence": 8,
            "event": {
                "id": "e", "threadId": "thread:other", "type": "message.updated",
                "payload": { "id": "m", "text": "hi" }
            }
        }));
        assert_eq!(
            watch.apply(&elsewhere),
            Err(RequestWatchError::OtherThread {
                watched: ThreadId::new(THREAD),
                sent: ThreadId::new("thread:other"),
            })
        );
    }

    #[test]
    fn a_turn_item_without_its_thread_fails_to_decode() {
        let mut item = approval_item(REQUEST);
        item.as_object_mut().map(|o| o.remove("threadId"));
        let decoded = serde_json::from_value::<RequestStreamItem>(json!({
            "kind": "event",
            "sequence": 7,
            "event": { "id": "e", "threadId": THREAD, "type": "turn-item.updated", "payload": item }
        }));
        assert!(decoded.is_err());
    }

    #[test]
    fn a_request_event_without_its_thread_fails_to_decode() {
        for kind in ["runtime-request.updated", "turn-item.updated"] {
            let decoded = serde_json::from_value::<RequestStreamItem>(json!({
                "kind": "event",
                "sequence": 7,
                "event": { "id": "e", "type": kind, "payload": record(REQUEST, "command", "pending") }
            }));
            assert!(decoded.is_err(), "{kind}");
        }
    }

    #[test]
    fn the_latest_item_of_a_request_on_its_node_is_read() {
        let node = record(REQUEST, "command", "pending")["nodeId"].clone();
        let mut watch = watch();
        let changes = apply(
            &mut watch,
            &snapshot(
                vec![record(REQUEST, "command", "pending")],
                vec![
                    approval_with(REQUEST, "i-old", node.clone(), "old"),
                    approval_with(REQUEST, "i-new", Value::Null, "new"),
                    approval_with(REQUEST, "i-elsewhere", json!("node:other"), "elsewhere"),
                ],
            ),
        );
        assert_eq!(changes.len(), 1);
        assert_eq!(prompt_of(raised(&changes[0])), Some("new"));

        let changes = apply(
            &mut watch,
            &event(
                "turn-item.updated",
                approval_with(REQUEST, "i-later", json!("node:other"), "elsewhere"),
            ),
        );
        assert_eq!(changes, []);
        let changes = apply(
            &mut watch,
            &event(
                "turn-item.updated",
                approval_with(REQUEST, "i-later", node, "later"),
            ),
        );
        assert_eq!(changes.len(), 1);
        assert_eq!(prompt_of(raised(&changes[0])), Some("later"));
    }

    #[test]
    fn a_second_snapshot_keeps_what_a_pending_request_asks() {
        let mut watch = watch();
        apply(
            &mut watch,
            &snapshot(
                vec![record(REQUEST, "command", "pending")],
                vec![approval_item(REQUEST)],
            ),
        );
        let known = watch.pending().to_vec();
        assert_eq!(
            apply(
                &mut watch,
                &snapshot(vec![record(REQUEST, "command", "pending")], vec![])
            ),
            []
        );
        assert_eq!(watch.pending(), known);
    }

    /// A snapshot that lists one record twice holds one request, as the last copy says, whichever
    /// copy comes last.
    #[test]
    fn a_record_listed_twice_is_one_request() {
        let live = record(REQUEST, "command", "pending");
        let mut message = record(REQUEST, "command", "pending");
        message["responseCapability"] = json!({ "type": "message" });
        let resolved = record(REQUEST, "command", "resolved");
        for (first, last, capability) in [
            (&live, &message, Some(ResponseCapability::Message)),
            (
                &message,
                &live,
                Some(ResponseCapability::Live {
                    supports_feedback: false,
                }),
            ),
            (&live, &resolved, None),
        ] {
            let mut watch = watch();
            let changes = apply(
                &mut watch,
                &snapshot(
                    vec![first.clone(), last.clone()],
                    vec![approval_item(REQUEST)],
                ),
            );
            assert_eq!(
                changes.len(),
                usize::from(capability.is_some()),
                "{changes:?}"
            );
            assert_eq!(
                watch
                    .pending()
                    .iter()
                    .map(|request| request.response_capability.clone())
                    .collect::<Vec<_>>(),
                Vec::from_iter(capability),
            );
        }
        let mut watch = watch();
        apply(
            &mut watch,
            &snapshot(vec![resolved, live], vec![approval_item(REQUEST)]),
        );
        assert_eq!(watch.pending().len(), 1);
    }

    /// A snapshot that lists one item twice keeps the last copy, as T3 Code's client reads it, and
    /// a later update of that item is what the request then asks.
    #[test]
    fn an_item_listed_twice_in_a_snapshot_is_one_item_the_last() {
        let node = record(REQUEST, "command", "pending")["nodeId"].clone();
        let mut watch = watch();
        let changes = apply(
            &mut watch,
            &snapshot(
                vec![record(REQUEST, "command", "pending")],
                vec![
                    approval_with(REQUEST, "i-1", node.clone(), "first"),
                    approval_with(REQUEST, "i-1", node.clone(), "second"),
                ],
            ),
        );
        assert_eq!(changes.len(), 1);
        assert_eq!(prompt_of(raised(&changes[0])), Some("second"));

        let changes = apply(
            &mut watch,
            &event(
                "turn-item.updated",
                approval_with(REQUEST, "i-1", node, "later"),
            ),
        );
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert_eq!(prompt_of(raised(&changes[0])), Some("later"));
        assert_eq!(prompt_of(&watch.pending()[0]), Some("later"));
    }

    fn record_on(node: &str, status: &str) -> Value {
        let mut record = record(REQUEST, "command", status);
        record["nodeId"] = json!(node);
        record
    }

    /// The end of a request on one node does not drop an item that names the same request id on
    /// another node: that item never belonged to it.
    #[test]
    fn the_end_of_a_request_keeps_an_item_on_another_node() {
        let mut watch = watch();
        apply(
            &mut watch,
            &snapshot(
                vec![record_on("node:a", "pending")],
                vec![approval_with(REQUEST, "i-a", json!("node:a"), "a")],
            ),
        );
        apply(
            &mut watch,
            &event(
                "turn-item.updated",
                approval_with(REQUEST, "i-b", json!("node:b"), "b"),
            ),
        );
        apply(
            &mut watch,
            &event("runtime-request.updated", record_on("node:a", "resolved")),
        );
        let changes = apply(
            &mut watch,
            &event("runtime-request.updated", record_on("node:b", "pending")),
        );
        let [change] = changes.as_slice() else {
            panic!("one change: {changes:?}");
        };
        assert_eq!(prompt_of(raised(change)), Some("b"));
    }

    /// A snapshot keeps an item it leaves out only for a request it lists as pending, matched as
    /// the join matches it: an item on another node is not that request's.
    #[test]
    fn a_snapshot_keeps_no_item_on_another_node_of_a_pending_request() {
        let mut watch = watch();
        apply(
            &mut watch,
            &snapshot(
                vec![record_on("node:a", "pending")],
                vec![approval_with(REQUEST, "i-a", json!("node:a"), "a")],
            ),
        );
        apply(
            &mut watch,
            &event(
                "turn-item.updated",
                approval_with(REQUEST, "i-b", json!("node:b"), "b"),
            ),
        );
        apply(
            &mut watch,
            &snapshot(vec![record_on("node:a", "pending")], vec![]),
        );
        assert_eq!(prompt_of(&watch.pending()[0]), Some("a"));
        let changes = apply(
            &mut watch,
            &event("runtime-request.updated", record_on("node:b", "pending")),
        );
        let [change] = changes.as_slice() else {
            panic!("one change: {changes:?}");
        };
        assert_eq!(raised(change).ask(), &Ask::Unread);
    }

    /// An open item whose record arrives already ended goes with it. An open item that arrives
    /// after its ended record was dropped stays until it ends.
    #[test]
    fn an_open_item_is_dropped_with_its_ended_record_or_when_it_ends() {
        let mut watch = watch();
        apply(&mut watch, &snapshot(vec![], vec![]));
        apply(
            &mut watch,
            &event("turn-item.updated", approval_item(REQUEST)),
        );
        apply(
            &mut watch,
            &event(
                "runtime-request.updated",
                record(REQUEST, "command", "resolved"),
            ),
        );
        assert_eq!((watch.records.len(), watch.items.len()), (0, 0));

        apply(
            &mut watch,
            &event("turn-item.updated", approval_item(REQUEST)),
        );
        assert_eq!((watch.records.len(), watch.items.len()), (0, 1));
        let mut done = approval_item(REQUEST);
        done["status"] = json!("completed");
        apply(&mut watch, &event("turn-item.updated", done));
        assert_eq!((watch.records.len(), watch.items.len()), (0, 0));
    }

    #[test]
    fn what_has_ended_is_not_kept() {
        let mut watch = watch();
        apply(
            &mut watch,
            &snapshot(
                vec![
                    record(REQUEST, "command", "pending"),
                    record("r-old", "command", "resolved"),
                ],
                vec![approval_item(REQUEST), approval_item("r-old")],
            ),
        );
        apply(
            &mut watch,
            &event("turn-item.updated", approval_item("r-later")),
        );
        assert_eq!(watch.records.len(), 1);
        assert_eq!(watch.items.len(), 2);

        apply(
            &mut watch,
            &event(
                "runtime-request.updated",
                record(REQUEST, "command", "resolved"),
            ),
        );
        let mut done = approval_item("r-later");
        done["status"] = json!("completed");
        apply(&mut watch, &event("turn-item.updated", done));
        let mut late = approval_item(REQUEST);
        late["status"] = json!("completed");
        apply(&mut watch, &event("turn-item.updated", late));
        assert_eq!(watch.records.len(), 0, "{watch:?}");
        assert_eq!(watch.items.len(), 0, "{watch:?}");
    }

    #[test]
    fn a_stream_item_that_does_not_decode_leaves_the_watch_as_it_was() {
        let mut watch = watch();
        apply(
            &mut watch,
            &snapshot(
                vec![record(REQUEST, "command", "pending")],
                vec![approval_item(REQUEST)],
            ),
        );
        let mut broken = record("r-broken", "command", "pending");
        broken["createdAt"] = json!(5);
        let decoded = serde_json::from_value::<RequestStreamItem>(json!({
            "kind": "event",
            "sequence": 8,
            "event": { "id": "e", "threadId": THREAD, "type": "runtime-request.updated", "payload": broken }
        }));
        assert!(
            decoded.is_err(),
            "a request event that does not decode is an error, not ignored"
        );
        assert_eq!(watch.pending().len(), 1);
        let changes = apply(
            &mut watch,
            &event(
                "runtime-request.updated",
                record("r-next", "command", "pending"),
            ),
        );
        assert_eq!(changes.len(), 1);
        assert_eq!(watch.pending().len(), 2);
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

    /// The answer comes with the end, from whichever client it was given.
    #[test]
    fn a_request_that_was_answered_ends_with_its_answer() {
        let answered = |kind: &str, more: Value| {
            let mut watch = watch();
            apply(
                &mut watch,
                &snapshot(vec![record(REQUEST, kind, "pending")], vec![]),
            );
            let mut resolved = record(REQUEST, kind, "resolved");
            for (key, value) in more.as_object().expect("fields") {
                resolved[key] = value.clone();
            }
            let changes = apply(&mut watch, &event("runtime-request.updated", resolved));
            let [RequestChange::Ended { answer, .. }] = &changes[..] else {
                panic!("expected one end")
            };
            answer.clone()
        };
        assert_eq!(
            answered(
                "command",
                json!({ "decision": "decline", "feedback": "not that" })
            ),
            Some(GivenAnswer::Decision {
                decision: ApprovalDecision::Decline,
                feedback: Some("not that".into()),
            })
        );
        assert_eq!(
            answered(
                "user_input",
                json!({ "answers": { "color": "Red", "size": ["S", "L"] } })
            ),
            Some(GivenAnswer::Answers(BTreeMap::from([
                (QuestionId::new("color"), vec!["Red".into()]),
                (QuestionId::new("size"), vec!["S".into(), "L".into()]),
            ])))
        );
        assert_eq!(answered("command", json!({})), None);
    }

    /// T3 Code keeps whatever `answers` a client sent. What is not text is dropped, and an
    /// approval ends with its decision all the same.
    #[test]
    fn answers_out_of_shape_are_dropped_and_the_rest_is_read() {
        let given = |kind: &str, more: Value| {
            let mut resolved = record(REQUEST, kind, "resolved");
            for (key, value) in more.as_object().expect("fields") {
                resolved[key] = value.clone();
            }
            let record: RequestRecord = serde_json::from_value(resolved).expect("decodes");
            record.given()
        };
        let accepted = Some(GivenAnswer::Decision {
            decision: ApprovalDecision::Accept,
            feedback: None,
        });
        for answers in [
            json!({ "anything": 1 }),
            json!("text"),
            json!([1]),
            Value::Null,
        ] {
            let more = json!({ "decision": "accept", "answers": answers });
            assert_eq!(given("command", more), accepted);
        }
        let mixed = json!({ "answers": {
            "color": "Red", "size": ["S", 2, "L"], "number": 1, "none": [], "nested": { "a": "b" }
        }});
        assert_eq!(
            given("user_input", mixed),
            Some(GivenAnswer::Answers(BTreeMap::from([
                (QuestionId::new("color"), vec!["Red".into()]),
                (QuestionId::new("none"), vec![]),
                (QuestionId::new("size"), vec!["S".into(), "L".into()]),
            ])))
        );
    }
}
