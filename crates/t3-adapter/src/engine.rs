//! T3 Code as the broker's engine: the one implementation of [`broker::Engine`].
//!
//! - **Listing** is the first item of `orchestration.subscribeShell`, which holds every thread that T3
//!   Code shows, those of the owner's own projects too, so it stays in this process: the adapter reads the
//!   id, the project and the title of each, and keeps those of the project asked for. A project T3 Code
//!   does not have fails the listing. An archived thread is not in it.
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
//!   instance ever leaves T3 Code's own settings. It shows there under the bot's name ([`shown_as`]),
//!   which the central service tells once it is there, and until then under its id. A name nobody holds is *created*, which T3 Code
//!   refuses if the name was taken meanwhile. A name whose instance starts this node's program is
//!   set again. A name whose instance starts another program is not this node's: registering
//!   refuses and leaves it.
//!   **Withdrawing** removes the bot's instance, only when it starts the program the node names.
//!   T3 Code has no conditional change, so an owner who puts their own instance under a bot's
//!   name between the adapter's read and its set or removal loses it.
//!   **Listing** the registrations reads, of every instance whose id starts with
//!   [`INSTANCE_PREFIX`], its binary alone. The session needs `providers:manage`
//!   besides `orchestration:read` and `orchestration:operate`, and no `settings:write`: a change to an
//!   instance asks for none, and a change to any setting but the instances is then refused.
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
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::time::Instant;

use broker::{
    BotId, Engine, EngineError, EngineVersion, Launch, Message, ProviderStart, Provision, Role,
    Slot, ThreadEntry, ThreadView, ToolServerChannel, Workplace,
};
use private_socket::SocketError;
use serde::Deserialize;
use serde_json::Value;

use crate::client::T3Client;
use crate::command::{
    Command, DispatchMode, InteractionMode, MessageDispatch, ModelSelection, RuntimeMode,
    ThreadCreate,
};
use crate::gate::{Bots, Gate, Registered};
use crate::ids::{CommandId, MessageId, ProjectId, ProviderInstanceId, ThreadId};
use crate::model::{
    self, Actor, CreationSource, EnvironmentDescriptor, ProviderInstance, ProviderInstanceConfig,
    ShellSnapshot, ThreadProjection,
};
use crate::rpc::{
    DispatchCommand, GetSettings, GetThreadProjection, GetThreadSummary, ProviderInstanceMutation,
    SettingsPatch, SubscribeShell, UpdateSettings,
};
use crate::secret::SessionToken;
use crate::{Endpoint, T3Error};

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

/// What a bot's instance is called in T3 Code, so that whoever picks one for a thread of their own sees whose
/// it is. The owner reads it, so it is in their language. That it is a bot's comes first: a name comes from the
/// central service, and none can push it out of sight, or stand for another instance.
pub fn shown_as(name: &str) -> String {
    let plain = |c: char| match c.is_alphanumeric() || c.is_ascii_punctuation() {
        true => c,
        false => ' ',
    };
    let name: String = name.chars().map(plain).take(60).collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    match name.is_empty() {
        true => "FoldBots, só para o bot".to_owned(),
        false => format!("FoldBots, só para o bot: {name}"),
    }
}

pub struct T3Engine {
    /// The connection every call shares. T3 Code closes it when it stops, and the next call makes another.
    client: tokio::sync::Mutex<T3Client>,
    /// When the last try to make another came to nothing.
    failed: std::sync::Mutex<Option<Instant>>,
    /// Where that one goes, and with what. `None` for an engine that was given its connection alone.
    again: Option<(Endpoint, SessionToken)>,
    runs_as: HashMap<BotId, ModelSelection>,
    /// The bots registered now, whom the gate lets through.
    bots: Bots,
    /// The central service's way to T3 Code, while this engine is there.
    _gate: Option<Gate>,
}

impl T3Engine {
    /// `runs_as` names, for each bot, the provider instance built for its confinement and the
    /// model its launched threads use. The session in `client` needs `orchestration:read` and
    /// `orchestration:operate`.
    pub fn new(client: T3Client, runs_as: HashMap<BotId, ModelSelection>) -> Self {
        Self {
            client: client.into(),
            failed: std::sync::Mutex::default(),
            again: None,
            runs_as,
            bots: Bots::default(),
            _gate: None,
        }
    }

    /// The same with the gate of the node whose own folder is `run`, for the bots registered here. It connects
    /// again by itself.
    pub(crate) fn with_gate(
        mut self,
        run: &Path,
        endpoint: Endpoint,
        session: SessionToken,
    ) -> Result<Self, SocketError> {
        self.again = Some((endpoint.clone(), session.clone()));
        self._gate = Some(Gate::open(run, endpoint, session, self.bots.clone())?);
        Ok(self)
    }

    async fn client(&self) -> Result<T3Client, EngineError> {
        let came = Instant::now();
        let mut client = self.client.lock().await;
        if let Some((endpoint, session)) = self.again.as_ref().filter(|_| !client.is_open()) {
            let failed = || self.failed.lock().unwrap_or_else(PoisonError::into_inner);
            // All who waited for one try have what came of it. Each with its own would wait in line.
            if failed().is_some_and(|failed| failed >= came) {
                return Err(EngineError);
            }
            match T3Client::connect(endpoint, session).await {
                Ok(made) => *client = made,
                Err(_) => {
                    *failed() = Some(Instant::now());
                    return Err(EngineError);
                }
            }
        }
        Ok(client.clone())
    }
}

impl Engine for T3Engine {
    async fn threads(
        &self,
        project: &broker::ProjectId,
        slot: Slot,
    ) -> Result<Vec<ThreadEntry>, EngineError> {
        let client = self.client().await?;
        let mut shell = client
            .subscribe_holding(SubscribeShell {}, slot)
            .await
            .map_err(|_| EngineError)?;
        let first = shell.next().await.and_then(Result::ok);
        let all = first.and_then(|item| item.snapshot).ok_or(EngineError)?;
        entries(project, all)
    }

    async fn locate(
        &self,
        thread: &broker::ThreadId,
        slot: Slot,
    ) -> Result<Option<broker::ProjectId>, EngineError> {
        let request = GetThreadSummary::new(ThreadId::new(thread.as_str()));
        let Some(summary) = found(self.client().await?.call_holding(request, slot).await)? else {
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
        match found(self.client().await?.call_holding(request, slot).await)? {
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
        let client = self.client().await?;
        for command in commands(selection, &thread, launch) {
            let dispatch = DispatchCommand {
                command_id: CommandId::random(),
                command,
            };
            client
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
        self.client()
            .await?
            .environment()
            .await
            .map(|environment| known(&environment))
            .map_err(|_| EngineError)
    }

    /// Every call shares the one connection.
    fn descriptors_per_call(&self) -> usize {
        0
    }

    async fn register(
        &self,
        bot: &BotId,
        start: &ProviderStart,
        place: &Workplace,
    ) -> Result<(), EngineError> {
        let instance_id = instance_for(bot);
        let _turn = self.bots.changes.lock().await;
        // Whatever comes of this, what was so before is not any more.
        self.bots.take(instance_id.as_str());
        let held = self.instances().await?.remove(&instance_id);
        let known = held.as_ref().and_then(|held| held["displayName"].as_str());
        let shown = known.map_or_else(|| shown_as(bot.as_str()), str::to_owned);
        // The owner's answer to T3 Code. Without it T3 Code asks again after each start.
        let usage = held
            .as_ref()
            .and_then(|held| held.get("usageAccess").cloned());
        let instance = ProviderInstance {
            driver: BOT_DRIVER.into(),
            enabled: true,
            config: Some(ProviderInstanceConfig {
                binary_path: Some(start.program.clone()),
                ..ProviderInstanceConfig::default()
            }),
            extra: [("displayName".to_owned(), shown.into())]
                .into_iter()
                .chain(usage.map(|usage| ("usageAccess".to_owned(), usage)))
                .collect(),
        };
        let change = match &held {
            None => ProviderInstanceMutation::Create {
                instance_id: instance_id.clone(),
                instance,
            },
            Some(held) if starts(held, start) => ProviderInstanceMutation::Upsert {
                instance_id: instance_id.clone(),
                instance,
            },
            Some(_) => return Err(EngineError),
        };
        change_one(&self.client().await?, change)
            .await
            .map_err(|_| EngineError)?;
        let registered = Registered {
            place: place.clone(),
            program: start.program.clone(),
        };
        self.bots.put(instance_id.as_str(), registered);
        Ok(())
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
        let _turn = self.bots.changes.lock().await;
        self.bots.take(instance_id.as_str());
        match self.instances().await?.get(&instance_id) {
            None => Ok(()),
            Some(held) if starts(held, start) => change_one(
                &self.client().await?,
                ProviderInstanceMutation::Remove { instance_id },
            )
            .await
            .map_err(|_| EngineError),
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

/// Whether an instance is as the node made it, but for how it looks and the owner's answer about usage, which T3 Code
/// asks for each instance and which changes nothing of what runs. Its environment, its folder of settings and its
/// arguments can change what runs there as much as its program can, and so may what T3 Code gets later. A field that
/// is there and says nothing changes nothing.
pub(crate) fn as_made(instance: &Value, program: &Path) -> bool {
    let looks = ["enabled", "displayName", "accentColor", "usageAccess"];
    let empty = |value: &Value| match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(all) => all.is_empty(),
        Value::Object(all) => all.is_empty(),
        _ => false,
    };
    let known = |(name, value): (&String, &Value)| match name.as_str() {
        "driver" => true,
        "config" => value.as_object().is_some_and(|config| {
            let mut all = config.iter();
            all.all(|(name, value)| name == "binaryPath" || empty(value))
        }),
        name => looks.contains(&name) || empty(value),
    };
    program_of(instance).as_deref() == Some(program)
        && instance["driver"] == BOT_DRIVER
        && instance
            .as_object()
            .is_some_and(|all| all.iter().all(known))
}

/// Whether an instance starts the program the node made, which is what makes it the node's.
fn starts(instance: &Value, start: &ProviderStart) -> bool {
    program_of(instance).as_ref() == Some(&start.program)
}

/// Changes one provider instance and names no other.
async fn change_one(client: &T3Client, change: ProviderInstanceMutation) -> crate::Result<()> {
    let update = UpdateSettings {
        patch: SettingsPatch::default(),
        provider_instance_mutation: Some(change),
    };
    client.call(update).await.map(|_| ())
}

/// Shows the instance of a bot under the bot's name, when it is still as the node made it. T3 Code keeps
/// what runs there running.
pub(crate) async fn name_instance(
    client: &T3Client,
    bots: &Bots,
    instance: &str,
    name: &str,
) -> crate::Result<()> {
    let _turn = bots.changes.lock().await;
    let id = ProviderInstanceId::new(instance);
    let Some(bot) = bots.get(instance) else {
        return Ok(());
    };
    let held = client.call(GetSettings {}).await?.provider_instances;
    let ours = held
        .get(&id)
        .filter(|held| as_made(held, &bot.program))
        .and_then(|held| ProviderInstance::deserialize(held).ok());
    let Some(mut instance) = ours else {
        return Ok(());
    };
    let shown = shown_as(name);
    if instance.extra.get("displayName").and_then(Value::as_str) == Some(&shown) {
        return Ok(());
    }
    instance.extra.insert("displayName".into(), shown.into());
    let change = ProviderInstanceMutation::Upsert {
        instance_id: id,
        instance,
    };
    change_one(client, change).await
}

impl T3Engine {
    /// Every provider instance in T3 Code's settings.
    async fn instances(&self) -> Result<BTreeMap<ProviderInstanceId, Value>, EngineError> {
        self.client()
            .await?
            .call(GetSettings {})
            .await
            .map(|settings| settings.provider_instances)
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

/// The threads of `project` among all. An id the broker would not take is left out.
fn entries(
    project: &broker::ProjectId,
    all: ShellSnapshot,
) -> Result<Vec<ThreadEntry>, EngineError> {
    let of_it = |id: &ProjectId| id.as_str() == project.as_str();
    if !all.projects.iter().any(|known| of_it(&known.id)) {
        return Err(EngineError);
    }
    Ok(all
        .threads
        .into_iter()
        .filter(|t| of_it(&t.project_id))
        .filter_map(|t| {
            let id = broker::ThreadId::parse(t.id.as_str()).ok()?;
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

    /// Whose the instance is stands first, and nothing in a name hides it.
    #[test]
    fn a_name_cannot_hide_that_an_instance_is_a_bots() {
        assert_eq!(
            shown_as("Zé da Loja-2"),
            "FoldBots, só para o bot: Zé da Loja-2"
        );
        let blank = "\u{2800}".repeat(54);
        let hidden = shown_as(&format!("Claude{blank}\u{202e}\u{200b}\n x"));
        assert_eq!(hidden, "FoldBots, só para o bot: Claude");
        assert_eq!(shown_as(&blank), "FoldBots, só para o bot");
    }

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
