//! Commands for `orchestration.dispatchCommand`, tagged by `type` the way T3 Code reads them.

use crate::ids::{MessageId, ProjectId, ProviderInstanceId, ProviderSessionId, RunId, ThreadId};
use crate::model::{Actor, Attachment, CreationSource};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type")]
pub enum Command {
    #[serde(rename = "thread.create")]
    ThreadCreate(ThreadCreate),
    #[serde(rename = "message.dispatch")]
    MessageDispatch(MessageDispatch),
    #[serde(rename = "thread.stop", rename_all = "camelCase")]
    ThreadStop {
        thread_id: ThreadId,
        /// T3 Code writes it at the turn that this ends, for whoever reads the thread. Without one it writes
        /// "Stopped by user".
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<&'static str>,
    },
    /// Lets the messages go on that a [`ThreadStop`](Self::ThreadStop) holds, in the order they came. T3
    /// Code refuses it for a thread that is archived or deleted.
    #[serde(rename = "queue.resume", rename_all = "camelCase")]
    QueueResume { thread_id: ThreadId },
    /// Ends one run, and what it left in the background. What waits behind it goes on, which
    /// [`ThreadStop`](Self::ThreadStop) would hold. T3 Code refuses it for a run that waits and for
    /// one that is over.
    #[serde(rename = "run.interrupt", rename_all = "camelCase")]
    RunInterrupt { thread_id: ThreadId, run_id: RunId },
    /// How the thread's next turns act. The mode stays with the thread.
    ///
    /// T3 Code refuses it while a turn runs. Making the thread again does not change its mode.
    /// [`ThreadSummary::runtime_mode`](crate::model::ThreadSummary::runtime_mode) says which one a
    /// thread has.
    #[serde(rename = "thread.runtime-mode.set", rename_all = "camelCase")]
    ThreadRuntimeModeSet {
        thread_id: ThreadId,
        runtime_mode: RuntimeMode,
    },
    /// The provider instance and model of the thread itself. A turn T3 Code begins on its own, as
    /// for the notice of a background task, runs there. T3 Code refuses another instance while a
    /// turn runs.
    #[serde(rename = "thread.model-selection.set", rename_all = "camelCase")]
    ThreadModelSelectionSet {
        thread_id: ThreadId,
        model_selection: ModelSelection,
    },
    /// Names the thread. T3 Code then writes no title of its own from its messages: see
    /// [`ThreadCreate::title_renamed`].
    #[serde(rename = "thread.metadata.update", rename_all = "camelCase")]
    ThreadRename { thread_id: ThreadId, title: String },
    /// Whether T3 Code goes on by itself with the thread's last turn once the usage limit is over that it met. T3
    /// Code refuses it for any other turn, and for another time than the one it has for the limit. Where it said
    /// no once, its setting for all threads changes nothing.
    #[serde(rename = "thread.metadata.update", rename_all = "camelCase")]
    ThreadAfterLimit {
        thread_id: ThreadId,
        limit_recovery: AfterLimit,
    },
    /// Takes a message back that waits its turn.
    #[serde(rename = "queued-run.cancel", rename_all = "camelCase")]
    QueuedRunCancel { thread_id: ThreadId, run_id: RunId },
    /// Ends a session of the provider, and what it left in the background. The thread stays, and its next
    /// message begins another session that goes on with it.
    #[serde(rename = "provider-session.detach", rename_all = "camelCase")]
    ProviderSessionDetach {
        thread_id: ThreadId,
        provider_session_id: ProviderSessionId,
    },
    #[serde(rename = "thread.settle", rename_all = "camelCase")]
    ThreadSettle { thread_id: ThreadId },
    #[serde(rename = "thread.archive", rename_all = "camelCase")]
    ThreadArchive { thread_id: ThreadId },
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AfterLimit {
    pub run_id: RunId,
    /// As T3 Code wrote it.
    pub reset_at: String,
    pub auto_resume: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelection {
    pub instance_id: ProviderInstanceId,
    pub model: String,
}

/// What a thread's agent may do without asking the owner.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuntimeMode {
    /// Every command runs, also outside the project's folder. Of those, T3 Code itself refuses
    /// only a removal the provider calls dangerous. The confinement the agent runs in is the only
    /// wall.
    FullAccess,
    Auto,
    AutoAcceptEdits,
    ApprovalRequired,
}

impl RuntimeMode {
    /// The name T3 Code gives it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FullAccess => "full-access",
            Self::Auto => "auto",
            Self::AutoAcceptEdits => "auto-accept-edits",
            Self::ApprovalRequired => "approval-required",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum InteractionMode {
    Default,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadCreate {
    pub thread_id: ThreadId,
    pub project_id: ProjectId,
    pub title: String,
    /// Whether the title is the owner's and stays. Without it T3 Code can write one from the
    /// thread's first messages, and sends them for that to the instance its settings name for
    /// titles, whichever instance the thread runs on.
    pub title_renamed: bool,
    pub model_selection: ModelSelection,
    pub runtime_mode: RuntimeMode,
    pub interaction_mode: InteractionMode,
    pub branch: Option<String>,
    pub worktree_path: Option<PathBuf>,
    pub created_by: Actor,
    pub creation_source: CreationSource,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageDispatch {
    pub thread_id: ThreadId,
    pub message_id: MessageId,
    pub text: String,
    pub attachments: Vec<Attachment>,
    pub created_by: Actor,
    pub creation_source: CreationSource,
    pub dispatch_mode: DispatchMode,
    /// Start a new provider session without the thread's earlier context.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fresh_context: Option<bool>,
    /// The provider instance and model that answer it, whatever the thread names. Without it the
    /// message goes where the thread's own selection points, which any client can change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
}

/// When the message's run starts.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DispatchMode {
    /// Store the message and prepare its run without starting it.
    DeferStart,
    /// Store the message and start its run.
    StartImmediately,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_deferred_message_serializes_as_t3_reads_it() {
        let command = Command::MessageDispatch(MessageDispatch {
            thread_id: ThreadId::new("t"),
            message_id: MessageId::new("m"),
            text: "hi".into(),
            attachments: vec![],
            created_by: Actor::User,
            creation_source: CreationSource::Web,
            dispatch_mode: DispatchMode::DeferStart,
            fresh_context: Some(true),
            model_selection: Some(ModelSelection {
                instance_id: ProviderInstanceId::new("i"),
                model: "m".into(),
            }),
        });
        assert_eq!(
            serde_json::to_value(&command).ok(),
            Some(json!({
                "type": "message.dispatch",
                "threadId": "t",
                "messageId": "m",
                "text": "hi",
                "attachments": [],
                "createdBy": "user",
                "creationSource": "web",
                "dispatchMode": { "type": "defer_start" },
                "freshContext": true,
                "modelSelection": { "instanceId": "i", "model": "m" }
            }))
        );
    }

    #[test]
    fn a_thread_command_serializes_with_its_type() {
        let command = Command::ThreadSettle {
            thread_id: ThreadId::new("t"),
        };
        assert_eq!(
            serde_json::to_value(&command).ok(),
            Some(json!({ "type": "thread.settle", "threadId": "t" }))
        );
    }

    /// The four modes, by the names T3 Code reads.
    #[test]
    fn a_mode_goes_out_by_the_name_t3_reads() {
        for (mode, name) in [
            (RuntimeMode::FullAccess, "full-access"),
            (RuntimeMode::Auto, "auto"),
            (RuntimeMode::AutoAcceptEdits, "auto-accept-edits"),
            (RuntimeMode::ApprovalRequired, "approval-required"),
        ] {
            assert_eq!(mode.as_str(), name);
            let command = Command::ThreadRuntimeModeSet {
                thread_id: ThreadId::new("t"),
                runtime_mode: mode,
            };
            assert_eq!(
                serde_json::to_value(&command).ok(),
                Some(json!({
                    "type": "thread.runtime-mode.set", "threadId": "t", "runtimeMode": name
                }))
            );
        }
    }
}
