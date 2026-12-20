//! T3 Code as the broker's engine: the one implementation of [`broker::Engine`].
//!
//! - **Listing** runs `t3 thread list --project <id> --json`, the call the proof used. The
//!   adapter reads `id` and `title` of each entry and ignores the rest.
//! - **Locating** a thread is `orchestration.getThreadProjection` with no fields: the thread's
//!   summary, its project among it, and none of its messages. The broker asks this first, so a
//!   thread it refuses has nothing of its content loaded into this process.
//! - **Reading** is `orchestration.getThreadProjection` with the messages, asked only for a thread
//!   the broker allowed. Any error, a thread T3 Code does not have among them, reaches the broker
//!   as [`EngineError`], which it refuses the same way as a thread it does not reach.
//! - **Launching** dispatches `thread.create` on the bot's own provider instance, whose binary is
//!   the bot's confinement launcher, then `message.dispatch` that starts the run. A bot with no
//!   instance in [`T3Engine::new`]'s table cannot launch. If the call is dropped between the two
//!   commands, the thread exists with no message.
//!
//! None of this is checked against a real T3 Code server in the unit that added it: the listing's
//! output shape and `start_immediately` come from the proof's lab, which ran against 0.1.17 and a
//! 0.1.16 nightly.

use std::collections::HashMap;

use broker::{BotId, Engine, EngineError, Launch, Message, Role, ThreadEntry, ThreadView};
use serde::Deserialize;

use crate::cli::T3Cli;
use crate::client::T3Client;
use crate::command::{
    Command, DispatchMode, InteractionMode, MessageDispatch, ModelSelection, RuntimeMode,
    ThreadCreate,
};
use crate::ids::{CommandId, MessageId, ProjectId, ThreadId};
use crate::model::{self, Actor, CreationSource, ThreadProjection};
use crate::rpc::{DispatchCommand, GetThreadProjection, GetThreadSummary};

/// The title of a launched thread whose bot gave none.
pub const DEFAULT_TITLE: &str = "Delegated work";

pub struct T3Engine {
    client: T3Client,
    cli: T3Cli,
    runs_as: HashMap<BotId, ModelSelection>,
}

impl T3Engine {
    /// `runs_as` names, for each bot, the provider instance built for its confinement and the
    /// model its launched threads use. The session in `client` needs `orchestration:read` and
    /// `orchestration:operate`; `cli` points at the same T3 Code profile.
    pub fn new(client: T3Client, cli: T3Cli, runs_as: HashMap<BotId, ModelSelection>) -> Self {
        Self {
            client,
            cli,
            runs_as,
        }
    }
}

impl Engine for T3Engine {
    async fn threads(&self, project: &broker::ProjectId) -> Result<Vec<ThreadEntry>, EngineError> {
        let args = ["thread", "list", "--project", project.as_str(), "--json"];
        let stdout = self
            .cli
            .stdout("thread list", &args)
            .await
            .map_err(|_| EngineError)?;
        entries(&stdout)
    }

    async fn locate(
        &self,
        thread: &broker::ThreadId,
    ) -> Result<Option<broker::ProjectId>, EngineError> {
        let request = GetThreadSummary::new(ThreadId::new(thread.as_str()));
        let summary = self.client.call(request).await.map_err(|_| EngineError)?;
        broker::ProjectId::parse(summary.thread.project_id.as_str())
            .map(Some)
            .map_err(|_| EngineError)
    }

    async fn thread(&self, thread: &broker::ThreadId) -> Result<Option<ThreadView>, EngineError> {
        let request = GetThreadProjection::messages(ThreadId::new(thread.as_str()));
        let projection = self.client.call(request).await.map_err(|_| EngineError)?;
        view(projection).map(Some)
    }

    async fn launch(&self, bot: &BotId, launch: &Launch) -> Result<broker::ThreadId, EngineError> {
        let selection = self.runs_as.get(bot).ok_or(EngineError)?;
        let thread = ThreadId::random();
        for command in commands(selection, &thread, launch) {
            let dispatch = DispatchCommand {
                command_id: CommandId::random(),
                command,
            };
            self.client.call(dispatch).await.map_err(|_| EngineError)?;
        }
        broker::ThreadId::parse(thread.as_str()).map_err(|_| EngineError)
    }
}

#[derive(Deserialize)]
struct Listed {
    id: String,
    title: String,
}

/// The entries of `t3 thread list --json`. An id the broker would not take is left out.
fn entries(stdout: &[u8]) -> Result<Vec<ThreadEntry>, EngineError> {
    let listed: Vec<Listed> = serde_json::from_slice(stdout).map_err(|_| EngineError)?;
    Ok(listed
        .into_iter()
        .filter_map(|t| {
            let id = broker::ThreadId::parse(&t.id).ok()?;
            Some(ThreadEntry { id, title: t.title })
        })
        .collect())
}

fn view(projection: ThreadProjection) -> Result<ThreadView, EngineError> {
    let thread = projection.thread;
    let parse_err = |_| EngineError;
    Ok(ThreadView {
        id: broker::ThreadId::parse(thread.id.as_str()).map_err(parse_err)?,
        project: broker::ProjectId::parse(thread.project_id.as_str()).map_err(parse_err)?,
        title: thread.title,
        messages: projection
            .messages
            .into_iter()
            .map(|m| Message {
                role: match m.role {
                    model::Role::User => Role::User,
                    model::Role::Assistant => Role::Assistant,
                    _ => Role::Other,
                },
                text: m.text,
            })
            .collect(),
    })
}

/// The two commands of a launch: the thread on the bot's own instance, then its first message.
fn commands(selection: &ModelSelection, thread: &ThreadId, launch: &Launch) -> [Command; 2] {
    [
        Command::ThreadCreate(ThreadCreate {
            thread_id: thread.clone(),
            project_id: ProjectId::new(launch.project.as_str()),
            title: launch.title.clone().unwrap_or_else(|| DEFAULT_TITLE.into()),
            model_selection: selection.clone(),
            runtime_mode: RuntimeMode::FullAccess,
            interaction_mode: InteractionMode::Default,
            branch: None,
            worktree_path: None,
            created_by: Actor::User,
            creation_source: CreationSource::Web,
        }),
        Command::MessageDispatch(MessageDispatch {
            thread_id: thread.clone(),
            message_id: MessageId::random(),
            text: launch.prompt.clone(),
            attachments: Vec::new(),
            created_by: Actor::User,
            creation_source: CreationSource::Web,
            dispatch_mode: DispatchMode::StartImmediately,
            fresh_context: None,
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::ProviderInstanceId;
    use serde_json::{Value, json};

    #[test]
    fn a_launch_creates_the_thread_on_the_bots_own_instance_and_starts_it() {
        let selection = ModelSelection {
            instance_id: ProviderInstanceId::new("claudeAgent_green"),
            model: "claude-haiku-5-5".into(),
        };
        let launch = Launch {
            project: broker::ProjectId::parse("p-green").expect("id"),
            title: None,
            prompt: "Write the file.".into(),
        };
        let [create, start] = commands(&selection, &ThreadId::new("t1"), &launch);
        let create = serde_json::to_value(&create).expect("json");
        let start = serde_json::to_value(&start).expect("json");
        assert_eq!(
            (&create["type"], &create["projectId"], &create["title"]),
            (
                &json!("thread.create"),
                &json!("p-green"),
                &json!(DEFAULT_TITLE)
            )
        );
        assert_eq!(
            create["modelSelection"],
            json!({ "instanceId": "claudeAgent_green", "model": "claude-haiku-5-5" })
        );
        assert_eq!(create["runtimeMode"], "full-access");
        assert_eq!(create["worktreePath"], Value::Null);
        assert_eq!(
            (&start["type"], &start["threadId"], &start["text"]),
            (
                &json!("message.dispatch"),
                &json!("t1"),
                &json!("Write the file.")
            )
        );
        assert_eq!(
            start["dispatchMode"],
            json!({ "type": "start_immediately" })
        );
    }

    #[test]
    fn a_listing_keeps_the_ids_the_broker_takes() {
        let stdout = br#"[{"id":"4f1c2a9e-0b7d-4c55-9f3e-1a2b3c4d5e6f","title":"A","extra":1},
                         {"id":"../x","title":"B"}]"#;
        let listed = entries(stdout).expect("entries");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].title, "A");
        assert_eq!(entries(b"{}"), Err(EngineError));
    }
}
