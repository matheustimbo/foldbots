//! A lab whose provider is a stand-in for Claude Code, and a scene of it: one thread, its stream,
//! and what the stand-in plays there. `tests/support/scripted_claude.sh` says how a play reads.

use std::collections::VecDeque;
use std::fs;
use std::os::unix::fs::PermissionsExt;

use serde_json::{Value, json};
use t3_adapter::command::{
    DispatchMode, InteractionMode, MessageDispatch, ModelSelection, RuntimeMode, ThreadCreate,
};
use t3_adapter::ids::ProjectId;
use t3_adapter::rpc::{CreateProject, SubscribeTurns};
use t3_adapter::turn::{Run, RunStatus, TurnChange, TurnStreamItem, TurnWatch};

use super::super::*;

const SCRIPT: &str = include_str!("../support/scripted_claude.sh");
const INSTANCE: &str = "claude_lab";

pub struct Stage {
    pub lab: Lab,
    pub client: T3Client,
    pub project: ProjectId,
}

fn selection() -> ModelSelection {
    ModelSelection {
        instance_id: ProviderInstanceId::new(INSTANCE),
        model: "claude-opus-5-5".into(),
    }
}

impl Stage {
    pub async fn start(bin: &Binary) -> Stage {
        Stage::start_with(bin, SCRIPT).await
    }

    /// The same, with another stand-in.
    pub async fn start_with(bin: &Binary, stand_in: &str) -> Stage {
        let lab = Lab::start(bin).await;
        let provider = lab.scripted_dir();
        let script = provider.join("claude");
        fs::create_dir_all(provider.join("home")).expect("the provider's home");
        fs::write(&script, stand_in).expect("the stand-in");
        fs::set_permissions(&script, PermissionsExt::from_mode(0o700)).expect("its mode");
        lab.allow_stand_in_instance(INSTANCE);
        let instance = ProviderInstance {
            driver: "claudeAgent".into(),
            enabled: true,
            config: Some(ProviderInstanceConfig {
                binary_path: Some(script),
                home_path: Some(provider.join("home")),
                ..ProviderInstanceConfig::default()
            }),
            extra: serde_json::Map::new(),
        };
        let admin = lab
            .client(&[
                Scope::OrchestrationRead,
                Scope::SettingsWrite,
                Scope::ProvidersManage,
            ])
            .await;
        let instances = BTreeMap::from([(ProviderInstanceId::new(INSTANCE), instance)]);
        within(
            "install the stand-in",
            admin.call(UpdateSettings {
                patch: SettingsPatch {
                    provider_instances: Some(instances),
                },
                ..UpdateSettings::default()
            }),
        )
        .await
        .expect("server.updateSettings");
        let client = lab.operator().await;
        let project = client
            .call(CreateProject {
                project_id: ProjectId::random(),
                command_id: CommandId::random(),
                title: "Stage".into(),
                workspace_root: lab.dir().join("workspace"),
                create_workspace_root_if_missing: true,
                default_model_selection: selection(),
            })
            .await
            .expect("create project");
        Stage {
            lab,
            client,
            project: project.id,
        }
    }

    /// The command that makes `thread`, whose turns act as `mode` says.
    pub fn create(&self, thread: &ThreadId, mode: RuntimeMode) -> Command {
        Command::ThreadCreate(ThreadCreate {
            thread_id: thread.clone(),
            project_id: self.project.clone(),
            title: "Lab thread".into(),
            title_renamed: false,
            model_selection: selection(),
            runtime_mode: mode,
            interaction_mode: InteractionMode::Default,
            branch: None,
            worktree_path: None,
            created_by: Actor::User,
            creation_source: CreationSource::Web,
        })
    }

    /// A new thread whose turns act as `mode` says, with its stream open.
    pub async fn scene(&self, mode: RuntimeMode) -> Scene {
        let thread = ThreadId::random();
        dispatch(&self.client, self.create(&thread, mode)).await;
        self.follow(thread).await
    }

    /// The stream of a thread that is there, from its start.
    pub async fn follow(&self, thread: ThreadId) -> Scene {
        let stream = self
            .client
            .subscribe(SubscribeTurns {
                thread_id: thread.clone(),
            })
            .await
            .expect("subscribe");
        Scene {
            watch: TurnWatch::new(thread.clone()),
            thread,
            stream,
            told: VecDeque::new(),
            runs: Vec::new(),
        }
    }

    /// Restarts T3 Code: stopped as a service is, or killed as in a crash. What was open is gone.
    pub async fn restart(&mut self, crash: bool) {
        if crash {
            self.lab.kill();
        }
        self.lab.restart().await;
        self.client = self.lab.operator().await;
    }

    /// Sends a message to the scene's thread whose turn plays `steps`.
    pub async fn play(&self, scene: &Scene, name: &str, steps: &[String]) -> MessageId {
        let file = self.lab.scripted_dir().join(format!("{name}.play"));
        fs::write(file, steps.join("\n") + "\n").expect("the play");
        self.say(scene, &format!("lab-play:{name}")).await
    }

    pub async fn say(&self, scene: &Scene, text: &str) -> MessageId {
        self.with_files(scene, text, vec![]).await
    }

    pub async fn with_files(
        &self,
        scene: &Scene,
        text: &str,
        attachments: Vec<t3_adapter::model::Attachment>,
    ) -> MessageId {
        let message_id = MessageId::random();
        dispatch(
            &self.client,
            Command::MessageDispatch(MessageDispatch {
                thread_id: scene.thread.clone(),
                message_id: message_id.clone(),
                text: text.into(),
                attachments,
                created_by: Actor::User,
                creation_source: CreationSource::Web,
                dispatch_mode: DispatchMode::StartImmediately,
                fresh_context: None,
                model_selection: None,
            }),
        )
        .await;
        message_id
    }

    /// Lets every play that waits for `name` go on.
    pub fn cue(&self, name: &str) {
        fs::write(self.lab.scripted_dir().join(name), "").expect("the cue");
    }

    /// What the provider was told in answer to the request it made with `id`: the answers, in
    /// order, once there is one.
    pub async fn answers_to(&self, id: &str) -> Vec<Value> {
        let id = format!("ask-{id}");
        within("an answer to the provider", async {
            loop {
                let answers: Vec<Value> = self
                    .lab
                    .scripted_received()
                    .iter()
                    .map(|note| &note["answer"]["response"])
                    .filter(|answer| answer["request_id"] == id.as_str())
                    .map(|answer| answer["response"].clone())
                    .collect();
                if !answers.is_empty() {
                    return answers;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
    }

    /// Ends the lab, and fails if the stand-in kept a credential.
    pub async fn finish(self) {
        let kept = self.lab.scripted_files_holding_a_credential();
        assert!(kept.is_empty(), "the stand-in kept a credential: {kept:?}");
        self.lab.finish().await;
    }
}

pub struct Scene {
    pub thread: ThreadId,
    pub watch: TurnWatch,
    stream: Subscription<TurnStreamItem>,
    told: VecDeque<TurnChange>,
    /// Every run as it was told, in order.
    pub runs: Vec<Run>,
}

impl Scene {
    /// Follows the thread again after a restart, with what the watch knew before it.
    pub async fn reopen(&mut self, stage: &Stage) {
        self.stream = stage.follow(self.thread.clone()).await.stream;
        self.told.clear();
    }

    /// The first change from here on that `pick` takes. The ones before it are gone.
    pub async fn until<T>(
        &mut self,
        what: &str,
        mut pick: impl FnMut(&TurnChange) -> Option<T>,
    ) -> T {
        within(what, async {
            loop {
                while let Some(change) = self.told.pop_front() {
                    if let TurnChange::Run(run) = &change {
                        self.runs.push(run.clone());
                    }
                    if let Some(found) = pick(&change) {
                        return found;
                    }
                }
                let item = self.stream.next().await.expect("stream open");
                let item = item.unwrap_or_else(|e| panic!("an item did not decode: {e}"));
                let Ok(changes) = self.watch.apply(&item) else {
                    panic!("the watch refused an item of its own thread's stream")
                };
                self.told.extend(changes);
            }
        })
        .await
    }

    /// The run `message` started, once it stands at `status`.
    pub async fn run(&mut self, message: &MessageId, status: RunStatus) -> Run {
        let what = format!("a run that is {status:?}");
        self.until(&what, |change| match change {
            TurnChange::Run(run) if &run.message_id == message && run.status == status => {
                Some(run.clone())
            }
            _ => None,
        })
        .await
    }

    /// The provider said something: its turn has begun.
    pub async fn first_words(&mut self) {
        self.until("the turn's first words", |change| {
            matches!(change, TurnChange::Message(m) if m.role == Role::Assistant).then_some(())
        })
        .await;
    }

    /// The next request that says what it asks.
    pub async fn request(&mut self) -> PendingRequest {
        self.until("a request", |change| match change {
            TurnChange::Request(RequestChange::Raised(request))
                if !matches!(request.ask(), Ask::Unread) =>
            {
                Some(request.clone())
            }
            _ => None,
        })
        .await
    }

    /// How the request `id` ended.
    pub async fn end_of(
        &mut self,
        request: &PendingRequest,
    ) -> (Option<RequestStatus>, Option<GivenAnswer>) {
        self.until("the request to end", |change| match change {
            TurnChange::Request(RequestChange::Ended { id, status, answer })
                if id == request.id() =>
            {
                Some((status.clone(), answer.clone()))
            }
            _ => None,
        })
        .await
    }
}

pub fn event(event: Value) -> String {
    json!({
        "type": "stream_event", "event": event, "session_id": "@SESSION@",
        "parent_tool_use_id": null, "uuid": "@UUID@"
    })
    .to_string()
}

fn assistant(id: &str, content: Value) -> String {
    json!({
        "type": "assistant",
        "message": {
            "id": id, "type": "message", "role": "assistant", "model": "lab", "content": content,
            "stop_reason": null, "stop_sequence": null,
            "usage": { "input_tokens": 1, "output_tokens": 1 }
        },
        "parent_tool_use_id": null, "session_id": "@SESSION@", "uuid": "@UUID@"
    })
    .to_string()
}

/// The provider begins a message.
pub fn begins(id: &str) -> Vec<String> {
    vec![
        event(json!({
            "type": "message_start",
            "message": {
                "id": id, "type": "message", "role": "assistant", "model": "lab", "content": [],
                "stop_reason": null, "stop_sequence": null,
                "usage": { "input_tokens": 1, "output_tokens": 1 }
            }
        })),
        event(json!({
            "type": "content_block_start", "index": 0,
            "content_block": { "type": "text", "text": "" }
        })),
    ]
}

/// The message grows by `text`.
pub fn grows(text: &str) -> String {
    event(json!({
        "type": "content_block_delta", "index": 0,
        "delta": { "type": "text_delta", "text": text }
    }))
}

/// The message is whole, and is `text`.
pub fn is_whole(id: &str, text: &str) -> Vec<String> {
    vec![
        says(id, text),
        event(json!({ "type": "content_block_stop", "index": 0 })),
        event(json!({
            "type": "message_delta",
            "delta": { "stop_reason": "end_turn", "stop_sequence": null },
            "usage": { "output_tokens": 5 }
        })),
        event(json!({ "type": "message_stop" })),
    ]
}

/// A whole message at once.
pub fn says(id: &str, text: &str) -> String {
    assistant(id, json!([{ "type": "text", "text": text }]))
}

/// The provider's message that names a tool it is about to use.
pub fn uses(id: &str, tool: &str, input: &Value) -> String {
    let content = json!([{ "type": "tool_use", "id": id, "name": tool, "input": input }]);
    assistant(&format!("message-{id}"), content)
}

/// The provider asks to use a tool. `more` is what else its request holds.
pub fn asks(id: &str, tool: &str, input: &Value, more: Value) -> String {
    let mut request = json!({
        "subtype": "can_use_tool", "tool_name": tool, "display_name": tool, "input": input,
        "tool_use_id": id
    });
    for (key, value) in more.as_object().expect("an object") {
        request[key] = value.clone();
    }
    json!({ "type": "control_request", "request_id": format!("ask-{id}"), "request": request })
        .to_string()
}

/// An app behind a tool server asks, with no tool of its own.
pub fn asks_as_app(id: &str) -> String {
    json!({
        "type": "control_request", "request_id": format!("ask-{id}"),
        "request": {
            "subtype": "elicitation", "mcp_server_name": "lab-app", "message": "May I?",
            "mode": "form", "requested_schema": { "type": "object", "properties": {} }
        }
    })
    .to_string()
}

/// The provider's call to its model failed for the `attempt`th time, and it tries again.
pub fn retries(attempt: u32) -> String {
    json!({
        "type": "system", "subtype": "api_retry", "attempt": attempt, "max_retries": 10,
        "retry_delay_ms": 100, "error_status": 529, "error": "overloaded",
        "session_id": "@SESSION@", "uuid": "@UUID@"
    })
    .to_string()
}

/// What the tool gave back.
pub fn gave(id: &str) -> String {
    json!({
        "type": "user",
        "message": {
            "role": "user",
            "content": [{
                "type": "tool_result", "content": "done", "is_error": false, "tool_use_id": id
            }]
        },
        "parent_tool_use_id": null, "session_id": "@SESSION@", "uuid": "@UUID@"
    })
    .to_string()
}

/// The turn ends, well or with `error`.
pub fn ends(error: Option<&str>) -> String {
    let mut line = json!({
        "type": "result", "subtype": "success", "is_error": false, "duration_ms": 1,
        "duration_api_ms": 1, "num_turns": 1, "stop_reason": "end_turn", "total_cost_usd": 0,
        "usage": { "input_tokens": 1, "output_tokens": 1 }, "modelUsage": {},
        "permission_denials": [], "session_id": "@SESSION@", "uuid": "@UUID@"
    });
    match error {
        None => line["result"] = json!("ok"),
        Some(error) => {
            line["subtype"] = json!("error_during_execution");
            line["is_error"] = json!(true);
            line["errors"] = json!([error]);
        }
    }
    line.to_string()
}

/// The turn ends as Claude Code ends one that was interrupted while a tool was in use.
pub fn is_cut() -> String {
    let mut line: Value = serde_json::from_str(&ends(Some("cut"))).expect("a line");
    line["errors"] = json!([]);
    line["terminal_reason"] = json!("aborted_tools");
    line.to_string()
}

/// A play waits here for an answer to one of the provider's requests.
pub fn waits() -> String {
    "?".into()
}

/// A play waits here for [`Stage::cue`], and the provider reads nothing meanwhile.
pub fn hears_nothing_until(name: &str) -> String {
    format!("={name}")
}

/// A play waits here for [`Stage::cue`].
pub fn on_cue(name: &str) -> String {
    format!("~{name}")
}
