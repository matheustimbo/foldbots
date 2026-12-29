//! `T3Engine`, the broker's engine, against real T3 Code servers: the shapes its unit tests
//! (`tests/integration/engine.rs`) assume.

use std::collections::HashMap;

use broker::{BotId, Engine, Launch, Slot};
use t3_adapter::T3Engine;
use t3_adapter::ids::ProjectId;
use t3_adapter::model::ThreadOnly;
use t3_adapter::rpc::{CreateProject, GetThreadSummary};

use super::*;

fn engine(client: T3Client) -> T3Engine {
    T3Engine::new(client, HashMap::from([(BotId::new("green"), model())]))
}

fn port_project(project: &ProjectId) -> broker::ProjectId {
    broker::ProjectId::parse(project.as_str()).expect("a T3 Code project id is a port id")
}

fn port_thread(thread: &ThreadId) -> broker::ThreadId {
    broker::ThreadId::parse(thread.as_str()).expect("a T3 Code thread id is a port id")
}

/// A thread's summary as T3 Code sends it, every field kept.
#[derive(serde::Deserialize)]
struct RawThread {
    thread: serde_json::Value,
    messages: Vec<serde_json::Value>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RawSummary {
    thread_id: ThreadId,
    fields: [&'static str; 0],
}

impl Rpc for RawSummary {
    const TAG: &'static str = "orchestration.getThreadProjection";
    type Response = RawThread;
}

async fn raw_summary(client: &T3Client, thread: &ThreadId) -> RawThread {
    client
        .call(RawSummary {
            thread_id: thread.clone(),
            fields: [],
        })
        .await
        .expect("the summary")
}

/// The first item of `orchestration.subscribeShell` holds the project's threads in the shape the
/// engine reads, and the engine lists those alone. T3 Code answers the interrupt that ends it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_listing_has_the_shape_the_engine_reads() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let client = lab.operator().await;
        let (project, first) = project_and_thread(&lab, &client).await;
        let second = new_thread(&client, &project).await;
        let other = client
            .call(CreateProject {
                project_id: ProjectId::random(),
                command_id: CommandId::random(),
                title: "Elsewhere".into(),
                workspace_root: lab.dir().join("elsewhere"),
                create_workspace_root_if_missing: true,
                default_model_selection: model(),
            })
            .await
            .expect("a second project");
        let elsewhere = new_thread(&client, &other.id).await;
        let reader = lab.operator().await;
        let engine = engine(reader.clone());

        let listed = engine
            .threads(&port_project(&project), Slot::untracked())
            .await
            .expect("the listing reads");
        let mut ids: Vec<&str> = listed.iter().map(|t| t.id.as_str()).collect();
        ids.sort_unstable();
        let mut expected = vec![first.as_str(), second.as_str()];
        expected.sort_unstable();
        assert_sent!(ids, expected, "the listed thread ids");
        assert!(!ids.contains(&elsewhere.as_str()));
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        assert_eq!(reader.unanswered_interrupts(), 0);
        assert!(
            listed.iter().all(|t| t.title == "Lab thread"),
            "the listed titles are not the threads' titles"
        );

        // A project T3 Code does not have is not one with no thread: the listing fails.
        let nowhere = port_project(&ProjectId::random());
        assert!(
            engine.threads(&nowhere, Slot::untracked()).await.is_err(),
            "a listing of a project T3 Code does not have did not fail"
        );

        // A thread cannot be made without a title, so a listing's title is never empty or
        // missing through this API.
        let untitled = client
            .call(DispatchCommand {
                command_id: CommandId::random(),
                command: Command::ThreadCreate(t3_adapter::command::ThreadCreate {
                    thread_id: ThreadId::random(),
                    project_id: project.clone(),
                    title: String::new(),
                    title_renamed: false,
                    model_selection: model(),
                    runtime_mode: t3_adapter::command::RuntimeMode::FullAccess,
                    interaction_mode: t3_adapter::command::InteractionMode::Default,
                    branch: None,
                    worktree_path: None,
                    created_by: t3_adapter::model::Actor::User,
                    creation_source: t3_adapter::model::CreationSource::Web,
                }),
            })
            .await;
        assert!(untitled.is_err(), "T3 Code made a thread with no title");
        lab.finish().await;
    })
    .await;
}

/// A thread T3 Code does not have: `getThreadProjection` fails with the cause the engine reads
/// as not found, and the engine answers `None` for both its lookups.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_missing_thread_is_not_found() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let client = lab.operator().await;
        let missing = ThreadId::random();
        let answer = client.call(GetThreadSummary::new(missing.clone())).await;
        let Err(T3Error::Rejected { cause, .. }) = &answer else {
            panic!("a missing thread answered {}", outcome(&answer));
        };
        let failure = &cause[0];
        assert_sent!(cause.as_array().map(Vec::len), Some(1), "the causes");
        assert_sent!(failure["_tag"], "Fail", "the cause's tag");
        assert_sent!(
            failure["error"]["_tag"],
            "OrchestrationV2GetThreadProjectionError",
            "the error's tag"
        );
        assert_sent!(
            failure["error"]["cause"]["cause"]["name"],
            "ProjectionStoreThreadNotFoundError",
            "the error's root cause"
        );

        let engine = engine(client);
        let missing = port_thread(&missing);
        assert!(matches!(
            engine.locate(&missing, Slot::untracked()).await,
            Ok(None)
        ));
        assert!(matches!(
            engine.thread(&missing, Slot::untracked()).await,
            Ok(None)
        ));
        lab.finish().await;
    })
    .await;
}

/// Locating answers the thread's project with no message; reading answers the messages.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn locating_answers_the_project_and_no_message() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let client = lab.operator().await;
        let (project, thread) = project_and_thread(&lab, &client).await;
        let text = marker("located");
        dispatch(&client, Command::MessageDispatch(deferred(&thread, &text))).await;

        let raw = raw_summary(&client, &thread).await;
        assert!(raw.messages.is_empty(), "the summary carried messages");
        assert_sent!(
            raw.thread["projectId"],
            project.as_str(),
            "the summary's project"
        );
        let _: ThreadOnly = client
            .call(GetThreadSummary::new(thread.clone()))
            .await
            .expect("the summary reads");

        let engine = engine(client);
        let located = engine
            .locate(&port_thread(&thread), Slot::untracked())
            .await;
        assert!(matches!(located, Ok(Some(ref p)) if *p == port_project(&project)));
        let view = engine
            .thread(&port_thread(&thread), Slot::untracked())
            .await
            .expect("the read")
            .expect("the thread");
        assert!(
            view.messages
                .iter()
                .any(|m| m.text == text && m.role == broker::Role::User)
        );
        lab.finish().await;
    })
    .await;
}

/// A launch, as far as a lab without a provider lets it go: T3 Code takes both commands, the
/// thread exists in the project on the bot's instance, and its first message is the prompt. The
/// run that message starts finds no provider binary, so it stops there, before any model call.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_launch_creates_the_thread_and_its_first_message() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let client = lab.operator().await;
        let (project, _) = project_and_thread(&lab, &client).await;
        let engine = engine(lab.operator().await);
        let prompt = marker("launched");
        let launch = Launch {
            project: port_project(&project),
            title: Some("Delegated".into()),
            prompt: prompt.clone(),
        };
        let launched = engine
            .launch(&BotId::new("green"), &launch, Slot::untracked())
            .await
            .expect("the launch");
        assert!(matches!(
            engine.locate(&launched, Slot::untracked()).await,
            Ok(Some(ref p)) if *p == launch.project
        ));
        let thread = ThreadId::new(launched.as_str());
        let stored = projection(&client, &thread).await;
        assert_sent!(stored.thread.title, "Delegated", "the launched title");
        // It runs on the bot's own provider instance, with the bot's model.
        let raw = raw_summary(&client, &thread).await;
        assert_sent!(
            raw.thread["modelSelection"],
            json!({ "instanceId": model().instance_id.as_str(), "model": model().model }),
            "the launched thread's model selection"
        );
        assert_sent!(
            raw.thread["providerInstanceId"],
            model().instance_id.as_str(),
            "the launched thread's provider instance"
        );
        let first = stored
            .messages
            .iter()
            .find(|m| m.text == prompt)
            .expect("the prompt is the thread's message");
        assert_sent!(first.role, Role::User, "the prompt's role");
        dispatch(
            &client,
            Command::ThreadStop {
                thread_id: thread,
                reason: None,
            },
        )
        .await;

        // A launch with no title gets the engine's.
        let untitled = engine
            .launch(
                &BotId::new("green"),
                &Launch {
                    title: None,
                    ..launch
                },
                Slot::untracked(),
            )
            .await
            .expect("the untitled launch");
        let untitled = ThreadId::new(untitled.as_str());
        let stored = projection(&client, &untitled).await;
        assert_sent!(
            stored.thread.title,
            t3_adapter::engine::DEFAULT_TITLE,
            "an untitled launch's title"
        );
        dispatch(
            &client,
            Command::ThreadStop {
                thread_id: untitled,
                reason: None,
            },
        )
        .await;
        lab.finish().await;
    })
    .await;
}

/// An owner's instance as an owner may have written it. T3 Code 0.1.17 orders the top level its
/// own way, drops keys there it does not know and refuses a wrong type there, but holds `config`
/// as written, so the odd things sit there. Keys in an odd order, `null` fields, a 20-digit
/// integer, and `binaryPath` and `homePath` as numbers, which the adapter's own instance type
/// refuses.
const OWNERS: &str = r#"{"driver":"claudeAgent","enabled":true,"config":{"zeta":null,"homePath":7,"count":98765432109876543210,"binaryPath":-1,"customModels":["lab-model-b",null,"lab-model-a"],"alpha":{"z":1,"a":null}}}"#;

/// [`OWNERS`] as T3 Code 0.1.17 holds it: the same bytes but the integer, which it rounds as a
/// JavaScript number on its own first read. It still has 20 digits and is past a `u64`, so a
/// decoder into `serde_json::Value` would write it back as a float.
const OWNERS_HELD: &str = r#""claudeAgent_owner":{"driver":"claudeAgent","enabled":true,"config":{"zeta":null,"homePath":7,"count":98765432109876540000,"binaryPath":-1,"customModels":["lab-model-b",null,"lab-model-a"],"alpha":{"z":1,"a":null}}}"#;

/// A change to a setting that this project never makes.
#[derive(serde::Serialize)]
struct OtherSetting(serde_json::Value);

impl t3_adapter::rpc::Rpc for OtherSetting {
    const TAG: &'static str = "server.updateSettings";
    type Response = serde_json::Value;
}

/// The rights of the node's session.
const REGISTER: &[Scope] = &[
    Scope::OrchestrationRead,
    Scope::OrchestrationOperate,
    Scope::ProvidersManage,
];

/// A plain instance that starts `program`.
/// The same under the name T3 Code shows it by.
fn shown(
    mut instance: t3_adapter::model::ProviderInstance,
    name: &str,
) -> t3_adapter::model::ProviderInstance {
    let name = t3_adapter::engine::shown_as(name);
    instance.extra.insert("displayName".into(), name.into());
    instance
}

fn starting(program: &std::path::Path) -> t3_adapter::model::ProviderInstance {
    t3_adapter::model::ProviderInstance {
        driver: "claudeAgent".into(),
        enabled: true,
        config: Some(t3_adapter::model::ProviderInstanceConfig {
            binary_path: Some(program.to_owned()),
            ..Default::default()
        }),
        extra: serde_json::Map::new(),
    }
}

/// Whether the settings T3 Code sends hold the owner's instance byte for byte. Read on a raw
/// socket, before any decoder.
async fn holds_the_owners(lab: &Lab) -> bool {
    let mut socket = lab.raw_socket(&[Scope::OrchestrationRead]).await;
    call_as_text(&mut socket, 1, "server.getSettings", "{}")
        .await
        .contains(OWNERS_HELD)
}

/// `server.updateSettings` in T3 Code 0.1.17 takes a change to one provider instance. `create`
/// fails over an id that exists, `upsert` and `remove` touch the instance they name, and every
/// other instance stays. A `patch` is no way to do it: it replaces the list whole.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_change_to_one_provider_instance_leaves_the_others() {
    use t3_adapter::ids::ProviderInstanceId;
    use t3_adapter::rpc::{ProviderInstanceMutation as Change, SettingsPatch, UpdateSettings};
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let admin = lab.client(REGISTER).await;
        let id = |name: &str| ProviderInstanceId::new(format!("claudeAgent_{name}"));
        let one = starting(&lab.dir().join("none/one"));
        let two = starting(&lab.dir().join("none/two"));
        let change = |change| UpdateSettings {
            provider_instance_mutation: Some(change),
            ..UpdateSettings::default()
        };
        let create = |name: &str, instance: &t3_adapter::model::ProviderInstance| {
            change(Change::Create {
                instance_id: id(name),
                instance: instance.clone(),
            })
        };
        admin.call(create("a", &one)).await.expect("create a");
        let held = admin.call(create("b", &one)).await.expect("create b");
        assert_sent!(typed(&held, &id("a")), Some(one.clone()), "a, b created");
        assert_sent!(typed(&held, &id("b")), Some(one.clone()), "b, created");

        assert!(
            matches!(
                admin.call(create("a", &two)).await,
                Err(T3Error::Rejected { .. })
            ),
            "T3 Code created an instance over one that exists"
        );
        let upsert = change(Change::Upsert {
            instance_id: id("b"),
            instance: two.clone(),
        });
        let held = admin.call(upsert).await.expect("upsert b");
        assert_sent!(typed(&held, &id("a")), Some(one.clone()), "a, b changed");
        assert_sent!(typed(&held, &id("b")), Some(two.clone()), "b, changed");

        let remove = change(Change::Remove {
            instance_id: id("b"),
        });
        let held = admin.call(remove).await.expect("remove b");
        assert_sent!(typed(&held, &id("a")), Some(one), "a, b removed");
        assert_sent!(typed(&held, &id("b")), None, "b, removed");

        let patch = SettingsPatch {
            provider_instances: Some(std::collections::BTreeMap::from([(id("b"), two)])),
        };
        let held = admin
            .call(UpdateSettings {
                patch,
                ..UpdateSettings::default()
            })
            .await
            .expect("a patch");
        assert_sent!(typed(&held, &id("a")), None, "a, left out of a patch");
        lab.finish().await;
    })
    .await;
}

/// Registering a bot writes its own provider instance, whose binary is the program the node
/// made, and leaves the owner's instance as T3 Code holds it, byte for byte, through a
/// registration, one made again, a refused one and the withdrawal.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn registering_a_bot_writes_its_instance_and_keeps_the_owners() {
    use broker::{ProviderStart, Provision};
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let mut socket = lab
            .raw_socket(&[
                Scope::OrchestrationRead,
                Scope::SettingsWrite,
                Scope::ProvidersManage,
            ])
            .await;
        let payload =
            format!(r#"{{"patch":{{"providerInstances":{{"claudeAgent_owner":{OWNERS}}}}}}}"#);
        call_as_text(&mut socket, 1, "server.updateSettings", &payload).await;
        drop(socket);
        assert!(
            holds_the_owners(&lab).await,
            "T3 Code does not hold the owner's instance as this test expects"
        );

        let client = lab.client(REGISTER).await;
        // Its rights are for the instances, and for no other setting.
        let other = serde_json::json!({ "patch": { "threadGroupsEnabled": true } });
        let changed = client.call(OtherSetting(other)).await;
        assert!(changed.is_err(), "it changed a setting");
        let engine = engine(client);
        let green = BotId::new("green");
        let start = ProviderStart {
            program: lab.dir().join("run/green/provider"),
        };
        for again in ["first", "again"] {
            engine
                .register(&green, &start, &broker::Workplace::walled(lab.dir()))
                .await
                .expect("register");
            assert!(holds_the_owners(&lab).await, "the owner's, {again}");
        }
        let reader = lab.client(&[Scope::OrchestrationRead]).await;
        let read = reader
            .call(t3_adapter::rpc::GetSettings {})
            .await
            .expect("server.getSettings");
        assert_sent!(
            typed(&read, &t3_adapter::engine::instance_for(&green)),
            Some(shown(starting(&start.program), "green")),
            "the bot's instance"
        );

        let elsewhere = ProviderStart {
            program: lab.dir().join("elsewhere/green/provider"),
        };
        assert!(
            engine
                .register(&green, &elsewhere, &broker::Workplace::walled(lab.dir()))
                .await
                .is_err(),
            "a registration over an instance that starts another program"
        );
        assert!(
            engine.unregister(&green, &elsewhere).await.is_err(),
            "a withdrawal of an instance that starts another program"
        );
        assert_sent!(
            engine.registered().await.expect("the registrations"),
            vec![(green.clone(), start.clone())],
            "the registrations"
        );
        assert!(holds_the_owners(&lab).await, "the owner's, after refusals");

        engine.unregister(&green, &start).await.expect("withdrawn");
        assert_sent!(
            engine.registered().await.expect("the registrations"),
            Vec::new(),
            "the registrations after the withdrawal"
        );
        assert!(
            holds_the_owners(&lab).await,
            "the owner's, after withdrawal"
        );
        lab.finish().await;
    })
    .await;
}

/// The tool servers T3 Code hands a bot's provider, observed. A stand-in for the provider,
/// registered as a bot's program, notes its arguments and its standard input, and answers T3
/// Code's `initialize` control request so the turn goes on. The engine must say how T3 Code
/// hands them: in an argument only when nothing came on standard input. Header values are
/// compared, never shown.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn the_channel_t3_code_hands_its_tool_servers_by_is_the_one_named() {
    use broker::{ProviderStart, Provision, ToolServerChannel};
    use t3_adapter::command::ModelSelection;
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let client = lab.client(REGISTER).await;
        let seen = lab.dir().join("stand-in");
        std::fs::create_dir_all(&seen).expect("a folder");
        let program = seen.join("provider");
        // `--version` answers as a provider would. Any other start notes its arguments, each
        // ending in a NUL, answers the first line of its input (T3 Code's `initialize`) with a
        // success, and notes all its input for 15 s, in files named by its process id. Shell
        // builtins and absolute paths only: T3 Code chooses the provider's search path. The
        // input goes to the background `cat` through descriptor 3, because dash gives a
        // background command `/dev/null` as its input before `<&0` is applied.
        let script = format!(
            "#!/bin/sh\n\
             for a in \"$@\"; do [ \"$a\" = --version ] && {{ echo '2.1.347 (Claude Code)'; exit 0; }}; done\n\
             for a in \"$@\"; do printf '%s\\0' \"$a\"; done > '{d}/argv.$$'\n\
             IFS= read -r first; printf '%s\\n' \"$first\" > '{d}/stdin.$$'\n\
             id=$(printf '%s' \"$first\" | /usr/bin/sed -n 's/.*\"request_id\":\"\\([^\"]*\\)\".*/\\1/p')\n\
             printf '{{\"type\":\"control_response\",\"response\":{{\"subtype\":\"success\",\"request_id\":\"%s\",\"response\":{{\"commands\":[],\"models\":[]}}}}}}\\n' \"$id\"\n\
             exec 3<&0\n\
             /usr/bin/cat <&3 >> '{d}/stdin.$$' & /usr/bin/sleep 15; kill $! 2>/dev/null\n\
             : > '{d}/done.$$'\nexit 1\n",
            d = seen.display()
        );
        std::fs::write(&program, script).expect("the stand-in");
        std::fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .expect("its mode");
        let green = BotId::new("green");
        let selection = ModelSelection {
            instance_id: t3_adapter::engine::instance_for(&green),
            model: "claude-opus-5-5".into(),
        };
        lab.allow_stand_in_instance(selection.instance_id.as_str());
        let engine = T3Engine::new(client, HashMap::from([(green.clone(), selection)]));
        engine
            .register(&green, &ProviderStart { program: program.clone() }, &broker::Workplace::walled(lab.dir()))
            .await
            .expect("register");
        let operator = lab.operator().await;
        let (project, _) = project_and_thread(&lab, &operator).await;
        let launch = Launch {
            project: port_project(&project),
            title: Some("Observed".into()),
            prompt: "Say ok.".into(),
        };
        let launched = engine.launch(&green, &launch, Slot::untracked()).await;
        let done = |seen: &std::path::Path| {
            std::fs::read_dir(seen)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("done."))
                .map(|e| e.file_name().to_string_lossy()["done.".len()..].to_owned())
                .collect::<Vec<_>>()
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
        while done(&seen).is_empty() && std::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        let pids = done(&seen);
        assert!(
            !pids.is_empty(),
            "T3 Code started no turn of the bot's provider (launch {})",
            if launched.is_ok() { "accepted" } else { "refused" }
        );
        let mut in_argument = Vec::new();
        let mut on_stdin = Vec::new();
        let mut secrets = Vec::new();
        let mut stdin_all = Vec::new();
        for pid in &pids {
            let argv: Vec<String> = std::fs::read(seen.join(format!("argv.{pid}")))
                .unwrap_or_default()
                .split(|b| *b == 0)
                .filter(|a| !a.is_empty())
                .map(|a| String::from_utf8_lossy(a).into_owned())
                .collect();
            let mut configs = Vec::new();
            for (at, arg) in argv.iter().enumerate() {
                if let Some(value) = arg.strip_prefix("--mcp-config=") {
                    configs.push(value.to_owned());
                } else if arg == "--mcp-config" {
                    configs.extend(argv[at + 1..].iter().take_while(|a| !a.starts_with('-')).cloned());
                }
            }
            for config in configs {
                let value: serde_json::Value =
                    serde_json::from_str(&config).expect("--mcp-config is inline JSON");
                for (name, server) in value["mcpServers"].as_object().expect("mcpServers") {
                    in_argument.push(name.clone());
                    secrets.extend(header_values(server));
                }
            }
            let stdin = std::fs::read(seen.join(format!("stdin.{pid}"))).unwrap_or_default();
            for line in stdin.split(|b| *b == b'\n') {
                let Ok(message) = serde_json::from_slice::<serde_json::Value>(line) else {
                    continue;
                };
                if message["request"]["subtype"] == "mcp_set_servers" {
                    for (name, server) in message["request"]["servers"].as_object().expect("servers") {
                        on_stdin.push(name.clone());
                        secrets.extend(header_values(server));
                    }
                }
            }
            stdin_all.extend(stdin);
        }
        let channel = engine.tool_server_channel();
        println!(
            "observed: {} turn starts; servers in --mcp-config {in_argument:?}; servers in a \
             mcp_set_servers request on standard input {on_stdin:?}; {} header values among \
             them; the engine says {channel:?}",
            pids.len(),
            secrets.len()
        );
        assert!(
            !(in_argument.is_empty() && on_stdin.is_empty()),
            "T3 Code handed the bot's provider no tool server, so nothing here was observed"
        );
        assert!(
            on_stdin.is_empty() == (channel == ToolServerChannel::Argument),
            "standard input carried {on_stdin:?}, and the engine says {channel:?}"
        );
        if !on_stdin.is_empty() {
            assert!(
                secrets.iter().any(|s| stdin_all.windows(s.len()).any(|w| w == s.as_bytes())),
                "a server came on standard input with no header value"
            );
        }
        lab.finish().await;
    })
    .await;
}

/// The string values of a server's `headers`.
fn header_values(server: &serde_json::Value) -> Vec<String> {
    server["headers"]
        .as_object()
        .map(|h| {
            h.values()
                .filter_map(|v| v.as_str())
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}
