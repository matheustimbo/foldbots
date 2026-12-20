//! Requests a thread waits on: an approval the agent needs, or questions for its owner.
//!
//! T3 Code keeps each one in two places. A runtime request holds its id, kind, and status. A turn
//! item that names the request holds what it asks. The adapter joins the two into a
//! [`PendingRequest`] and carries what T3 Code offers. It does not judge whether an answer is safe.

use serde::{Deserialize, Deserializer};

use crate::ids::{QuestionId, RuntimeRequestId, ThreadId};
use crate::model::open_enum;

open_enum!(
    /// What a request asks for. T3 Code adds kinds over time, and an unknown one is kept.
    RequestKind {
        Command = "command",
        FileRead = "file-read",
        FileChange = "file-change",
        McpElicitation = "mcp-elicitation",
        Permission = "permission",
        DynamicToolCall = "dynamic_tool_call",
        UserInput = "user_input",
        AuthRefresh = "auth_refresh",
    }
);
open_enum!(
    /// Where a request stands. Only `Pending` can be answered.
    RequestStatus {
        Pending = "pending",
        Resolved = "resolved",
        Expired = "expired",
        Cancelled = "cancelled",
    }
);
open_enum!(
    /// An answer to an approval.
    ApprovalDecision {
        Accept = "accept",
        AcceptForSession = "acceptForSession",
        AcceptAlways = "acceptAlways",
        Decline = "decline",
        Cancel = "cancel",
    }
);

/// How an answer reaches the agent.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ResponseCapability {
    /// The agent waits in a live provider session, and the answer goes straight to it.
    #[serde(rename_all = "camelCase")]
    Live {
        /// A decline can carry a message for the agent.
        #[serde(default)]
        supports_feedback: bool,
    },
    /// The run goes on without the answer, which reaches the thread as a message. Only such a
    /// question can be dismissed.
    Message,
    /// The request can no longer be answered. `reason` is T3 Code's own text.
    NotResumable { reason: String },
    /// A way this adapter does not know.
    #[serde(other)]
    Other,
}

/// A request that waits for an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRequest {
    pub id: RuntimeRequestId,
    pub thread_id: ThreadId,
    pub kind: RequestKind,
    /// When T3 Code raised it, as T3 Code wrote it (ISO 8601, UTC).
    pub created_at: String,
    pub response_capability: ResponseCapability,
    pub ask: Ask,
}

/// What a request asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Approve or refuse what the agent is about to do.
    Approval(Approval),
    /// Questions for the owner.
    Questions(Vec<Question>),
    /// A request whose question this adapter does not read, such as a kind T3 Code added later.
    /// It can be shown and not answered.
    Unread,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    /// What the agent wants to do, in T3 Code's words: a command and its directory, for one.
    pub prompt: Option<String>,
    /// Why the agent asks.
    pub reason: Option<String>,
    /// The answers this request accepts. When the provider names none, these are the four that
    /// T3 Code's own client offers: cancel, decline, accept for the session, and accept.
    pub options: Vec<ApprovalOption>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ApprovalOption {
    pub decision: ApprovalDecision,
    pub label: String,
    #[serde(default)]
    pub warning: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub id: QuestionId,
    pub header: String,
    pub question: String,
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    /// More than one option can be chosen.
    #[serde(default)]
    pub multi_select: bool,
    /// An answer of the owner's own words is accepted.
    #[serde(default)]
    pub allow_custom_answer: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct QuestionOption {
    pub label: String,
    pub description: String,
    #[serde(default)]
    pub value: Option<String>,
}

impl QuestionOption {
    /// What an answer that picks this option carries: its value, or its label when it has none.
    pub fn answer(&self) -> &str {
        self.value.as_deref().unwrap_or(&self.label)
    }
}

/// The requests a thread waits on, read from its projection.
#[derive(Clone, Debug)]
pub struct PendingRequests {
    pub thread_id: ThreadId,
    pub requests: Vec<PendingRequest>,
}

impl<'de> Deserialize<'de> for PendingRequests {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Thread {
            id: ThreadId,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Slice {
            thread: Thread,
            runtime_requests: Vec<RequestRecord>,
            turn_items: Vec<TurnItem>,
        }
        let slice = Slice::deserialize(deserializer)?;
        let requests = pending(&slice.thread.id, &slice.runtime_requests, &slice.turn_items);
        Ok(Self {
            thread_id: slice.thread.id,
            requests,
        })
    }
}

/// A runtime request as T3 Code stores it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RequestRecord {
    pub(crate) id: RuntimeRequestId,
    pub(crate) kind: RequestKind,
    pub(crate) status: RequestStatus,
    pub(crate) response_capability: ResponseCapability,
    pub(crate) created_at: String,
}

/// A turn item, read only for what a request asks.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type")]
pub(crate) enum TurnItem {
    #[serde(rename = "approval_request", rename_all = "camelCase")]
    Approval {
        request_id: RuntimeRequestId,
        #[serde(default)]
        prompt: Option<String>,
        #[serde(default)]
        reason: Option<String>,
        #[serde(default)]
        options: Option<Vec<ApprovalOption>>,
    },
    #[serde(rename = "user_input_request", rename_all = "camelCase")]
    Questions {
        request_id: RuntimeRequestId,
        questions: Vec<Question>,
    },
    #[serde(other)]
    Other,
}

/// The pending requests among `records`, each with what its turn item asks.
pub(crate) fn pending(
    thread_id: &ThreadId,
    records: &[RequestRecord],
    items: &[TurnItem],
) -> Vec<PendingRequest> {
    records
        .iter()
        .filter(|record| record.status == RequestStatus::Pending)
        .map(|record| PendingRequest {
            id: record.id.clone(),
            thread_id: thread_id.clone(),
            kind: record.kind.clone(),
            created_at: record.created_at.clone(),
            response_capability: record.response_capability.clone(),
            ask: items
                .iter()
                .find_map(|item| item.ask_for(&record.id))
                .unwrap_or(Ask::Unread),
        })
        .collect()
}

impl TurnItem {
    /// What this item asks, if it is the item of `request`.
    fn ask_for(&self, request: &RuntimeRequestId) -> Option<Ask> {
        match self {
            Self::Approval {
                request_id,
                prompt,
                reason,
                options,
            } if request_id == request => Some(Ask::Approval(Approval {
                prompt: prompt.clone(),
                reason: reason.clone(),
                options: options.clone().unwrap_or_else(default_approval_options),
            })),
            Self::Questions {
                request_id,
                questions,
            } if request_id == request => Some(Ask::Questions(questions.clone())),
            _ => None,
        }
    }
}

/// What T3 Code's own client offers for an approval whose provider names no options.
fn default_approval_options() -> Vec<ApprovalOption> {
    [
        (ApprovalDecision::Cancel, "Cancel"),
        (ApprovalDecision::Decline, "Decline"),
        (
            ApprovalDecision::AcceptForSession,
            "Always allow this session",
        ),
        (ApprovalDecision::Accept, "Approve"),
    ]
    .into_iter()
    .map(|(decision, label)| ApprovalOption {
        decision,
        label: label.into(),
        warning: None,
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const THREAD: &str = "6bd7c3f8-1f7e-4d0a-9c39-2f8e1a1f0b11";
    const REQUEST: &str = "runtime-request:provider:codex:native-request:lab-item-1:0e8a";

    fn record(id: &str, kind: &str, status: &str) -> Value {
        json!({
            "id": id,
            "nodeId": "node:runtime-request:x",
            "providerTurnId": "provider-turn:x",
            "nativeRequestRef": { "driver": "codex", "nativeId": "lab-item-1", "strength": "strong" },
            "kind": kind,
            "status": status,
            "responseCapability": { "type": "live", "providerSessionId": "provider-session:x" },
            "createdAt": "2026-12-20T04:54:17.895Z",
            "resolvedAt": null
        })
    }

    fn approval_item(request: &str) -> Value {
        json!({
            "type": "approval_request",
            "id": "turn-item:runtime-request:x",
            "threadId": THREAD,
            "requestId": request,
            "requestKind": "command",
            "prompt": "printf lab\ncwd /tmp/lab",
            "reason": "The lab asks to run a command.",
            "status": "waiting",
            "ordinal": 1000002
        })
    }

    fn question_item(request: &str) -> Value {
        json!({
            "type": "user_input_request",
            "id": "turn-item:provider:codex:native-item:lab-item-1",
            "threadId": THREAD,
            "requestId": request,
            "questions": [{
                "id": "color",
                "header": "Color",
                "question": "Which color does the lab paint?",
                "options": [
                    { "label": "Red", "description": "Paint it red." },
                    { "label": "Blue", "description": "Paint it blue.", "value": "blue" }
                ]
            }],
            "status": "waiting"
        })
    }

    fn projection(records: Vec<Value>, items: Vec<Value>) -> Value {
        json!({
            "thread": { "id": THREAD, "title": "Lab thread" },
            "runtimeRequests": records,
            "turnItems": items,
            "updatedAt": "2026-12-20T04:54:18.000Z"
        })
    }

    fn read(value: Value) -> Vec<PendingRequest> {
        serde_json::from_value::<PendingRequests>(value)
            .expect("projection decodes")
            .requests
    }

    fn default_options() -> Vec<ApprovalOption> {
        [
            (ApprovalDecision::Cancel, "Cancel"),
            (ApprovalDecision::Decline, "Decline"),
            (
                ApprovalDecision::AcceptForSession,
                "Always allow this session",
            ),
            (ApprovalDecision::Accept, "Approve"),
        ]
        .into_iter()
        .map(|(decision, label)| ApprovalOption {
            decision,
            label: label.into(),
            warning: None,
        })
        .collect()
    }

    #[test]
    fn a_pending_approval_joins_its_record_and_its_item() {
        let found = read(projection(
            vec![record(REQUEST, "command", "pending")],
            vec![
                json!({ "type": "user_message", "id": "m", "text": "hi" }),
                approval_item(REQUEST),
            ],
        ));
        assert_eq!(
            found,
            vec![PendingRequest {
                id: RuntimeRequestId::new(REQUEST),
                thread_id: ThreadId::new(THREAD),
                kind: RequestKind::Command,
                created_at: "2026-12-20T04:54:17.895Z".into(),
                response_capability: ResponseCapability::Live {
                    supports_feedback: false
                },
                ask: Ask::Approval(Approval {
                    prompt: Some("printf lab\ncwd /tmp/lab".into()),
                    reason: Some("The lab asks to run a command.".into()),
                    options: default_options(),
                }),
            }]
        );
    }

    #[test]
    fn options_the_provider_names_replace_t3_codes_defaults() {
        let mut item = approval_item(REQUEST);
        item["options"] = json!([
            { "decision": "accept", "label": "Yes" },
            { "decision": "decline", "label": "No", "warning": "The agent stops." }
        ]);
        let found = read(projection(
            vec![record(REQUEST, "permission", "pending")],
            vec![item],
        ));
        let Some(Ask::Approval(approval)) = found.first().map(|r| r.ask.clone()) else {
            panic!("no approval in {found:?}");
        };
        assert_eq!(
            approval.options,
            vec![
                ApprovalOption {
                    decision: ApprovalDecision::Accept,
                    label: "Yes".into(),
                    warning: None
                },
                ApprovalOption {
                    decision: ApprovalDecision::Decline,
                    label: "No".into(),
                    warning: Some("The agent stops.".into())
                },
            ]
        );
    }

    #[test]
    fn a_pending_question_is_read_with_its_options() {
        let found = read(projection(
            vec![record(REQUEST, "user_input", "pending")],
            vec![question_item(REQUEST)],
        ));
        let Some(Ask::Questions(questions)) = found.first().map(|r| r.ask.clone()) else {
            panic!("no questions in {found:?}");
        };
        assert_eq!(found[0].kind, RequestKind::UserInput);
        assert_eq!(questions.len(), 1);
        let question = &questions[0];
        assert_eq!(question.id, QuestionId::new("color"));
        assert_eq!(question.question, "Which color does the lab paint?");
        assert!(!question.multi_select && !question.allow_custom_answer);
        let answers: Vec<&str> = question
            .options
            .iter()
            .map(QuestionOption::answer)
            .collect();
        assert_eq!(answers, ["Red", "blue"]);
    }

    #[test]
    fn a_request_that_no_longer_waits_is_not_pending() {
        let found = read(projection(
            vec![
                record("r-resolved", "command", "resolved"),
                record("r-expired", "command", "expired"),
                record("r-cancelled", "user_input", "cancelled"),
            ],
            vec![approval_item("r-resolved"), question_item("r-cancelled")],
        ));
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_kind_t3_code_adds_later_is_kept_and_its_ask_is_unread() {
        let found = read(projection(
            vec![record(REQUEST, "telepathy", "pending")],
            vec![],
        ));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].kind, RequestKind::Other("telepathy".into()));
        assert_eq!(found[0].ask, Ask::Unread);
    }

    #[test]
    fn an_unknown_response_capability_is_kept_as_other() {
        let mut pending = record(REQUEST, "command", "pending");
        pending["responseCapability"] = json!({ "type": "carrier_pigeon" });
        let found = read(projection(vec![pending], vec![approval_item(REQUEST)]));
        assert_eq!(found[0].response_capability, ResponseCapability::Other);

        let mut pending = record(REQUEST, "user_input", "pending");
        pending["responseCapability"] = json!({ "type": "message" });
        let found = read(projection(vec![pending], vec![question_item(REQUEST)]));
        assert_eq!(found[0].response_capability, ResponseCapability::Message);
    }

    #[test]
    fn an_approval_item_without_its_request_id_fails_to_decode() {
        let mut item = approval_item(REQUEST);
        item.as_object_mut().map(|o| o.remove("requestId"));
        let decoded = serde_json::from_value::<PendingRequests>(projection(
            vec![record(REQUEST, "command", "pending")],
            vec![item],
        ));
        assert!(decoded.is_err());
    }

    #[test]
    fn a_projection_without_runtime_requests_fails_to_decode() {
        let mut value = projection(vec![], vec![]);
        value.as_object_mut().map(|o| o.remove("runtimeRequests"));
        assert!(serde_json::from_value::<PendingRequests>(value).is_err());
    }
}
