//! T3 Code as the broker's engine: the one implementation of [`broker::Engine`].
//!
//! - **Listing** runs `t3 thread list --project=<id> --json`, the project in the same argument so
//!   it never reads as an option. The adapter reads `threadId`, `projectId` and `title` of each
//!   entry and ignores the rest. An entry of another project is left out. An entry with no title
//!   fails the listing, as a read's summary with none fails the read: T3 Code makes no thread
//!   without one. A project T3 Code does not have fails the listing too, and so does output past
//!   [`crate::cli::MAX_CLI_OUTPUT`]. The call's [`broker::Slot`] is held until the command's
//!   process group is gone, so a dropped listing counts against the bot's bound while it is
//!   stopped.
//! - **Socket calls** carry the call's [`broker::Slot`] with their request. The slot is held until
//!   T3 Code's answer to the request arrives, also after the broker dropped the call and the
//!   adapter interrupted the request, or until the connection closes. T3 Code answers an
//!   interrupted request too; one whose answer never comes gives its slot back after the client's
//!   interrupt grace and is counted in [`T3Client::unanswered_interrupts`].
//! - **Locating** a thread is `orchestration.getThreadProjection` with no fields: the thread's
//!   summary, its project among it, and none of its messages. The broker asks this first, so a
//!   thread it refuses has nothing of its content sent to this process.
//! - **Reading** is `orchestration.getThreadProjection` with the messages, asked only for a thread
//!   the broker allowed.
//! - **A thread T3 Code does not have** is `None` for both: T3 Code's not-found answer is read as
//!   such, and every other failure is an [`EngineError`].
//! - **Launching** dispatches `thread.create` on the bot's own provider instance, whose binary is
//!   the bot's confinement launcher, then `message.dispatch` that starts the run. A bot with no
//!   instance in [`T3Engine::new`]'s table cannot launch. If the call is dropped between the two
//!   commands, the thread exists with no message.
//!
//! - **Registering** a bot ([`broker::Provision`]) writes the provider instance
//!   [`instance_for`] names into T3 Code's settings: the `claudeAgent` driver, on, with the
//!   node's program as its binary. T3 Code 0.1.17 takes a change to one instance
//!   ([`ProviderInstanceMutation`]), so the adapter sends that instance alone and no other
//!   instance ever leaves T3 Code's own settings. A name nobody holds is *created*, which T3 Code
//!   refuses if the name was taken meanwhile. A name whose instance starts this node's program is
//!   set again. A name whose instance starts another program is not this node's: registering
//!   refuses and leaves it.
//!   **Withdrawing** removes the bot's instance, only when it starts the program the node names.
//!   T3 Code has no conditional change, so an owner who puts their own instance under a bot's
//!   name between the adapter's read and its set or removal loses it.
//!   **Listing** the registrations reads, of every instance whose id starts with
//!   [`INSTANCE_PREFIX`], its binary alone. The session needs `settings:write` and
//!   `providers:manage` besides `orchestration:read` and `orchestration:operate`.
//! - **The tool servers** T3 Code hands a `claudeAgent` provider are its own, with a bearer token
//!   in its headers, and the owner's. T3 Code 0.1.17 hands them on the provider's standard input,
//!   in a `mcp_set_servers` control request after `initialize`, not in `--mcp-config`, as the
//!   contract suite observes (`the_channel_t3_code_hands_its_tool_servers_by_is_the_one_named`);
//!   so the engine says so ([`Provision::tool_server_channel`]), and the node's launcher keeps
//!   them from a confined provider there
//!   (`two_bots_run_at_once_on_the_real_engine_each_in_its_jail`).
//!
//! - **The version** ([`Provision::version`]) is what the server says at
//!   `/.well-known/t3/environment`: tested for those of [`TESTED_VERSIONS`], known not to work with
//!   another orchestration protocol than [`ORCHESTRATION_PROTOCOL`], and untested otherwise.
//!
//! The shapes read here are pinned against the stable T3 Code by the contract suite
//! (`engine_contract` in `tests/contract.rs`).
//!
//! # A known limit
//!
//! T3 Code answers a locate for a thread it has and for one it does not with the same single
//! call, but the two take its own different paths (a projection read against a not-found error),
//! and the adapter cannot make their timing equal. Closing that would need a T3 Code call that
//! answers in constant time whether a thread exists, or a listing of a project's thread ids the
//! adapter could cache; no such call exists in 0.1.17.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use broker::{
    BotId, Engine, EngineError, EngineVersion, Launch, Message, ProviderStart, Provision, Role,
    Slot, ThreadEntry, ThreadView, ToolServerChannel,
};
use serde::Deserialize;
use serde_json::Value;

use crate::T3Error;
use crate::cli::T3Cli;
use crate::client::T3Client;
use crate::command::{
    Command, DispatchMode, InteractionMode, MessageDispatch, ModelSelection, RuntimeMode,
    ThreadCreate,
};
use crate::ids::{CommandId, MessageId, ProjectId, ProviderInstanceId, ThreadId};
use crate::model::{
    self, Actor, CreationSource, EnvironmentDescriptor, ProviderInstance, ProviderInstanceConfig,
    ThreadProjection,
};
use crate::rpc::{
    DispatchCommand, GetSettings, GetThreadProjection, GetThreadSummary, ProviderInstanceMutation,
    SettingsPatch, UpdateSettings,
};

/// The title of a launched thread whose bot gave none.
pub const DEFAULT_TITLE: &str = "Delegated work";

/// The driver of every bot's provider instance: the only provider kind a confined bot runs.
pub const BOT_DRIVER: &str = "claudeAgent";

/// What every bot's instance id starts with. No other instance's does, so the instances
/// [`Provision::registered`] lists are those [`Provision::register`] wrote, by any node; the
/// node tells its own apart by their program.
pub const INSTANCE_PREFIX: &str = "claudeAgent_foldbots_";

/// The provider instance that runs `bot`'s threads: `claudeAgent_foldbots_<bot>`.
pub fn instance_for(bot: &BotId) -> ProviderInstanceId {
    ProviderInstanceId::new(format!("{INSTANCE_PREFIX}{bot}"))
}

/// The T3 Code versions the contract suite ran confined bots on
/// (`two_bots_run_at_once_on_the_real_engine_each_in_its_jail`). `COMPAT.md` lists every version
/// the adapter itself was run against.
pub const TESTED_VERSIONS: [&str; 1] = ["0.1.17"];

/// The one orchestration protocol this adapter speaks.
pub const ORCHESTRATION_PROTOCOL: u32 = 2;

/// The most descriptors one call holds in this process: a listing's command, with its two pipes
/// read here, and while it spawns, both ends of each, standard input's `/dev/null`, the spawn's
/// own error pipe and the child's handle. Socket calls share one connection.
pub const CLI_DESCRIPTORS: usize = 8;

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
    async fn threads(
        &self,
        project: &broker::ProjectId,
        slot: Slot,
    ) -> Result<Vec<ThreadEntry>, EngineError> {
        // One argument, so the id can never be read as an option of its own.
        let project_arg = format!("--project={project}");
        let args = ["thread", "list", project_arg.as_str(), "--json"];
        let stdout = self
            .cli
            .stdout("thread list", &args, slot)
            .await
            .map_err(|_| EngineError)?;
        entries(project, &stdout)
    }

    async fn locate(
        &self,
        thread: &broker::ThreadId,
        slot: Slot,
    ) -> Result<Option<broker::ProjectId>, EngineError> {
        let request = GetThreadSummary::new(ThreadId::new(thread.as_str()));
        let Some(summary) = found(self.client.call_holding(request, slot).await)? else {
            return Ok(None);
        };
        broker::ProjectId::parse(summary.thread.project_id.as_str())
            .map(Some)
            .map_err(|_| EngineError)
    }

    async fn thread(
        &self,
        thread: &broker::ThreadId,
        slot: Slot,
    ) -> Result<Option<ThreadView>, EngineError> {
        let request = GetThreadProjection::messages(ThreadId::new(thread.as_str()));
        match found(self.client.call_holding(request, slot).await)? {
            Some(projection) => view(projection).map(Some),
            None => Ok(None),
        }
    }

    async fn launch(
        &self,
        bot: &BotId,
        launch: &Launch,
        slot: Slot,
    ) -> Result<broker::ThreadId, EngineError> {
        let selection = self.runs_as.get(bot).ok_or(EngineError)?;
        let thread = ThreadId::random();
        for command in commands(selection, &thread, launch) {
            let dispatch = DispatchCommand {
                command_id: CommandId::random(),
                command,
            };
            self.client
                .call_holding(dispatch, slot.clone())
                .await
                .map_err(|_| EngineError)?;
        }
        broker::ThreadId::parse(thread.as_str()).map_err(|_| EngineError)
    }
}

impl Provision for T3Engine {
    fn tool_server_channel(&self) -> ToolServerChannel {
        ToolServerChannel::StandardInput
    }

    async fn version(&self) -> Result<EngineVersion, EngineError> {
        self.client
            .environment()
            .await
            .map(|environment| known(&environment))
            .map_err(|_| EngineError)
    }

    fn descriptors_per_call(&self) -> usize {
        CLI_DESCRIPTORS
    }

    async fn register(&self, bot: &BotId, start: &ProviderStart) -> Result<(), EngineError> {
        let instance_id = instance_for(bot);
        let instance = ProviderInstance {
            driver: BOT_DRIVER.into(),
            enabled: true,
            config: Some(ProviderInstanceConfig {
                binary_path: Some(start.program.clone()),
                ..ProviderInstanceConfig::default()
            }),
            extra: serde_json::Map::new(),
        };
        let change = match self.instances().await?.get(&instance_id) {
            None => ProviderInstanceMutation::Create {
                instance_id,
                instance,
            },
            Some(held) if starts(held, start) => ProviderInstanceMutation::Upsert {
                instance_id,
                instance,
            },
            Some(_) => return Err(EngineError),
        };
        self.change(change).await
    }

    async fn registered(&self) -> Result<Vec<(BotId, ProviderStart)>, EngineError> {
        Ok(self
            .instances()
            .await?
            .iter()
            .filter_map(|(id, held)| {
                let bot = id.as_str().strip_prefix(INSTANCE_PREFIX)?;
                let program = program_of(held).unwrap_or_default();
                Some((BotId::new(bot), ProviderStart { program }))
            })
            .collect())
    }

    async fn unregister(&self, bot: &BotId, start: &ProviderStart) -> Result<(), EngineError> {
        let instance_id = instance_for(bot);
        match self.instances().await?.get(&instance_id) {
            None => Ok(()),
            Some(held) if starts(held, start) => {
                self.change(ProviderInstanceMutation::Remove { instance_id })
                    .await
            }
            Some(_) => Err(EngineError),
        }
    }
}

/// What is known of the version a server says it is.
pub(crate) fn known(environment: &EnvironmentDescriptor) -> EngineVersion {
    let version = environment.server_version.clone();
    let protocol = environment.orchestration_protocol_version;
    if protocol != ORCHESTRATION_PROTOCOL {
        return EngineVersion::Incompatible {
            version,
            why: format!(
                "it speaks orchestration protocol {protocol}, and this adapter speaks \
                 {ORCHESTRATION_PROTOCOL} alone"
            ),
        };
    }
    if TESTED_VERSIONS.contains(&version.as_str()) {
        EngineVersion::Tested(version)
    } else {
        EngineVersion::Untested(version)
    }
}

/// The program an instance starts, if it names one.
pub(crate) fn program_of(instance: &Value) -> Option<PathBuf> {
    instance["config"]["binaryPath"].as_str().map(PathBuf::from)
}

/// Whether an instance starts the program the node made, which is what makes it the node's.
fn starts(instance: &Value, start: &ProviderStart) -> bool {
    program_of(instance).as_ref() == Some(&start.program)
}

impl T3Engine {
    /// Every provider instance in T3 Code's settings.
    async fn instances(&self) -> Result<BTreeMap<ProviderInstanceId, Value>, EngineError> {
        self.client
            .call(GetSettings {})
            .await
            .map(|settings| settings.provider_instances)
            .map_err(|_| EngineError)
    }

    /// Changes one provider instance and names no other.
    async fn change(&self, change: ProviderInstanceMutation) -> Result<(), EngineError> {
        self.client
            .call(UpdateSettings {
                patch: SettingsPatch::default(),
                provider_instance_mutation: Some(change),
            })
            .await
            .map(|_| ())
            .map_err(|_| EngineError)
    }
}

/// A thread projection's answer, with T3 Code's answer for a thread it does not have read as
/// `None`. Every other failure is an [`EngineError`].
fn found<T>(answer: crate::Result<T>) -> Result<Option<T>, EngineError> {
    match answer {
        Ok(value) => Ok(Some(value)),
        Err(T3Error::Rejected { cause, .. }) if thread_not_found(&cause) => Ok(None),
        Err(_) => Err(EngineError),
    }
}

/// T3 Code 0.1.17's cause for `getThreadProjection` of a thread it does not have, as the contract
/// suite pins it: one `Fail` whose error is `OrchestrationV2GetThreadProjectionError`, caused by a
/// `ProjectionStoreThreadNotFoundError`.
pub(crate) fn thread_not_found(cause: &Value) -> bool {
    why_not_read(cause).is_some_and(|why| why["cause"]["name"] == NO_THREAD)
}

/// The same for a thread that was deleted: the cause stands one level higher.
pub(crate) fn thread_deleted(cause: &Value) -> bool {
    why_not_read(cause).is_some_and(|why| why["name"] == NO_THREAD)
}

const NO_THREAD: &str = "ProjectionStoreThreadNotFoundError";

/// What caused the one failure of a `getThreadProjection`.
fn why_not_read(cause: &Value) -> Option<&Value> {
    let [failure] = cause.as_array().map(Vec::as_slice).unwrap_or_default() else {
        return None;
    };
    let error = &failure["error"];
    let of_the_read =
        failure["_tag"] == "Fail" && error["_tag"] == "OrchestrationV2GetThreadProjectionError";
    of_the_read.then_some(&error["cause"])
}

/// One entry of `t3 thread list --json`, as T3 Code 0.1.17 prints it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    thread_id: String,
    project_id: String,
    /// Required, as in a read's summary: T3 Code makes no thread without one.
    title: String,
}

/// The entries of `t3 thread list --json` in `project`. An id the broker would not take, or an
/// entry of another project, is left out.
fn entries(project: &broker::ProjectId, stdout: &[u8]) -> Result<Vec<ThreadEntry>, EngineError> {
    let listed: Vec<Listed> = serde_json::from_slice(stdout).map_err(|_| EngineError)?;
    Ok(listed
        .into_iter()
        .filter(|t| t.project_id == project.as_str())
        .filter_map(|t| {
            let id = broker::ThreadId::parse(&t.thread_id).ok()?;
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
            title_renamed: true,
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
            model_selection: None,
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::ProviderInstanceId;
    use serde_json::{Value, json};

    /// A version the contract suite ran confined bots on is tested, any other is not, a nightly of
    /// the same number and a later one among them. Another orchestration protocol is one the
    /// adapter does not speak, whatever the version.
    #[test]
    fn a_version_is_tested_untested_or_known_not_to_work() {
        let known = |version: &str, protocol: u32| {
            super::known(
                &serde_json::from_value(json!({
                    "environmentId": "e", "serverVersion": version,
                    "orchestrationProtocolVersion": protocol,
                }))
                .expect("a descriptor"),
            )
        };
        assert_eq!(known("0.1.17", 2), EngineVersion::Tested("0.1.17".into()));
        for version in [
            "0.1.18",
            "0.1.170",
            "0.1.17-nightly.1",
            "0.1.16",
            "",
            "v0.1.17",
        ] {
            assert_eq!(known(version, 2), EngineVersion::Untested(version.into()));
        }
        for protocol in [1, 3] {
            let EngineVersion::Incompatible { version, why } = known("0.1.17", protocol) else {
                panic!("protocol {protocol} passes");
            };
            assert_eq!(version, "0.1.17");
            assert!(why.contains(&format!("protocol {protocol}")), "{why}");
        }
    }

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
        // Without it T3 Code can send the prompt to another instance, for a title.
        assert_eq!(create["titleRenamed"], true);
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
}
