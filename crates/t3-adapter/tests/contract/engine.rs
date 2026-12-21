//! `T3Engine`, the broker's engine, against real T3 Code servers: the shapes its unit tests
//! (`tests/engine.rs`) assume.

use std::collections::HashMap;

use broker::{BotId, Engine, Launch, Slot};
use t3_adapter::T3Engine;
use t3_adapter::ids::ProjectId;
use t3_adapter::model::ThreadOnly;
use t3_adapter::rpc::{CreateProject, GetThreadSummary};

use super::*;

fn engine(lab: &Lab, client: T3Client) -> T3Engine {
    T3Engine::new(
        client,
        lab.cli(),
        HashMap::from([(BotId::new("green"), model())]),
    )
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

/// `t3 thread list --project=<id> --json` lists the project's threads, and only those, in the
/// shape the engine reads.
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
        let engine = engine(&lab, lab.operator().await);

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
        assert!(
            listed.iter().all(|t| t.title == "Lab thread"),
            "the listed titles are not the threads' titles"
        );

        // A project T3 Code does not have: the command fails, and so does the listing.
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

        let engine = engine(&lab, client);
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

        let engine = engine(&lab, client);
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
        let engine = engine(&lab, lab.operator().await);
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
        dispatch(&client, Command::ThreadStop { thread_id: thread }).await;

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
            },
        )
        .await;
        lab.finish().await;
    })
    .await;
}

/// Registering a bot writes its own provider instance, whose binary is the program the node
/// made, and keeps every instance the owner already had.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn registering_a_bot_writes_its_instance_and_keeps_the_owners() {
    use broker::{ProviderStart, Provision};
    use t3_adapter::ids::ProviderInstanceId;
    use t3_adapter::model::{ProviderInstance, ProviderInstanceConfig};
    use t3_adapter::rpc::{GetSettings, SettingsPatch, UpdateSettings};
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let admin = lab
            .client(&[
                Scope::OrchestrationRead,
                Scope::SettingsWrite,
                Scope::ProvidersManage,
            ])
            .await;
        let owners = ProviderInstanceId::new("claudeAgent_owner");
        let owner_instance = ProviderInstance {
            driver: "claudeAgent".into(),
            enabled: true,
            config: ProviderInstanceConfig::default(),
        };
        let patch = SettingsPatch {
            provider_instances: Some(BTreeMap::from([(owners.clone(), owner_instance.clone())])),
        };
        admin
            .call(UpdateSettings { patch })
            .await
            .expect("the owner's instance");

        let client = lab
            .client(&[
                Scope::OrchestrationRead,
                Scope::OrchestrationOperate,
                Scope::SettingsWrite,
                Scope::ProvidersManage,
            ])
            .await;
        let engine = engine(&lab, client);
        let program = lab.dir().join("run/green/provider");
        engine
            .register(
                &BotId::new("green"),
                &ProviderStart {
                    program: program.clone(),
                },
            )
            .await
            .expect("register");

        let read = admin
            .call(GetSettings {})
            .await
            .expect("server.getSettings");
        let ours = read
            .provider_instances
            .get(&t3_adapter::engine::instance_for(&BotId::new("green")))
            .expect("the bot's instance");
        assert_sent!(ours.driver.as_str(), "claudeAgent", "the bot's driver");
        assert_sent!(ours.enabled, true, "the bot's instance is on");
        assert_sent!(
            ours.config.binary_path.as_ref(),
            Some(&program),
            "the bot's binary"
        );
        assert_sent!(
            read.provider_instances.get(&owners),
            Some(&owner_instance),
            "the owner's instance is kept"
        );
        assert_sent!(
            engine.tool_servers(),
            vec![t3_adapter::engine::TOOL_SERVER.to_owned()],
            "the tool server"
        );
        lab.finish().await;
    })
    .await;
}
