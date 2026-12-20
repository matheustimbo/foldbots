//! One type per T3 Code call. The payload type names its tag and the shape of its answer, so a
//! new call is a new type and never a new branch in the client.

use crate::command::{Command, ModelSelection};
use crate::ids::{AttachmentId, CommandId, ProjectId, ProviderInstanceId, ThreadId};
use crate::model::{
    AssetUrl, AttachmentKind, CommandReceipt, Project, ProviderInstance, SearchResult, Settings,
    ThreadProjection, ThreadStreamItem, UploadUrl,
};
use crate::requests::PendingRequests;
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

#[derive(Debug, Serialize)]
pub struct UpdateSettings {
    pub patch: SettingsPatch,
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
