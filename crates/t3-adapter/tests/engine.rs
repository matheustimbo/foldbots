//! `T3Engine`, the broker's engine, against a fake T3 Code socket and a stand-in `t3` command:
//! what it asks and how it reads the answers. The answers are in the shapes the contract suite
//! pins against real servers (`engine_contract` in `contract.rs`).

mod fake;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use broker::{BotId, Engine, EngineError, Launch, ProjectId, Role, Slot, ThreadId};
use fake::*;
use serde_json::{Value, json};
use t3_adapter::T3Client;
use t3_adapter::cli::{MAX_CLI_OUTPUT, T3Cli};
use t3_adapter::command::ModelSelection;
use t3_adapter::engine::T3Engine;
use t3_adapter::ids::ProviderInstanceId;

/// What T3 Code answers a request: a success value or a failure cause.
type Answer = fn(&str, &Value) -> Result<Value, Value>;

/// The requests the fake socket received: tag and payload.
#[derive(Clone, Default)]
struct Asked(Arc<Mutex<Vec<(String, Value)>>>);

impl Asked {
    fn all(&self) -> Vec<(String, Value)> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

async fn socket(answer: Answer) -> (T3Client, Asked) {
    let asked = Asked::default();
    let seen = asked.clone();
    let endpoint = with_socket(move |mut ws| {
        let seen = seen.clone();
        async move {
            while let Some(frame) = receive(&mut ws).await {
                if frame["_tag"] != "Request" {
                    continue;
                }
                let id = frame["id"].as_str().unwrap_or_default().to_owned();
                let tag = frame["tag"].as_str().unwrap_or_default().to_owned();
                let payload = frame["payload"].clone();
                seen.0
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push((tag.clone(), payload.clone()));
                let reply = match answer(&tag, &payload) {
                    Ok(value) => success(&id, value),
                    Err(cause) => json!({ "_tag": "Exit", "requestId": id,
                                          "exit": { "_tag": "Failure", "cause": cause } }),
                };
                send(&mut ws, reply).await;
            }
        }
    })
    .await;
    let client = T3Client::connect(&endpoint, &token())
        .await
        .expect("connect");
    (client, asked)
}

/// A stand-in `t3` that writes its arguments to `args`, one per line, and prints `out`.
fn stand_in(dir: &Path) -> T3Cli {
    let script = dir.join("t3");
    std::fs::write(
        &script,
        "#!/bin/sh\n[ \"$1\" != probe ] || exit 0\n\
         for a in \"$@\"; do echo \"$a\"; done > \"$ARGS_FILE\"\n\
         cat \"$OUT_FILE\"\necho noise >&2\nexit \"$(cat \"$CODE_FILE\" 2>/dev/null || echo 0)\"\n",
    )
    .expect("script");
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .expect("mode");
    // A test thread that forks while this one writes the script keeps it open for writing until
    // the child execs, and running it fails with ETXTBSY until then.
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while let Err(error) = std::process::Command::new(&script).arg("probe").status() {
        assert!(
            error.kind() == std::io::ErrorKind::ExecutableFileBusy
                && std::time::Instant::now() < deadline,
            "the stand-in does not run: {error}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    T3Cli::new(&script, dir)
        .var("ARGS_FILE", dir.join("args"))
        .var("OUT_FILE", dir.join("out"))
        .var("CODE_FILE", dir.join("code"))
}

struct Lab {
    _dir: tempfile::TempDir,
    root: PathBuf,
    engine: T3Engine,
    asked: Asked,
}

impl Lab {
    async fn new(answer: Answer) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().to_owned();
        let (client, asked) = socket(answer).await;
        let runs_as = HashMap::from([(
            BotId::new("green"),
            ModelSelection {
                instance_id: ProviderInstanceId::new("claudeAgent_green"),
                model: "claude-haiku-5-5".into(),
            },
        )]);
        let engine = T3Engine::new(client, stand_in(&root), runs_as);
        Self {
            _dir: dir,
            root,
            engine,
            asked,
        }
    }

    fn prints(&self, out: &[u8]) {
        std::fs::write(self.root.join("out"), out).expect("out");
    }

    fn args(&self) -> Vec<String> {
        std::fs::read_to_string(self.root.join("args"))
            .expect("args")
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).expect("id")
}

fn thread(id: &str) -> ThreadId {
    ThreadId::parse(id).expect("id")
}

fn unused(_: &str, _: &Value) -> Result<Value, Value> {
    Err(json!([{ "_tag": "Die", "defect": "not expected" }]))
}

/// The cause T3 Code 0.1.17 answers `getThreadProjection` for a thread it does not have, as the
/// contract test `engine_contract::a_missing_thread_is_not_found` pins it.
fn not_found(thread: &str) -> Value {
    json!([{ "_tag": "Fail", "error": {
        "_tag": "OrchestrationV2GetThreadProjectionError",
        "cause": {
            "cause": {
                "message": format!("No orchestration projection exists for thread {thread}."),
                "name": "ProjectionStoreThreadNotFoundError",
            },
            "message": format!("Failed to load orchestration projection for thread {thread}."),
            "name": "OrchestratorProjectionError",
        },
        "message": format!("Failed to load orchestration V2 thread {thread}"),
        "threadId": thread,
    } }])
}

fn summary(thread: &str, project: &str) -> Value {
    json!({ "id": thread, "projectId": project, "title": "Lab thread", "archivedAt": null,
            "settledAt": null, "runtimeMode": "full-access" })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listing_reads_the_shape_t3_code_prints() {
    let lab = Lab::new(unused).await;
    lab.prints(
        json!([
            { "threadId": "t-1", "projectId": "p-green", "title": "One", "status": "idle" },
            { "threadId": "../x", "projectId": "p-green", "title": "Not an id" },
            { "threadId": "t-elsewhere", "projectId": "p-blue", "title": "Another project" },
        ])
        .to_string()
        .as_bytes(),
    );
    let listed = lab
        .engine
        .threads(&project("p-green"), Slot::untracked())
        .await
        .expect("listed");
    let shown: Vec<_> = listed
        .iter()
        .map(|t| (t.id.as_str(), t.title.as_str()))
        .collect();
    assert_eq!(shown, [("t-1", "One")]);
    assert_eq!(
        lab.args(),
        [
            "thread",
            "list",
            "--project=p-green",
            "--json",
            "--base-dir"
        ]
        .into_iter()
        .map(str::to_owned)
        .chain([lab.root.display().to_string()])
        .collect::<Vec<_>>()
    );
    assert!(lab.asked.all().is_empty(), "a listing uses no socket call");

    // T3 Code makes no thread without a title (contract: `a_listing_has_the_shape_the_engine_
    // reads`), as a read's summary requires one: an entry without one is not T3 Code's shape.
    for entry in [
        json!({ "threadId": "t-2", "projectId": "p-green", "title": null }),
        json!({ "threadId": "t-3", "projectId": "p-green" }),
    ] {
        lab.prints(json!([entry]).to_string().as_bytes());
        assert_eq!(
            lab.engine
                .threads(&project("p-green"), Slot::untracked())
                .await,
            Err(EngineError),
            "{entry}"
        );
    }
    lab.prints(br#"[{ "projectId": "p-green", "title": "no id" }]"#);
    assert_eq!(
        lab.engine
            .threads(&project("p-green"), Slot::untracked())
            .await,
        Err(EngineError)
    );
    lab.prints(b"{}");
    assert_eq!(
        lab.engine
            .threads(&project("p-green"), Slot::untracked())
            .await,
        Err(EngineError)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listing_past_the_output_bound_fails() {
    let lab = Lab::new(unused).await;
    let mut out = b"[]".to_vec();
    out.resize(MAX_CLI_OUTPUT, b' ');
    lab.prints(&out);
    assert_eq!(
        lab.engine.threads(&project("p"), Slot::untracked()).await,
        Ok(Vec::new())
    );
    out.push(b' ');
    lab.prints(&out);
    assert_eq!(
        lab.engine.threads(&project("p"), Slot::untracked()).await,
        Err(EngineError)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn locating_a_thread_asks_for_no_messages() {
    let lab = Lab::new(|tag, payload| match (tag, payload["threadId"].as_str()) {
        ("orchestration.getThreadProjection", Some("t-1")) => {
            Ok(json!({ "thread": summary("t-1", "p-green"), "messages": [] }))
        }
        (_, Some(missing)) => Err(not_found(missing)),
        _ => unused(tag, payload),
    })
    .await;
    assert_eq!(
        lab.engine.locate(&thread("t-1"), Slot::untracked()).await,
        Ok(Some(project("p-green")))
    );
    assert_eq!(
        lab.engine
            .locate(&thread("t-nowhere"), Slot::untracked())
            .await,
        Ok(None)
    );
    let asked = lab.asked.all();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0].1, json!({ "threadId": "t-1", "fields": [] }));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_t3_codes_not_found_answer_reads_as_no_thread() {
    let lab = Lab::new(|_, payload| match payload["threadId"].as_str() {
        Some("t-missing") => Err(not_found("t-missing")),
        Some("t-other-fail") => {
            let mut cause = not_found("t-other-fail");
            cause[0]["error"]["cause"]["cause"]["name"] = json!("ProjectionStoreUnavailable");
            Err(cause)
        }
        _ => Err(json!([{ "_tag": "Die", "defect": "boom" }])),
    })
    .await;
    assert_eq!(
        lab.engine
            .locate(&thread("t-missing"), Slot::untracked())
            .await,
        Ok(None)
    );
    assert_eq!(
        lab.engine
            .thread(&thread("t-missing"), Slot::untracked())
            .await,
        Ok(None)
    );
    assert_eq!(
        lab.engine
            .locate(&thread("t-other-fail"), Slot::untracked())
            .await,
        Err(EngineError)
    );
    assert_eq!(
        lab.engine.locate(&thread("t-die"), Slot::untracked()).await,
        Err(EngineError)
    );
    assert_eq!(
        lab.engine.thread(&thread("t-die"), Slot::untracked()).await,
        Err(EngineError)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_maps_t3_codes_projection_to_the_ports_view() {
    let lab = Lab::new(|_, _| {
        let message = |role: &str, text: &str| {
            json!({ "id": format!("m-{text}"), "threadId": "t-1", "role": role, "text": text,
                    "createdBy": "user", "creationSource": "web", "attachments": [],
                    "streaming": false })
        };
        Ok(json!({
            "thread": summary("t-1", "p-green"),
            "messages": [message("user", "ask"), message("assistant", "answer"),
                         message("system", "note")],
        }))
    })
    .await;
    let view = lab
        .engine
        .thread(&thread("t-1"), Slot::untracked())
        .await
        .expect("read")
        .expect("found");
    assert_eq!(
        (view.id.as_str(), view.project.as_str(), view.title.as_str()),
        ("t-1", "p-green", "Lab thread")
    );
    let messages: Vec<_> = view
        .messages
        .iter()
        .map(|m| (m.role, m.text.as_str()))
        .collect();
    assert_eq!(
        messages,
        [
            (Role::User, "ask"),
            (Role::Assistant, "answer"),
            (Role::Other, "note")
        ]
    );
    assert_eq!(
        lab.asked.all()[0].1,
        json!({ "threadId": "t-1", "fields": ["messages"] })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_launch_creates_the_thread_then_starts_it_as_the_bot() {
    let lab = Lab::new(|tag, _| match tag {
        "orchestration.dispatchCommand" => Ok(json!({ "sequence": 1 })),
        _ => unused(tag, &Value::Null),
    })
    .await;
    let launch = Launch {
        project: project("p-green"),
        title: Some("Report".into()),
        prompt: "Write it.".into(),
    };
    let id = lab
        .engine
        .launch(&BotId::new("green"), &launch, Slot::untracked())
        .await
        .expect("launched");
    let asked = lab.asked.all();
    let commands: Vec<_> = asked.iter().map(|(_, payload)| payload).collect();
    assert_eq!(commands.len(), 2);
    assert_eq!(
        (&commands[0]["type"], &commands[0]["threadId"]),
        (&json!("thread.create"), &json!(id.as_str()))
    );
    assert_eq!(
        commands[0]["modelSelection"]["instanceId"],
        "claudeAgent_green"
    );
    assert_eq!(
        (&commands[0]["projectId"], &commands[0]["title"]),
        (&json!("p-green"), &json!("Report"))
    );
    assert_eq!(
        (&commands[1]["type"], &commands[1]["text"]),
        (&json!("message.dispatch"), &json!("Write it."))
    );

    // A bot with no instance of its own cannot launch, and nothing is sent.
    assert_eq!(
        lab.engine
            .launch(&BotId::new("blue"), &launch, Slot::untracked())
            .await,
        Err(EngineError)
    );
    assert_eq!(lab.asked.all().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_launch_whose_thread_is_not_created_sends_no_message() {
    let lab =
        Lab::new(|_, _| Err(json!([{ "_tag": "Fail", "error": { "_tag": "Invalid" } }]))).await;
    let launch = Launch {
        project: project("p-green"),
        title: None,
        prompt: "x".into(),
    };
    assert_eq!(
        lab.engine
            .launch(&BotId::new("green"), &launch, Slot::untracked())
            .await,
        Err(EngineError)
    );
    assert_eq!(lab.asked.all().len(), 1);
}

/// The `t3` processes in `pids` that are still alive.
fn alive(pids: &Path) -> usize {
    std::fs::read_to_string(pids)
        .unwrap_or_default()
        .lines()
        .filter(|pid| {
            std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .ok()
                .and_then(|stat| stat.rsplit(") ").next().map(|rest| !rest.starts_with('Z')))
                .unwrap_or(false)
        })
        .count()
}

fn started(pids: &Path) -> usize {
    std::fs::read_to_string(pids)
        .unwrap_or_default()
        .lines()
        .count()
}

/// A bot that hangs up on listing after listing, against a `t3` that ignores SIGTERM, never has
/// more `t3` processes alive than the broker's bound: a hung-up call's process counts until it
/// is gone.
#[tokio::test(flavor = "multi_thread")]
async fn hang_ups_never_leave_more_t3_processes_than_the_bound() {
    use node::ToolsEndpoint;
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let script = root.join("t3");
    std::fs::write(
        &script,
        "#!/bin/sh\n[ \"$1\" != probe ] || exit 0\ntrap '' TERM\n\
         echo $$ >> \"$PIDS_FILE\"\nexec /usr/bin/sleep 300\n",
    )
    .expect("script");
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .expect("mode");
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while let Err(error) = std::process::Command::new(&script).arg("probe").status() {
        assert!(
            error.kind() == std::io::ErrorKind::ExecutableFileBusy
                && std::time::Instant::now() < deadline,
            "the stand-in does not run: {error}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let pids = root.join("pids");
    let cli = T3Cli::new(&script, root).var("PIDS_FILE", &pids);
    let (client, _) = socket(unused).await;
    let engine = T3Engine::new(client, cli, HashMap::new());
    let policy = root.join("policy.json");
    std::fs::write(
        &policy,
        r#"{"format":1,"revision":1,"bots":{"green":{"launch_budget":0,
            "projects":{"p-green":["read"]}}}}"#,
    )
    .expect("policy");
    let (broker, loaded) =
        broker::Broker::open(&policy, engine, broker::Timing::default()).expect("timing");
    loaded.expect("policy loads");
    let green = BotId::new("green");
    let listing = || {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                           "params": { "name": "thread_list", "arguments": {} } });
        http::Request::post("/mcp")
            .header("content-type", "application/json")
            .header("accept", "application/json")
            .body(bytes::Bytes::from(body.to_string()))
            .expect("request")
    };

    let mut most = 0;
    for _ in 0..16 {
        let before = started(&pids);
        let call = broker.call(&green, listing());
        // Hang up once the call's `t3` has started, or take the refusal of a call that never
        // started one.
        tokio::select! {
            _ = call => {}
            () = async {
                while started(&pids) == before {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            } => {}
        }
        most = most.max(alive(&pids));
    }
    // Every process goes, SIGKILL after the grace, before the test ends.
    let gone = std::time::Instant::now() + Duration::from_secs(10);
    while alive(&pids) > 0 && std::time::Instant::now() < gone {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(alive(&pids), 0, "a stopped t3 is still alive");
    assert!(
        most <= broker::MAX_ENGINE_CALLS_PER_BOT,
        "{most} t3 processes alive at once"
    );
    let busy = broker
        .decisions()
        .iter()
        .filter(|d| d.verdict == broker::Verdict::Refused(broker::Reason::Busy))
        .count();
    assert!(busy > 0, "the bound never held a call back");
}

/// T3 Code's settings with an owner's instance that holds fields the adapter does not know, at
/// both levels, and a bot's instance a node registered earlier.
fn settings_with_unknown_fields() -> Value {
    json!({ "providerInstances": {
        "claudeAgent_owner": {
            "driver": "claudeAgent", "enabled": true, "displayName": "The owner's Claude",
            "customOrder": [3, 1],
            "config": { "binaryPath": "/usr/bin/claude", "customModels": ["m-1", "m-2"],
                        "launchArgs": { "nested": [true, null, 1.5] } },
        },
        "claudeAgent_foldbots_blue": {
            "driver": "claudeAgent", "enabled": true,
            "config": { "binaryPath": "/srv/run/blue/provider" },
        },
        "claudeAgent_foldbots_nobinary": { "driver": "claudeAgent", "enabled": true },
    } })
}

fn settings_answer(tag: &str, payload: &Value) -> Result<Value, Value> {
    match tag {
        "server.getSettings" => Ok(settings_with_unknown_fields()),
        "server.updateSettings" => {
            Ok(json!({ "providerInstances": payload["patch"]["providerInstances"] }))
        }
        _ => unused(tag, payload),
    }
}

fn refusing_writes(tag: &str, payload: &Value) -> Result<Value, Value> {
    match tag {
        "server.updateSettings" => Err(json!([{ "_tag": "Fail", "error": { "_tag": "Refused" } }])),
        _ => settings_answer(tag, payload),
    }
}

/// The instances the last `server.updateSettings` wrote.
fn written(asked: &Asked) -> Option<Value> {
    asked
        .all()
        .into_iter()
        .rev()
        .find(|(tag, _)| tag == "server.updateSettings")
        .map(|(_, payload)| payload["patch"]["providerInstances"].clone())
}

/// Registering writes the bot's instance and writes back every other instance with every field
/// it held, those the adapter does not know included, value for value.
#[tokio::test(flavor = "multi_thread")]
async fn registering_keeps_every_field_of_the_owners_instances() {
    use broker::{ProviderStart, Provision};
    let lab = Lab::new(settings_answer).await;
    let program = PathBuf::from("/srv/run/green/provider");
    lab.engine
        .register(&BotId::new("green"), &ProviderStart { program })
        .await
        .expect("registered");
    let written = written(&lab.asked).expect("a write");
    let before = settings_with_unknown_fields()["providerInstances"].clone();
    for id in [
        "claudeAgent_owner",
        "claudeAgent_foldbots_blue",
        "claudeAgent_foldbots_nobinary",
    ] {
        assert_eq!(written[id], before[id], "{id}");
    }
    assert_eq!(
        written["claudeAgent_foldbots_green"],
        json!({ "driver": "claudeAgent", "enabled": true,
                "config": { "binaryPath": "/srv/run/green/provider" } })
    );
}

/// The registrations are the instances named for a bot that have a binary, each with it.
#[tokio::test(flavor = "multi_thread")]
async fn the_registrations_are_the_bots_instances_with_their_program() {
    use broker::Provision;
    let lab = Lab::new(settings_answer).await;
    let listed = lab.engine.registered().await.expect("listed");
    let shown: Vec<(&str, &Path)> = listed
        .iter()
        .map(|(bot, start)| (bot.as_str(), start.program.as_path()))
        .collect();
    assert_eq!(shown, [("blue", Path::new("/srv/run/blue/provider"))]);
}

/// Withdrawing writes every instance back but the bot's, each field kept; withdrawing a bot with
/// no instance writes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn withdrawing_removes_the_bots_instance_alone() {
    use broker::Provision;
    let lab = Lab::new(settings_answer).await;
    lab.engine
        .unregister(&BotId::new("blue"))
        .await
        .expect("withdrawn");
    let mut expected = settings_with_unknown_fields()["providerInstances"].clone();
    expected
        .as_object_mut()
        .expect("instances")
        .remove("claudeAgent_foldbots_blue");
    assert_eq!(written(&lab.asked), Some(expected));

    let lab = Lab::new(settings_answer).await;
    lab.engine
        .unregister(&BotId::new("green"))
        .await
        .expect("nothing to withdraw");
    assert_eq!(written(&lab.asked), None);
}

/// A write T3 Code refuses fails the registration and the withdrawal.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_write_fails_registration_and_withdrawal() {
    use broker::{ProviderStart, Provision};
    let lab = Lab::new(refusing_writes).await;
    let start = ProviderStart {
        program: PathBuf::from("/srv/run/green/provider"),
    };
    assert_eq!(
        lab.engine.register(&BotId::new("green"), &start).await,
        Err(EngineError)
    );
    assert_eq!(
        lab.engine.unregister(&BotId::new("blue")).await,
        Err(EngineError)
    );
}
