//! A whole turn of a thread, read from one stream: its run, the messages that grow, the tools the
//! agent uses, why it failed, and the requests it waits on.
//!
//! [`SubscribeTurns`](crate::rpc::SubscribeTurns) opens the stream and a [`TurnWatch`] reads it.
//!
//! For a reader of the stream:
//!
//! - Each new subscription tells every run, message, tool and failure of the thread again. Tell
//!   them apart by their ids, and do not count them twice.
//! - A watch tells the end of a request only if it knew the request. A new one, as after the
//!   reader's own restart, tells nothing of a request that ended meanwhile. Compare what you held
//!   as waiting with [`TurnWatch::pending`] after the snapshot.
//! - After a restart of T3 Code the answer to a question comes as a [`Message`] of the user that
//!   nobody sent. Its `creation_source` is `Server`.
//! - After that restart a queued message stays [`held`](Run::held), whatever T3 Code is set to do
//!   with the turn it cut, until the owner's next message.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::ids::{
    MessageId, ProviderInstanceId, ProviderSessionId, RunId, RuntimeRequestId, ThreadId,
};
use crate::model::{Message, open_enum};
use crate::requests::{
    CreatedAt, EndedRequest, FreeText, PendingRequest, RequestChange, RequestStreamItem,
    RequestWatch, RequestWatchError,
};

open_enum!(
    redacted
    /// Where a run stands.
    ///
    /// A run whose agent waits for an answer stays `Running`. Whether it waits, and on what, is
    /// read from [`TurnWatch::pending`]. `Waiting` is a word T3 Code has and was not seen to use.
    RunStatus {
        Preparing = "preparing",
        Queued = "queued",
        Starting = "starting",
        Running = "running",
        Waiting = "waiting",
        Completed = "completed",
        Interrupted = "interrupted",
        Failed = "failed",
        Cancelled = "cancelled",
        RolledBack = "rolled_back",
    }
);

impl RunStatus {
    /// Whether the run is over. One of a status the adapter does not know is not.
    pub fn ended(&self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Interrupted | Self::Failed | Self::Cancelled | Self::RolledBack
        )
    }
}

/// One turn of the agent, started by one message.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: RunId,
    pub thread_id: ThreadId,
    /// The message that started it.
    #[serde(rename = "userMessageId")]
    pub message_id: MessageId,
    pub status: RunStatus,
    /// A queued run that does not start on its own, such as one left over from before a restart
    /// of T3 Code.
    #[serde(default, rename = "queueHeld")]
    pub held: bool,
    /// The run a restart of T3 Code cut, when T3 Code started this one to go on with it. Its
    /// message is then T3 Code's own.
    #[serde(default, rename = "restartContinuationOfRunId")]
    pub continues: Option<RunId>,
    /// The run that met the usage limit, when T3 Code started this one to go on with it once the limit was
    /// over. Its message is T3 Code's own too.
    #[serde(default, rename = "usageLimitContinuationOfRunId")]
    pub after_limit: Option<RunId>,
    /// The provider instance it runs on. `None` when T3 Code did not say.
    #[serde(default, rename = "providerInstanceId")]
    pub instance: Option<ProviderInstanceId>,
    /// When its provider began and when it ended, as T3 Code writes a time: the later of two is
    /// also the greater text. A queued run that was taken back has only the second.
    #[serde(default)]
    pub started_at: Option<String>,
    #[serde(default)]
    pub completed_at: Option<String>,
}

impl Run {
    /// Whether it ended before this moment, in milliseconds since 1970. Of one whose end does not read as a time
    /// nobody knows that it did.
    pub fn ended_before(&self, moment: i64) -> bool {
        let at = self.completed_at.as_deref().and_then(self::moment);
        at.is_some_and(|at| at < moment)
    }
}

/// A time as T3 Code writes it, in milliseconds since 1970. `None` for what is not one.
pub(crate) fn moment(at: &str) -> Option<i64> {
    let at = OffsetDateTime::parse(at, &Rfc3339).ok()?;
    i64::try_from(at.unix_timestamp_nanos() / 1_000_000).ok()
}

/// What of a thread is under way, and what its provider keeps open for it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadWork {
    pub runs: Vec<RunStands>,
    pub provider_sessions: Vec<ProviderSession>,
}

/// The turns of a thread, and what was said in it.
#[derive(Clone, Debug, Deserialize)]
pub struct ThreadTurns {
    pub runs: Vec<Run>,
    pub messages: Vec<Message>,
}

/// How a [`Run`] stands, and no more of it.
#[derive(Clone, Debug, Deserialize)]
pub struct RunStands {
    pub id: RunId,
    pub status: RunStatus,
    /// As [`Run::held`].
    #[serde(default, rename = "queueHeld")]
    pub held: bool,
    /// The message it was made of.
    #[serde(default, rename = "userMessageId")]
    pub message_id: Option<MessageId>,
    /// When it was asked for, when its provider began and when it ended, as [`Run::started_at`] says of a time.
    #[serde(default, rename = "requestedAt")]
    pub requested_at: Option<String>,
    #[serde(default, rename = "startedAt")]
    pub started_at: Option<String>,
    #[serde(default, rename = "completedAt")]
    pub completed_at: Option<String>,
}

/// A process of the provider that waits for the next message of a thread.
#[derive(Clone, Debug, Deserialize)]
pub struct ProviderSession {
    pub id: ProviderSessionId,
    pub status: String,
}

impl ProviderSession {
    /// Whether nothing of it is left.
    pub fn stopped(&self) -> bool {
        self.status == "stopped"
    }
}

open_enum!(
    redacted
    /// Where the use of a tool stands.
    ToolStatus {
        Idle = "idle",
        Pending = "pending",
        Running = "running",
        Waiting = "waiting",
        Completed = "completed",
        Failed = "failed",
        Cancelled = "cancelled",
        Interrupted = "interrupted",
    }
);

impl ToolStatus {
    /// Whether the tool is done, one way or another.
    pub fn ended(&self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Cancelled | Self::Interrupted
        )
    }
}

/// One use of a tool by the agent, as T3 Code's own item for it says.
///
/// T3 Code makes it from the first it hears of the tool. When the provider then asks to run the
/// tool with another input, the item keeps the first one. So a path, an address or an input read
/// here is what the agent first said, and not proof of what is done. For a command the request
/// says what runs: see [`Tool::is_command`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    id: String,
    run_id: Option<RunId>,
    native_id: Option<String>,
    status: ToolStatus,
    action: ToolAction,
}

/// What a tool does, as far as T3 Code says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolAction {
    /// A command line, without the blanks around it. The first one heard, a claim as the rest.
    Command(FreeText),
    /// A change to one file, named by its path. What changes is not known while the change waits
    /// for approval: T3 Code reads it from the tool's result. The path is a claim: the change can
    /// go to another file than the one the agent first named.
    ChangeFile { path: FreeText },
    /// A search of the web or the read of a page: the words searched, or the page's address.
    /// A claim too.
    Web(Vec<FreeText>),
    /// Any other tool, by the provider's name for it, with its input as the provider first gave it.
    /// A claim too.
    Other {
        name: Option<FreeText>,
        input: ToolInput,
    },
}

/// The input of a tool, as the provider gave it. `Debug` does not show it.
#[derive(Clone, PartialEq, Eq)]
pub struct ToolInput(Value);

impl ToolInput {
    pub fn as_json(&self) -> &Value {
        &self.0
    }
}

impl std::fmt::Debug for ToolInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

impl Tool {
    /// T3 Code's id of the item, the same in every update.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn run_id(&self) -> Option<&RunId> {
        self.run_id.as_ref()
    }

    pub fn status(&self) -> &ToolStatus {
        &self.status
    }

    pub fn action(&self) -> &ToolAction {
        &self.action
    }

    /// Whether the item says that this tool runs exactly `command`. T3 Code keeps an item's
    /// command without the blanks around it, so those are not compared.
    pub fn is_command(&self, command: &str) -> bool {
        matches!(&self.action, ToolAction::Command(line) if line.as_str() == command.trim())
    }

    /// Whether the provider gave this tool and `request` the same id.
    fn is_asked_by(&self, request: &PendingRequest) -> bool {
        self.native_id.is_some() && self.native_id.as_deref() == request.native_id()
    }
}

open_enum!(
    redacted
    /// What kind of trouble ended a turn.
    FailureClass {
        UsageLimit = "usage_limit",
        ProviderError = "provider_error",
        TransportError = "transport_error",
        PermissionError = "permission_error",
        ValidationError = "validation_error",
        Unknown = "unknown",
    }
);

/// Why a run failed, in T3 Code's words. It comes apart from the run's own `failed`.
///
/// The message can name T3 Code or the provider. Do not pass it as it is to a crate that names
/// neither: [`Failure::class`] says the kind of trouble without a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub run_id: Option<RunId>,
    pub class: FailureClass,
    pub message: FreeText,
    /// When a usage limit is over, in T3 Code's own words.
    pub resets_at: Option<String>,
}

/// One item of `orchestration.subscribeThread`, read for a whole turn. Feed each one to a
/// [`TurnWatch`].
///
/// An item about something the adapter reads that does not decode fails as a whole: the
/// subscription yields the error for it and goes on. Any other decodes and changes nothing.
#[derive(Clone, Debug)]
pub struct TurnStreamItem {
    snapshot: bool,
    news: Vec<News>,
    requests: RequestStreamItem,
}

impl TurnStreamItem {
    /// The requests this item tells as ended. A new watch says nothing of those in a snapshot.
    pub(crate) fn ended_requests(&self) -> impl Iterator<Item = EndedRequest> {
        self.requests.ended()
    }

    /// The requests this item tells of that no turn waits for, ended ones too, and when each was asked.
    pub(crate) fn asides(&self) -> impl Iterator<Item = (&RuntimeRequestId, &CreatedAt)> {
        self.requests.asides()
    }

    /// The turns of the requests this item tells of, ended ones too.
    pub(crate) fn asked_in(&self) -> impl Iterator<Item = (&RuntimeRequestId, &RunId)> {
        self.requests.asked_in()
    }
}

/// What a stream item says, but for its requests.
#[derive(Clone, Debug)]
enum News {
    Run(Run),
    Message(Message),
    Tool(Tool),
    Failure(Failure),
    AnswerUnconfirmed {
        request: RuntimeRequestId,
        run_id: Option<RunId>,
    },
}

impl<'de> Deserialize<'de> for TurnStreamItem {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Projection {
            runs: Vec<Run>,
            messages: Vec<Message>,
            turn_items: Vec<Value>,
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
        fn read<T: DeserializeOwned, E: serde::de::Error>(value: Value) -> Result<T, E> {
            serde_json::from_value(value).map_err(E::custom)
        }
        let value = Value::deserialize(deserializer)?;
        let requests = read(value.clone())?;
        let raw = read(value)?;
        let snapshot = matches!(raw, Raw::Snapshot { .. });
        let news = match raw {
            Raw::Snapshot { projection } => {
                let runs = projection.runs.into_iter().map(News::Run);
                let messages = projection.messages.into_iter().map(News::Message);
                let mut news: Vec<News> = runs.chain(messages).collect();
                for item in projection.turn_items {
                    news.extend(read::<Item, _>(item)?.into_news());
                }
                news
            }
            Raw::Event { event } => match event.kind.as_str() {
                "run.created" | "run.updated" => vec![News::Run(read(event.payload)?)],
                "message.updated" => vec![News::Message(read(event.payload)?)],
                "turn-item.updated" => read::<Item, _>(event.payload)?
                    .into_news()
                    .into_iter()
                    .collect(),
                _ => Vec::new(),
            },
            Raw::Other => Vec::new(),
        };
        Ok(Self {
            snapshot,
            news,
            requests,
        })
    }
}

/// A turn item, read for the tool it shows or the failure it names.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Item {
    CommandExecution {
        #[serde(flatten)]
        base: Base,
        input: FreeText,
    },
    #[serde(rename_all = "camelCase")]
    FileChange {
        #[serde(flatten)]
        base: Base,
        file_name: FreeText,
    },
    WebSearch {
        #[serde(flatten)]
        base: Base,
        #[serde(default)]
        patterns: Vec<FreeText>,
    },
    #[serde(rename_all = "camelCase")]
    DynamicTool {
        #[serde(flatten)]
        base: Base,
        tool_name: Option<FreeText>,
        #[serde(default)]
        input: Value,
    },
    #[serde(rename_all = "camelCase")]
    Error {
        id: String,
        run_id: Option<RunId>,
        status: ToolStatus,
        failure: ItemFailure,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Base {
    id: String,
    run_id: Option<RunId>,
    status: ToolStatus,
    #[serde(default)]
    native_item_ref: Option<NativeRef>,
}

/// The provider's own name for a thing T3 Code keeps.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NativeRef {
    #[serde(default)]
    pub(crate) native_id: Option<String>,
}

#[derive(Deserialize)]
struct ItemFailure {
    class: FailureClass,
    message: FreeText,
    /// Any shape: a new one must not hide the failure.
    #[serde(default, rename = "resetAt")]
    resets_at: Value,
}

/// How the id of the item begins that says an answer may not have reached the provider. The id of
/// the request follows.
const ANSWER_UNCONFIRMED: &str = "turn-item:runtime-request-delivery-failure:";

impl Item {
    fn into_news(self) -> Option<News> {
        let (base, action) = match self {
            Self::CommandExecution { base, input } => (base, ToolAction::Command(input)),
            Self::FileChange { base, file_name } => {
                (base, ToolAction::ChangeFile { path: file_name })
            }
            Self::WebSearch { base, patterns } => (base, ToolAction::Web(patterns)),
            Self::DynamicTool {
                base,
                tool_name,
                input,
            } => (
                base,
                ToolAction::Other {
                    name: tool_name,
                    input: ToolInput(input),
                },
            ),
            // Any other status is a call the provider tries again, or one that then worked.
            Self::Error { status, .. } if status != ToolStatus::Failed => return None,
            Self::Error {
                id,
                run_id,
                failure,
                ..
            } => {
                if let Some(request) = id.strip_prefix(ANSWER_UNCONFIRMED) {
                    let request = RuntimeRequestId::new(request);
                    return Some(News::AnswerUnconfirmed { request, run_id });
                }
                return Some(News::Failure(Failure {
                    run_id,
                    class: failure.class,
                    message: failure.message,
                    resets_at: failure.resets_at.as_str().map(str::to_owned),
                }));
            }
            Self::Other => return None,
        };
        Some(News::Tool(Tool {
            id: base.id,
            run_id: base.run_id,
            native_id: base.native_item_ref.and_then(|native| native.native_id),
            status: base.status,
            action,
        }))
    }
}

/// What a stream item says about the thread's turns.
#[derive(Clone, Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "a change is made once per stream item and read at once"
)]
pub enum TurnChange {
    /// A run began, or stands somewhere else.
    Run(Run),
    /// A message as it stands: its text so far, and whether it still grows. Only the end of its
    /// run ends it: see [`Message::streaming`].
    Message(Message),
    /// A tool as it stands.
    Tool(Tool),
    /// Why a run failed.
    Failure(Failure),
    /// T3 Code took an answer to this request and could not confirm that it reached the provider.
    /// The run may go on, or wait for ever.
    AnswerUnconfirmed {
        request: RuntimeRequestId,
        run_id: Option<RunId>,
    },
    /// A request began or stopped to wait.
    Request(RequestChange),
}

/// Follows the turns of one thread through its stream, from [`crate::rpc::SubscribeTurns`].
///
/// It passes on what each item says. A snapshot, which comes first and again after a reconnect,
/// tells every run, message, tool and failure it lists anew, and of the requests what changed.
/// The watch remembers the requests that wait and the tools still in use, and nothing that ended,
/// so it can stay open for as long as the thread lives.
#[derive(Clone, Debug)]
pub struct TurnWatch {
    requests: RequestWatch,
    tools: Vec<Tool>,
}

impl TurnWatch {
    pub fn new(thread_id: ThreadId) -> Self {
        Self {
            requests: RequestWatch::new(thread_id),
            tools: Vec::new(),
        }
    }

    /// Takes one stream item and says what it tells: runs, messages, tools, failures, and then
    /// requests. An item about another thread is refused and changes nothing.
    pub fn apply(&mut self, item: &TurnStreamItem) -> Result<Vec<TurnChange>, RequestWatchError> {
        let requests = self.requests.apply(&item.requests)?;
        if item.snapshot {
            // A tool the snapshot leaves out has ended, but for one a request still waits on: a
            // snapshot after a reconnect can leave an older item out.
            let pending = self.requests.pending();
            self.tools
                .retain(|tool| pending.iter().any(|request| tool.is_asked_by(request)));
        }
        for news in &item.news {
            let News::Tool(tool) = news else { continue };
            self.tools.retain(|known| known.id != tool.id);
            if !tool.status.ended() {
                self.tools.push(tool.clone());
            }
        }
        let news = item.news.iter().cloned().map(|news| match news {
            News::Run(run) => TurnChange::Run(run),
            News::Message(message) => TurnChange::Message(message),
            News::Tool(tool) => TurnChange::Tool(tool),
            News::Failure(failure) => TurnChange::Failure(failure),
            News::AnswerUnconfirmed { request, run_id } => {
                TurnChange::AnswerUnconfirmed { request, run_id }
            }
        });
        Ok(news
            .chain(requests.into_iter().map(TurnChange::Request))
            .collect())
    }

    /// The requests that wait now. This, and not the run's status, says whether the agent waits.
    pub fn pending(&self) -> &[PendingRequest] {
        self.requests.pending()
    }

    /// The tool `request` asks about: the one the provider gave the same id. `None` when T3 Code
    /// keeps no item for it, as for a request of an app or to start a subagent, or none yet.
    /// `None` is no reason to wait: only [`Ask::Unread`](crate::requests::Ask::Unread) is.
    pub fn tool_of(&self, request: &PendingRequest) -> Option<&Tool> {
        self.tools.iter().find(|tool| tool.is_asked_by(request))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const THREAD: &str = "t";

    fn item(value: Value) -> TurnStreamItem {
        serde_json::from_value(value).expect("stream item decodes")
    }

    fn event(kind: &str, payload: Value) -> TurnStreamItem {
        item(json!({
            "kind": "event",
            "sequence": 7,
            "event": { "id": "e", "threadId": THREAD, "type": kind, "payload": payload }
        }))
    }

    fn snapshot(records: Vec<Value>, items: Vec<Value>) -> TurnStreamItem {
        item(json!({
            "kind": "snapshot",
            "snapshotSequence": 3,
            "projection": {
                "thread": { "id": THREAD },
                "runs": [run("running")],
                "messages": [message("so far", true)],
                "runtimeRequests": records,
                "turnItems": items
            }
        }))
    }

    fn run(status: &str) -> Value {
        json!({ "id": "r", "threadId": THREAD, "userMessageId": "u", "status": status })
    }

    fn message(text: &str, streaming: bool) -> Value {
        json!({
            "id": "m", "threadId": THREAD, "runId": "r", "role": "assistant", "text": text,
            "createdBy": "agent", "creationSource": "provider", "attachments": [],
            "streaming": streaming
        })
    }

    fn command(status: &str, input: &str) -> Value {
        json!({
            "type": "command_execution", "id": "tool-item", "threadId": THREAD, "runId": "r",
            "nativeItemRef": { "driver": "claudeAgent", "nativeId": "toolu_1" },
            "status": status, "input": input
        })
    }

    fn request() -> Value {
        json!({
            "id": "q", "kind": "command", "status": "pending",
            "nativeRequestRef": { "driver": "claudeAgent", "nativeId": "toolu_1" },
            "responseCapability": { "type": "live", "supportsFeedback": true },
            "createdAt": "2026-12-22T12:00:00.000Z"
        })
    }

    fn apply(watch: &mut TurnWatch, item: &TurnStreamItem) -> Vec<TurnChange> {
        watch.apply(item).expect("an item about the watched thread")
    }

    fn watch() -> TurnWatch {
        TurnWatch::new(ThreadId::new(THREAD))
    }

    #[test]
    fn a_snapshot_tells_the_run_the_message_and_the_request() {
        let mut watch = watch();
        let changes = apply(
            &mut watch,
            &snapshot(vec![request()], vec![command("running", "printf lab")]),
        );
        let [
            TurnChange::Run(run),
            TurnChange::Message(message),
            TurnChange::Tool(tool),
            TurnChange::Request(RequestChange::Raised(request)),
        ] = &changes[..]
        else {
            panic!("read {} changes of other kinds", changes.len())
        };
        assert_eq!(run.status, RunStatus::Running);
        assert_eq!(run.message_id, MessageId::new("u"));
        assert!(!run.held);
        assert_eq!((message.text.as_str(), message.streaming), ("so far", true));
        assert_eq!(message.run_id, Some(RunId::new("r")));
        assert_eq!(watch.tool_of(request), Some(tool));
    }

    #[test]
    fn a_command_is_the_items_but_for_the_blanks_around_it() {
        let mut watch = watch();
        let changes = apply(
            &mut watch,
            &event("turn-item.updated", command("running", "printf  lab")),
        );
        let [TurnChange::Tool(tool)] = &changes[..] else {
            panic!("expected one tool")
        };
        assert!(tool.is_command("printf  lab"));
        assert!(tool.is_command(" printf  lab\n"));
        assert!(!tool.is_command("printf lab"));
        assert!(!tool.is_command("printf  lab; rm x"));
    }

    #[test]
    fn a_tool_is_kept_while_it_runs_or_a_request_waits_on_it() {
        let mut watch = watch();
        apply(
            &mut watch,
            &snapshot(vec![request()], vec![command("running", "printf lab")]),
        );
        // A snapshot after a reconnect leaves the item out, and the request still waits.
        apply(&mut watch, &snapshot(vec![request()], vec![]));
        assert!(watch.tool_of(&watch.pending()[0]).is_some());
        apply(&mut watch, &snapshot(vec![], vec![]));
        assert_eq!(watch.tools, []);
        apply(
            &mut watch,
            &event("turn-item.updated", command("running", "printf lab")),
        );
        assert_eq!(watch.tools.len(), 1);
        apply(
            &mut watch,
            &event("turn-item.updated", command("completed", "printf lab")),
        );
        assert_eq!(watch.tools, []);
    }

    /// A request and a tool that name no provider id are not each other's.
    #[test]
    fn a_request_without_a_provider_id_has_no_tool() {
        let mut watch = watch();
        let mut unnamed = command("running", "printf lab");
        unnamed["nativeItemRef"] = Value::Null;
        let mut asks = request();
        asks["nativeRequestRef"] = Value::Null;
        apply(&mut watch, &snapshot(vec![asks], vec![unnamed]));
        assert_eq!(watch.tools.len(), 1);
        assert_eq!(watch.tool_of(&watch.pending()[0]), None);
    }

    #[test]
    fn an_item_about_another_thread_changes_nothing() {
        let mut watch = TurnWatch::new(ThreadId::new("another"));
        let told = watch.apply(&snapshot(
            vec![request()],
            vec![command("running", "printf lab")],
        ));
        assert!(matches!(told, Err(RequestWatchError::OtherThread { .. })));
        assert_eq!((watch.tools.len(), watch.pending().len()), (0, 0));
    }

    #[test]
    fn what_the_provider_wrote_stays_out_of_debug() {
        let secret = "a-secret-word";
        let items = [
            command("running", secret),
            json!({
                "type": "file_change", "id": "f", "threadId": THREAD, "runId": "r",
                "status": "running", "fileName": secret
            }),
            json!({
                "type": "dynamic_tool", "id": "d", "threadId": THREAD, "runId": null,
                "status": secret, "toolName": secret, "input": { "key": secret }
            }),
            json!({
                "type": "error", "id": "e", "threadId": THREAD, "runId": "r", "status": "failed",
                "failure": { "class": secret, "message": secret, "code": null, "retryable": null }
            }),
        ];
        for value in items {
            let changes = apply(&mut watch(), &event("turn-item.updated", value));
            assert_eq!(changes.len(), 1);
            assert!(!format!("{changes:?}").contains(secret));
        }
    }

    fn error(id: &str, status: &str) -> Value {
        json!({
            "type": "error", "id": id, "threadId": THREAD, "runId": "r", "status": status,
            "title": null,
            "failure": { "class": "provider_error", "message": "m", "code": null, "retryable": null }
        })
    }

    /// The error of a call the provider tries again is `running`, and `completed` once it worked.
    #[test]
    fn only_a_failed_error_is_a_failure() {
        for status in [
            "pending",
            "running",
            "waiting",
            "completed",
            "cancelled",
            "new",
        ] {
            let changes = apply(
                &mut watch(),
                &event("turn-item.updated", error("e", status)),
            );
            assert_eq!(changes.len(), 0, "{status}");
        }
        let changes = apply(
            &mut watch(),
            &event("turn-item.updated", error("e", "failed")),
        );
        assert!(matches!(&changes[..], [TurnChange::Failure(_)]));
        let listed = snapshot(vec![], vec![error("e", "completed"), error("f", "failed")]);
        let failures = apply(&mut watch(), &listed)
            .into_iter()
            .filter(|change| matches!(change, TurnChange::Failure(_)));
        assert_eq!(failures.count(), 1);
    }

    /// It is an error item too, and the run it names may go on.
    #[test]
    fn an_answer_that_may_not_have_arrived_is_no_failure_of_the_run() {
        let item = error("turn-item:runtime-request-delivery-failure:q:1", "failed");
        let changes = apply(&mut watch(), &event("turn-item.updated", item));
        let [TurnChange::AnswerUnconfirmed { request, run_id }] = &changes[..] else {
            panic!("expected one answer")
        };
        assert_eq!(request, &RuntimeRequestId::new("q:1"));
        assert_eq!(run_id, &Some(RunId::new("r")));
    }

    /// What the adapter reads must be there: T3 Code left it out, so the item fails loudly.
    #[test]
    fn a_run_without_a_status_or_a_message_without_streaming_does_not_decode() {
        for (kind, mut payload, field) in [
            ("run.updated", run("running"), "status"),
            ("message.updated", message("hi", true), "streaming"),
        ] {
            payload
                .as_object_mut()
                .map(|fields| fields.remove(field))
                .expect("the field was there");
            let value = json!({
                "kind": "event", "sequence": 7,
                "event": { "id": "e", "threadId": THREAD, "type": kind, "payload": payload }
            });
            assert!(serde_json::from_value::<TurnStreamItem>(value).is_err());
        }
    }
}
