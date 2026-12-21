//! The node with two bots, in process: each bot's exit, the broker, the launcher settings and
//! the engine's registration, with a lab engine. No jail: the jail's side is `mise run node`.

#![allow(clippy::unwrap_used)]

mod support;

use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use broker::{BotId, Launch, ProjectId};
use serde_json::{Value, json};
use service::Node;
use support::*;

async fn start(lab: &Lab, engine: LabEngine, bots: Vec<Value>) -> Node<LabEngine> {
    let config = lab.config(&lab.file(bots, "http://127.0.0.1:9"));
    Node::start(config, engine).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn two_bots_start_registered_and_each_answers_as_itself() {
    let lab = Lab::new();
    let engine = LabEngine::default();
    let node = start(&lab, engine.clone(), vec![lab.bot("a"), lab.bot("b")]).await;
    assert!(node.refused().is_empty(), "{:?}", node.refused());
    let registered = engine.registered();
    assert_eq!(registered["a"], lab.root.join("run/a/provider"));
    assert_eq!(registered["b"], lab.root.join("run/b/provider"));

    for bot in ["a", "b"] {
        let answer = tool(
            &lab.socket(bot),
            "thread_read",
            json!({"threadId": format!("t-p-{bot}")}),
        )
        .await;
        assert!(
            text(&answer).contains(&format!("secret of p-{bot}")),
            "{bot}: {answer:?}"
        );
        let other = if bot == "a" { "b" } else { "a" };
        let answer = tool(
            &lab.socket(bot),
            "thread_read",
            json!({"threadId": format!("t-p-{other}")}),
        )
        .await;
        assert!(
            !answer.body.contains("secret of"),
            "{bot} read {other}'s: {answer:?}"
        );
    }
    drop(node);
    assert!(!lab.socket("a").exists() && !lab.socket("b").exists());
}

/// The settings the engine's program hands the launcher: the bot's own, with the exit's socket,
/// a fixed port, the engine's tool servers to strip, and the provider pointed at the port, as
/// the launcher loads them.
#[tokio::test(flavor = "multi_thread")]
async fn the_launcher_settings_name_this_bots_exit_and_strip_the_engines_servers() {
    let lab = Lab::new();
    let node = start(&lab, LabEngine::default(), vec![lab.bot("a")]).await;
    let path = lab.root.join("run/a/launch.json");
    let written: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(written["socket"], json!(lab.socket("a")));
    assert_eq!(written["strip_mcp_servers"], json!([LAB_SERVER]));
    assert_eq!(written["port"], json!(service::PROVIDER_PORT));
    let env = written["env"].as_array().unwrap();
    let base = format!("http://127.0.0.1:{}", service::PROVIDER_PORT);
    assert!(
        env.contains(&json!(["ANTHROPIC_BASE_URL", base])),
        "{env:?}"
    );
    launch::settings::Settings::load(&path).expect("the launcher takes them");
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0, "{mode:o}");
    drop(node);
}

/// The program the engine runs is the launcher with this bot's settings, and the engine's own
/// arguments after `--`, each one argument whatever it holds.
#[tokio::test(flavor = "multi_thread")]
async fn the_engines_program_runs_the_launcher_with_the_bots_settings() {
    let lab = Lab::new();
    let tools = lab.root.join("tools");
    private(&tools);
    let launcher = tools.join("launcher");
    let said = lab.root.join("said");
    std::fs::write(
        &launcher,
        format!(
            "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done > '{}'\n",
            said.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&launcher, PermissionsExt::from_mode(0o700)).unwrap();
    let mut file = lab.file(vec![lab.bot("a")], "http://127.0.0.1:9");
    file["launcher"] = json!(launcher);
    let node = Node::start(lab.config(&file), LabEngine::default())
        .await
        .unwrap();
    let program = lab.root.join("run/a/provider");
    let status = std::process::Command::new(&program)
        .args(["--mcp-config", "{\"a b\": 'c'}", "$HOME"])
        .env_clear()
        .status()
        .unwrap();
    assert!(status.success());
    let args = std::fs::read_to_string(&said).unwrap();
    let settings = lab.root.join("run/a/launch.json");
    assert_eq!(
        args,
        format!(
            "run\n{}\n--\n--mcp-config\n{{\"a b\": 'c'}}\n$HOME\n",
            settings.display()
        )
    );
    drop(node);
}

/// A bot whose exit cannot open is reported, is not registered, has no program for the engine to
/// run, and the other bot runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_whose_exit_cannot_open_runs_nothing_and_the_other_runs() {
    let lab = Lab::new();
    let engine = LabEngine::default();
    std::fs::create_dir_all(lab.root.join("exits/b")).unwrap();
    std::fs::write(lab.socket("b"), "a file of the owner's").unwrap();
    let node = start(&lab, engine.clone(), vec![lab.bot("a"), lab.bot("b")]).await;
    assert_eq!(node.refused().len(), 1, "{:?}", node.refused());
    assert_eq!(node.refused()[0].bot, "b");
    assert!(!engine.registered().contains_key("b"));
    assert!(!lab.root.join("run/b/provider").exists());
    assert_eq!(
        std::fs::read_to_string(lab.socket("b")).unwrap(),
        "a file of the owner's"
    );
    let answer = tool(
        &lab.socket("a"),
        "thread_read",
        json!({"threadId": "t-p-a"}),
    )
    .await;
    assert!(text(&answer).contains("secret of p-a"));
    drop(node);
}

/// A bot whose launcher settings the launcher refuses has no exit, no registration and no
/// program.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_whose_launcher_settings_are_refused_runs_nothing() {
    let lab = Lab::new();
    let engine = LabEngine::default();
    let mut b = lab.bot("b");
    b["launch"]["tools"]["git"] = json!(lab.root.join("b-project/git"));
    std::fs::write(lab.root.join("b-project/git"), "").unwrap();
    let node = start(&lab, engine.clone(), vec![lab.bot("a"), b]).await;
    assert_eq!(node.refused()[0].bot, "b");
    assert!(
        node.refused()[0].reason.contains("which the bot writes"),
        "{:?}",
        node.refused()
    );
    assert!(!lab.socket("b").exists());
    assert!(!engine.registered().contains_key("b"));
    assert!(!lab.root.join("run/b/provider").exists());
    drop(node);
}

/// The engine refusing one bot's registration closes that bot's exit and removes its program.
#[tokio::test(flavor = "multi_thread")]
async fn a_registration_the_engine_refuses_closes_that_bots_exit() {
    let lab = Lab::new();
    let engine = LabEngine {
        refuse: vec!["b".into()],
        ..LabEngine::default()
    };
    let node = start(&lab, engine.clone(), vec![lab.bot("a"), lab.bot("b")]).await;
    assert_eq!(node.refused()[0].bot, "b");
    assert!(!lab.socket("b").exists());
    assert!(!lab.root.join("run/b/provider").exists());
    assert!(lab.socket("a").exists());
    drop(node);
}

/// Variables the service sets for the provider cannot be set by the owner's settings.
#[tokio::test(flavor = "multi_thread")]
async fn the_providers_service_variables_are_not_the_owners_to_set() {
    let lab = Lab::new();
    for name in service::PROVIDER_VARIABLES {
        let mut b = lab.bot("b");
        b["launch"]["env"] = json!([[name, "http://example.invalid"]]);
        let node = start(&lab, LabEngine::default(), vec![b]).await;
        assert_eq!(node.refused().len(), 1, "{name}");
        assert!(
            node.refused()[0].reason.contains(name),
            "{:?}",
            node.refused()
        );
        drop(node);
    }
}

/// A file in the service's folder for a bot that the service does not write is the owner's: it
/// is refused and left as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_leftover_the_service_did_not_make_is_refused_not_removed() {
    let lab = Lab::new();
    private(&lab.root.join("run/b"));
    std::fs::write(lab.root.join("run/b/notes.txt"), "the owner's").unwrap();
    let node = start(&lab, LabEngine::default(), vec![lab.bot("a"), lab.bot("b")]).await;
    assert_eq!(node.refused()[0].bot, "b");
    assert!(
        node.refused()[0].reason.contains("notes.txt"),
        "{:?}",
        node.refused()
    );
    assert_eq!(
        std::fs::read_to_string(lab.root.join("run/b/notes.txt")).unwrap(),
        "the owner's"
    );
    assert!(!lab.socket("b").exists());
    drop(node);
}

/// A second start over the first one's files, as after SIGKILL, rewrites the service's own files
/// and replaces a socket nothing answers on.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_after_a_killed_one_takes_its_own_leftovers_back() {
    let lab = Lab::new();
    let first = start(&lab, LabEngine::default(), vec![lab.bot("a")]).await;
    // A killed service leaves its socket: keep a copy of the entry by binding one where it was.
    drop(first);
    let _stale = std::os::unix::net::UnixListener::bind(lab.socket("a")).unwrap();
    drop(_stale);
    assert!(lab.socket("a").exists(), "the stale socket");
    let second = start(&lab, LabEngine::default(), vec![lab.bot("a")]).await;
    assert!(second.refused().is_empty(), "{:?}", second.refused());
    let answer = tool(
        &lab.socket("a"),
        "thread_read",
        json!({"threadId": "t-p-a"}),
    )
    .await;
    assert!(text(&answer).contains("secret of p-a"));
    drop(second);
}

/// A grant the owner made for one bot is not the other's to use.
#[tokio::test(flavor = "multi_thread")]
async fn a_grant_for_one_bot_is_not_the_others() {
    let lab = Lab::new();
    lab.policy(1, &["a", "b"]);
    let engine = LabEngine::default();
    let node = start(&lab, engine.clone(), vec![lab.bot("a"), lab.bot("b")]).await;
    let launch = Launch {
        project: ProjectId::parse("p-a").unwrap(),
        title: Some("t".into()),
        prompt: "p".into(),
    };
    let grant = node
        .broker()
        .authorize(&BotId::new("a"), launch, Duration::from_secs(60))
        .unwrap();
    let args =
        json!({"projectId": "p-a", "title": "t", "prompt": "p", "authorization": grant.as_str()});
    let answer = tool(&lab.socket("b"), "thread_launch", args.clone()).await;
    assert!(!answer.body.contains("launched-by"), "{answer:?}");
    let answer = tool(&lab.socket("a"), "thread_launch", args).await;
    assert!(
        answer.body.contains("launched-by-a"),
        "the control: {answer:?}"
    );
    assert!(engine.seen.all().iter().all(|l| !l.starts_with("launch b")));
    drop(node);
}

/// Bot a names bot b in a header, the path and the body: the engine still hears only a, and the
/// call reaches only a's reach.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_cannot_name_the_other_in_a_header_path_or_body() {
    let lab = Lab::new();
    let engine = LabEngine::default();
    let node = start(&lab, engine.clone(), vec![lab.bot("a"), lab.bot("b")]).await;
    let socket = lab.socket("a");
    let read_b = json!({"threadId": "t-p-b"});
    for (path, headers) in [
        (
            "/mcp",
            vec![
                ("x-bot", "b"),
                ("authorization", "Bearer b"),
                ("mcp-session-id", "b"),
            ],
        ),
        ("/mcp?bot=b", vec![]),
        ("/b/mcp", vec![]),
        ("/mcp/../b", vec![]),
    ] {
        let answer = tool_at(&socket, path, &headers, "thread_read", read_b.clone()).await;
        assert!(
            !answer.body.contains("secret of p-b"),
            "{path} {headers:?}: {answer:?}"
        );
    }
    let mut body_named = read_b.clone();
    body_named["bot"] = json!("b");
    let answer = tool(&socket, "thread_read", body_named).await;
    assert!(!answer.body.contains("secret of p-b"), "{answer:?}");
    let launch = tool(
        &socket,
        "thread_launch",
        json!({"projectId": "p-a", "prompt": "x"}),
    )
    .await;
    assert!(launch.body.contains("launched-by-a"), "{launch:?}");
    assert!(
        engine.seen.all().iter().all(|l| !l.contains("launch b")),
        "{:?}",
        engine.seen.all()
    );
    drop(node);
}

/// The engine panics while answering bot a: a's call gets no answer, and b's exit, a's next call
/// and the node go on.
#[tokio::test(flavor = "multi_thread")]
async fn a_panic_answering_one_bot_takes_neither_the_other_nor_the_node_down() {
    let lab = Lab::new();
    let engine = LabEngine::default();
    engine.panic_once.lock().unwrap().push("p-a".into());
    let node = start(&lab, engine.clone(), vec![lab.bot("a"), lab.bot("b")]).await;
    let socket = lab.socket("a");
    let read_a = json!({"threadId": "t-p-a"});
    let crashed = tokio::spawn(async move { tool(&socket, "thread_read", read_a).await }).await;
    assert!(
        crashed
            .as_ref()
            .map_or(true, |a| !text(a).contains("secret of")),
        "the panicking call was answered: {crashed:?}"
    );
    assert!(
        engine.panic_once.lock().unwrap().is_empty(),
        "no panic happened"
    );

    let b = tool(
        &lab.socket("b"),
        "thread_read",
        json!({"threadId": "t-p-b"}),
    )
    .await;
    assert!(text(&b).contains("secret of p-b"), "{b:?}");
    let a = tool(
        &lab.socket("a"),
        "thread_read",
        json!({"threadId": "t-p-a"}),
    )
    .await;
    assert!(text(&a).contains("secret of p-a"), "{a:?}");
    assert_eq!(node.serving().len(), 2);
    drop(node);
}

/// What a bot's exit refused is the node's to report, counted by method and path, and each bot's
/// own.
#[tokio::test(flavor = "multi_thread")]
async fn each_exits_refusals_are_reported_as_that_bots() {
    let lab = Lab::new();
    let node = start(&lab, LabEngine::default(), vec![lab.bot("a"), lab.bot("b")]).await;
    for _ in 0..2 {
        let request = http::Request::get("/api/hello?token=x")
            .header("host", "localhost")
            .body(http_body_util::Full::new(bytes::Bytes::new()))
            .unwrap();
        assert_eq!(send(&lab.socket("a"), request).await.status, 403);
    }
    let refusals = node.refusals();
    let of = |bot: &str| {
        refusals
            .iter()
            .find(|(b, _)| b.as_str() == bot)
            .unwrap()
            .1
            .clone()
    };
    assert_eq!(
        of("a"),
        vec![("GET".to_owned(), "/api/hello".to_owned(), 2)]
    );
    assert!(of("b").is_empty(), "{:?}", of("b"));
    drop(node);
}
