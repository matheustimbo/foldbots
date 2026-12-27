//! What T3 Code answers, reduced to the fields this project reads. Unknown fields are ignored.
//! A declared field that is missing fails the decode, which surfaces as `T3Error::Decode`.

use crate::ids::{
    AttachmentId, EnvironmentId, MessageId, ProjectId, ProviderInstanceId, RunId, ThreadId,
};
use crate::secret::SignedPath;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// A string enum that keeps values it does not know, so one new value in T3 Code does not make a
/// whole projection unreadable.
///
/// With `redacted` first, `Debug` names a known value and hides an unknown one, which is server
/// text. `other: "..."` adds to the documentation of `Other`.
macro_rules! open_enum {
    (redacted $(#[$doc:meta])* $name:ident { $($variant:ident = $wire:literal),* $(,)? } $(other: $other:literal)?) => {
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq, Hash)]
        pub enum $name {
            $($variant,)*
            /// A value this adapter does not know yet. `Debug` does not show it.
            $(#[doc = ""] #[doc = $other])?
            Other(String),
        }

        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                match self {
                    $(Self::$variant => f.write_str(stringify!($variant)),)*
                    Self::Other(_) => f.write_str("Other(<redacted>)"),
                }
            }
        }

        open_enum!(@wire $name { $($variant = $wire),* });
    };
    ($(#[$doc:meta])* $name:ident { $($variant:ident = $wire:literal),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $($variant,)*
            /// A value this adapter does not know yet.
            Other(String),
        }

        open_enum!(@wire $name { $($variant = $wire),* });
    };
    (@wire $name:ident { $($variant:ident = $wire:literal),* }) => {
        impl $name {
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$variant => $wire,)*
                    Self::Other(value) => value,
                }
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = String::deserialize(deserializer)?;
                Ok(match value.as_str() {
                    $($wire => Self::$variant,)*
                    _ => Self::Other(value),
                })
            }
        }
    };
}
pub(crate) use open_enum;

open_enum!(
    /// Who made a message or a thread.
    Actor { User = "user", Agent = "agent", System = "system" }
);
open_enum!(
    /// Which surface a message or a thread came from.
    CreationSource {
        Web = "web",
        Mobile = "mobile",
        Mcp = "mcp",
        Provider = "provider",
        Server = "server",
    }
);
open_enum!(Role { User = "user", Assistant = "assistant", System = "system" });
open_enum!(AttachmentKind { File = "file", Image = "image" });

/// `GET /.well-known/t3/environment`, readable without a session.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentDescriptor {
    pub environment_id: EnvironmentId,
    pub server_version: String,
    pub orchestration_protocol_version: u32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Each instance as JSON, not as a [`ProviderInstance`]: an owner's instance of a shape this
    /// crate does not know must not fail the read. It is for reading only. A number past 64 bits
    /// loses digits here, so an instance the adapter did not write is never sent back.
    pub provider_instances: BTreeMap<ProviderInstanceId, serde_json::Value>,
}

/// One provider instance in T3 Code's settings: a driver and where its binary and home live.
/// Every other field T3 Code holds, at both levels, is kept as it came (`extra`), so writing back
/// an instance read changes none of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInstance {
    pub driver: String,
    pub enabled: bool,
    /// Absent when T3 Code holds none, and written back so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<ProviderInstanceConfig>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInstanceConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_path: Option<PathBuf>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: ProjectId,
}

/// An item of [`SubscribeShell`](crate::rpc::SubscribeShell). Only the first is read.
#[derive(Clone, Debug, Deserialize)]
pub struct ShellItem {
    /// Absent in every item but a snapshot.
    pub snapshot: Option<ShellSnapshot>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ShellSnapshot {
    pub projects: Vec<Project>,
    pub threads: Vec<ShellThread>,
}

/// A thread as the sidebar has it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellThread {
    pub id: ThreadId,
    pub project_id: ProjectId,
    /// Required, as in a read's summary: T3 Code makes no thread without one.
    pub title: String,
}

/// A project as `GET /api/projects` lists it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListedProject {
    pub id: ProjectId,
    /// Its folder, as it resolves.
    pub workspace_root: PathBuf,
    pub deleted_at: Option<String>,
}

/// T3 Code's answer to an accepted command. The same command id always gets the same sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct CommandReceipt {
    pub sequence: u64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadProjection {
    pub thread: ThreadSummary,
    pub messages: Vec<Message>,
}

/// A thread projection read for its summary alone.
#[derive(Clone, Debug, Deserialize)]
pub struct ThreadOnly {
    pub thread: ThreadSummary,
}

/// The provider instance a thread's own selection names.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSelection {
    pub instance_id: ProviderInstanceId,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSummary {
    pub id: ThreadId,
    pub project_id: ProjectId,
    pub title: String,
    /// What its next turns may do without asking: [`RuntimeMode::as_str`] has the names.
    ///
    /// [`RuntimeMode::as_str`]: crate::command::RuntimeMode::as_str
    pub runtime_mode: String,
    pub model_selection: ThreadSelection,
    /// The folder its turns work in, when it is not the project's own.
    #[serde(default)]
    pub worktree_path: Option<PathBuf>,
    /// Whether the title stays as it is: see
    /// [`ThreadCreate::title_renamed`](crate::command::ThreadCreate::title_renamed).
    #[serde(default)]
    pub title_renamed: bool,
    /// Another one each time something of the thread changed.
    pub updated_at: String,
    pub archived_at: Option<String>,
    pub settled_at: Option<String>,
    #[serde(default)]
    pub deleted_at: Option<String>,
    /// The turn that met the usage limit and that T3 Code goes on with by itself once the limit is over, unless
    /// another turn comes before.
    #[serde(default, rename = "limitRecovery", deserialize_with = "goes_on")]
    pub goes_on_after_limit: Option<RunId>,
}

/// Reads any shape, as those of [`Message`] do.
fn goes_on<'de, D: Deserializer<'de>>(value: D) -> Result<Option<RunId>, D::Error> {
    let value = serde_json::Value::deserialize(value)?;
    let run = value["runId"]
        .as_str()
        .filter(|_| value["autoResume"] == true);
    Ok(run.map(RunId::new))
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: MessageId,
    pub thread_id: ThreadId,
    /// The turn the message belongs to, once it has one.
    #[serde(default)]
    pub run_id: Option<RunId>,
    pub role: Role,
    /// The whole text so far.
    pub text: String,
    /// Whether the text still grows. `false` does not say that it is whole: a stop, an error or a
    /// restart cuts it and says `false` too, before the run says how it ended. The message is over
    /// when its run is, and [`RunStatus`](crate::turn::RunStatus) says whether it was cut.
    pub streaming: bool,
    pub created_by: Actor,
    pub creation_source: CreationSource,
    pub attachments: Vec<Attachment>,
    #[serde(default, deserialize_with = "is_true")]
    follows_thread_selection: bool,
    /// It says that a delegated task is over.
    #[serde(default, rename = "delegatedCompletion", deserialize_with = "is_there")]
    of_a_task: bool,
    #[serde(default, rename = "notification", deserialize_with = "is_of_a_monitor")]
    of_a_monitor: bool,
}

// These read any shape: a new one must not hide the message.

fn is_true<'de, D: Deserializer<'de>>(value: D) -> Result<bool, D::Error> {
    Ok(Value::deserialize(value)? == true)
}

fn is_there<'de, D: Deserializer<'de>>(value: D) -> Result<bool, D::Error> {
    Ok(!Value::deserialize(value)?.is_null())
}

fn is_of_a_monitor<'de, D: Deserializer<'de>>(value: D) -> Result<bool, D::Error> {
    Ok(Value::deserialize(value)?["source"]["kind"] == "monitor")
}

impl Message {
    /// Whether its turn, while it waits, begins on the instance the thread is on by then, and not on
    /// the one the turn's record names. So it is with what T3 Code sends by itself, and with what
    /// any client sends behind another turn without naming one.
    pub fn follows_the_thread(&self) -> bool {
        let of_the_provider =
            self.created_by == Actor::Agent && self.creation_source == CreationSource::Provider;
        self.follows_thread_selection || self.of_a_task || self.of_a_monitor && !of_the_provider
    }
}

/// A file on a message. The same shape goes out on `message.dispatch` and comes back in a
/// projection, but T3 Code gives the stored file a new id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    #[serde(rename = "type")]
    pub kind: AttachmentKind,
    pub id: AttachmentId,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SearchResult {
    pub matches: Vec<SearchMatch>,
}

/// One thread that matched, with the message its snippet came from.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchMatch {
    pub thread_id: ThreadId,
    pub project_id: ProjectId,
    #[serde(default)]
    pub message_id: Option<MessageId>,
    pub snippet: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadUrl {
    /// The id to put on the message. T3 Code replaces it when it stores the message.
    pub attachment_id: AttachmentId,
    pub(crate) relative_url: SignedPath,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetUrl {
    pub(crate) relative_url: SignedPath,
}

/// One item of `orchestration.subscribeThread`.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ThreadStreamItem {
    #[serde(rename_all = "camelCase")]
    Snapshot {
        snapshot_sequence: u64,
        projection: ThreadProjection,
    },
    Event {
        sequence: u64,
        event: ThreadEvent,
    },
    /// The snapshot and the events before it have all arrived.
    Synchronized,
    /// An item kind this adapter does not read.
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug)]
pub enum ThreadEvent {
    MessageUpdated(Message),
    /// An event type this adapter does not read.
    Other,
}

impl<'de> Deserialize<'de> for ThreadEvent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(rename = "type")]
            kind: String,
            #[serde(default)]
            payload: serde_json::Value,
        }
        let raw = Raw::deserialize(deserializer)?;
        match raw.kind.as_str() {
            "message.updated" => serde_json::from_value(raw.payload)
                .map(Self::MessageUpdated)
                .map_err(serde::de::Error::custom),
            _ => Ok(Self::Other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_unknown_creation_source_is_kept() {
        let source: CreationSource =
            serde_json::from_value(json!("relay")).unwrap_or(CreationSource::Web);
        assert_eq!(source, CreationSource::Other("relay".into()));
        assert_eq!(serde_json::to_value(&source).ok(), Some(json!("relay")));
    }

    #[test]
    fn a_stream_event_of_an_unknown_type_decodes_as_other() {
        let item: Result<ThreadStreamItem, _> = serde_json::from_value(json!({
            "kind": "event",
            "sequence": 4,
            "event": { "id": "e", "type": "run.updated", "payload": { "anything": 1 } }
        }));
        assert!(matches!(
            item,
            Ok(ThreadStreamItem::Event {
                sequence: 4,
                event: ThreadEvent::Other
            })
        ));
    }

    #[test]
    fn a_message_without_created_by_fails_to_decode() {
        let message = serde_json::from_value::<Message>(json!({
            "id": "m", "threadId": "t", "role": "user", "text": "hi",
            "creationSource": "web", "attachments": [], "streaming": false
        }));
        assert!(message.is_err());
    }
}
