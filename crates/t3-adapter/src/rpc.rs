//! One type per T3 Code call. The payload type names its tag and the shape of its answer, so a
//! new call is a new type and never a new branch in the client.

use crate::command::{Command, ModelSelection};
use crate::ids::{
    AttachmentId, CommandId, ProjectId, ProviderInstanceId, QuestionId, RuntimeRequestId, ThreadId,
};
use crate::model::{
    AssetUrl, AttachmentKind, CommandReceipt, Project, ProviderInstance, SearchResult, Settings,
    ShellItem, ThreadOnly, ThreadProjection, ThreadStreamItem, UploadUrl,
};
use crate::requests::{
    Answer, ApprovalDecision, FreeText, PendingRequest, PendingRequests, RequestStreamItem,
};
use crate::turn::{ThreadTurns, ThreadWork, TurnStreamItem};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// A call that answers once.
///
/// A decode failure of `Response` reaches the caller as [`crate::T3Error::Decode`], which may end
/// up in a log. A hand-written `Deserialize` for it must not put text it read from the server in
/// an error message.
pub trait Rpc: Serialize {
    const TAG: &'static str;
    type Response: DeserializeOwned + Send + 'static;
}

/// A call that answers with a stream of items.
///
/// The rule on [`Rpc::Response`] holds for `Item` too.
pub trait StreamRpc: Serialize {
    const TAG: &'static str;
    type Item: DeserializeOwned + Send + 'static;
}

#[derive(Debug, Default, Serialize)]
pub struct GetSettings {}

impl Rpc for GetSettings {
    const TAG: &'static str = "server.getSettings";
    type Response = Settings;
}

/// A settings write. `patch` replaces each field it names whole, the list of provider instances
/// too. `provider_instance_mutation` changes one instance and leaves the rest of the list.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSettings {
    pub patch: SettingsPatch,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_instance_mutation: Option<ProviderInstanceMutation>,
}

/// A change to one provider instance, which T3 Code applies under its own lock on the settings.
#[derive(Debug, Serialize)]
#[serde(
    tag = "operation",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ProviderInstanceMutation {
    /// Fails when an instance has this id.
    Create {
        instance_id: ProviderInstanceId,
        instance: ProviderInstance,
    },
    /// Sets the instance, whatever is there.
    Upsert {
        instance_id: ProviderInstanceId,
        instance: ProviderInstance,
    },
    Remove {
        instance_id: ProviderInstanceId,
    },
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_instances: Option<BTreeMap<ProviderInstanceId, ProviderInstance>>,
}

impl Rpc for UpdateSettings {
    const TAG: &'static str = "server.updateSettings";
    type Response = Settings;
}

/// `projects.mutate` with `project.create`.
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename = "project.create", rename_all = "camelCase")]
pub struct CreateProject {
    pub project_id: ProjectId,
    pub command_id: CommandId,
    pub title: String,
    pub workspace_root: PathBuf,
    pub create_workspace_root_if_missing: bool,
    pub default_model_selection: ModelSelection,
}

impl Rpc for CreateProject {
    const TAG: &'static str = "projects.mutate";
    type Response = Project;
}

/// The caller supplies the command id. Sending the same id again returns the first receipt and
/// changes nothing.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DispatchCommand {
    pub command_id: CommandId,
    #[serde(flatten)]
    pub command: Command,
}

impl Rpc for DispatchCommand {
    const TAG: &'static str = "orchestration.dispatchCommand";
    type Response = CommandReceipt;
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GetThreadProjection {
    thread_id: ThreadId,
    fields: [&'static str; 1],
}

impl GetThreadProjection {
    /// The thread and its messages.
    pub fn messages(thread_id: ThreadId) -> Self {
        Self {
            thread_id,
            fields: ["messages"],
        }
    }
}

impl Rpc for GetThreadProjection {
    const TAG: &'static str = "orchestration.getThreadProjection";
    type Response = ThreadProjection;
}

/// The thread's summary alone: its project and title, with none of its messages.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GetThreadSummary {
    thread_id: ThreadId,
    fields: [&'static str; 0],
}

impl GetThreadSummary {
    pub fn new(thread_id: ThreadId) -> Self {
        Self {
            thread_id,
            fields: [],
        }
    }
}

impl Rpc for GetThreadSummary {
    const TAG: &'static str = "orchestration.getThreadProjection";
    type Response = ThreadOnly;
}

/// How the turns of a thread stand, and the sessions its provider has open for it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GetThreadWork {
    thread_id: ThreadId,
    fields: [&'static str; 2],
}

impl GetThreadWork {
    pub fn new(thread_id: ThreadId) -> Self {
        Self {
            thread_id,
            fields: ["runs", "providerSessions"],
        }
    }
}

/// The threads and projects T3 Code shows in its sidebar, those of every project, and then each change.
/// The first item holds them all.
#[derive(Debug, Serialize)]
pub struct SubscribeShell {}

impl StreamRpc for SubscribeShell {
    const TAG: &'static str = "orchestration.subscribeShell";
    type Item = ShellItem;
}

impl Rpc for GetThreadWork {
    const TAG: &'static str = "orchestration.getThreadProjection";
    type Response = ThreadWork;
}

/// How each turn of a thread stands or ended, and the messages.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GetThreadTurns {
    thread_id: ThreadId,
    fields: [&'static str; 2],
}

impl GetThreadTurns {
    pub fn new(thread_id: ThreadId) -> Self {
        Self {
            thread_id,
            fields: ["runs", "messages"],
        }
    }
}

impl Rpc for GetThreadTurns {
    const TAG: &'static str = "orchestration.getThreadProjection";
    type Response = ThreadTurns;
}

/// The requests a thread waits on, each with what it asks.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GetPendingRequests {
    thread_id: ThreadId,
    fields: [&'static str; 2],
}

impl GetPendingRequests {
    pub fn new(thread_id: ThreadId) -> Self {
        Self {
            thread_id,
            fields: ["runtimeRequests", "turnItems"],
        }
    }
}

impl Rpc for GetPendingRequests {
    const TAG: &'static str = "orchestration.getThreadProjection";
    type Response = PendingRequests;
}

/// `runtime-request.respond`: an answer to a pending request. Only the request makes one, with
/// [`PendingRequest::decide`], [`PendingRequest::decline_with_feedback`], or
/// [`PendingRequest::answer`], so it holds an answer the request offered. That guards against a
/// mistake in the calling code, not against code that means to send something else: see
/// [`PendingRequest`].
///
/// Sending the same value again is a retry: it carries the same command id.
#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "type",
    rename = "runtime-request.respond",
    rename_all = "camelCase"
)]
pub struct RespondToRequest {
    command_id: CommandId,
    thread_id: ThreadId,
    request_id: RuntimeRequestId,
    #[serde(flatten)]
    reply: Reply,
}

/// What goes to the agent: a decision for an approval, or answers keyed by question.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum Reply {
    Decision {
        decision: ApprovalDecision,
        #[serde(skip_serializing_if = "Option::is_none")]
        feedback: Option<FreeText>,
    },
    Answers {
        answers: BTreeMap<QuestionId, Answer>,
    },
}

impl RespondToRequest {
    pub(crate) fn new(request: &PendingRequest, reply: Reply) -> Self {
        Self {
            command_id: CommandId::random(),
            thread_id: request.thread_id().clone(),
            request_id: request.id().clone(),
            reply,
        }
    }

    pub fn command_id(&self) -> &CommandId {
        &self.command_id
    }

    /// Sends the answer under `command_id`, an id the caller keeps, so that the same answer sent
    /// again, by this value or by another made later, stays one answer.
    ///
    /// Keep one id for one answer to one request. T3 Code looks only at the id, also after a
    /// restart, and gives a second command under it the outcome of the first:
    ///
    /// - Another decision succeeds, and only the first one counts.
    /// - An answer to another request of the thread succeeds, and that request goes on waiting.
    /// - Once an answer was refused, every later one is, a good one too:
    ///   [`RequestRefusal::RefusedBefore`](crate::requests::RequestRefusal::RefusedBefore).
    ///   After a refusal, send under a new id.
    ///
    /// So a success does not say that this answer counted. The `answer` of
    /// [`RequestChange::Ended`](crate::requests::RequestChange::Ended) says which one did.
    #[must_use]
    pub fn with_command_id(self, command_id: CommandId) -> Self {
        Self { command_id, ..self }
    }
}

impl Rpc for RespondToRequest {
    const TAG: &'static str = "orchestration.dispatchCommand";
    type Response = CommandReceipt;
}

/// `thread.user-input.dismiss`: puts a question aside without an answer. T3 Code allows it only
/// for a question whose run goes on without it ([`ResponseCapability::Message`]). Made only by
/// [`PendingRequest::dismiss`], which refuses the rest first.
///
/// [`ResponseCapability::Message`]: crate::requests::ResponseCapability::Message
#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "type",
    rename = "thread.user-input.dismiss",
    rename_all = "camelCase"
)]
pub struct DismissRequest {
    command_id: CommandId,
    thread_id: ThreadId,
    request_id: RuntimeRequestId,
}

impl DismissRequest {
    pub(crate) fn new(request: &PendingRequest) -> Self {
        Self {
            command_id: CommandId::random(),
            thread_id: request.thread_id().clone(),
            request_id: request.id().clone(),
        }
    }

    pub fn command_id(&self) -> &CommandId {
        &self.command_id
    }

    /// Sends the dismiss under `command_id`, as [`RespondToRequest::with_command_id`] does, and
    /// with the same rules for the id.
    #[must_use]
    pub fn with_command_id(self, command_id: CommandId) -> Self {
        Self { command_id, ..self }
    }
}

impl Rpc for DismissRequest {
    const TAG: &'static str = "orchestration.dispatchCommand";
    type Response = CommandReceipt;
}

/// A snapshot of the thread, then each change as an event.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscribeThread {
    pub thread_id: ThreadId,
}

impl StreamRpc for SubscribeThread {
    const TAG: &'static str = "orchestration.subscribeThread";
    type Item = ThreadStreamItem;
}

/// The thread stream, read for its requests. Feed each item to a
/// [`RequestWatch`](crate::requests::RequestWatch). It is the same stream as [`SubscribeThread`],
/// so a caller that wants messages too opens both.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscribeRequests {
    pub thread_id: ThreadId,
}

impl StreamRpc for SubscribeRequests {
    const TAG: &'static str = "orchestration.subscribeThread";
    type Item = RequestStreamItem;
}

/// The thread stream, read for whole turns, requests included. Feed each item to a
/// [`TurnWatch`](crate::turn::TurnWatch). It is the same stream as [`SubscribeThread`] and
/// [`SubscribeRequests`], and holds what both read.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscribeTurns {
    pub thread_id: ThreadId,
}

impl StreamRpc for SubscribeTurns {
    const TAG: &'static str = "orchestration.subscribeThread";
    type Item = TurnStreamItem;
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchThreads {
    pub query: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_ids: Option<Vec<ProjectId>>,
}

impl Rpc for SearchThreads {
    const TAG: &'static str = "orchestration.searchThreads";
    type Response = SearchResult;
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateUploadUrl {
    #[serde(rename = "type")]
    pub kind: AttachmentKind,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: u64,
}

impl Rpc for CreateUploadUrl {
    const TAG: &'static str = "attachments.createUploadUrl";
    type Response = UploadUrl;
}

#[derive(Debug, Serialize)]
pub struct CreateAssetUrl {
    pub resource: AssetResource,
}

#[derive(Debug, Serialize)]
#[serde(tag = "_tag", rename_all = "camelCase")]
pub enum AssetResource {
    #[serde(rename_all = "camelCase")]
    Attachment {
        attachment_id: AttachmentId,
        disposition: Disposition,
    },
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Disposition {
    Attachment,
    Inline,
}

impl Rpc for CreateAssetUrl {
    const TAG: &'static str = "assets.createUrl";
    type Response = AssetUrl;
}
