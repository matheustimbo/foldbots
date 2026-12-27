//! The node with two bots, in process: each bot's exit, the broker, the launcher settings and
//! the engine's registration, with a lab engine. No jail: the jail's side is `mise run node`.

#![allow(clippy::unwrap_used)]

use crate::support;

use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use broker::{BotId, EngineVersion, Launch, ProjectId};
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
/// a fixed port, our tool server alone at that port with no credential, and the provider's model
/// calls pointed there too, as the launcher loads them.
#[tokio::test(flavor = "multi_thread")]
async fn the_launcher_settings_name_this_bots_exit_and_our_tool_server_alone() {
    let lab = Lab::new();
    let node = start(&lab, LabEngine::default(), vec![lab.bot("a")]).await;
    let path = lab.root.join("run/a/launch.json");
    let written: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(written["socket"], json!(lab.socket("a")));
    let ours = format!("http://127.0.0.1:{}/mcp", service::PROVIDER_PORT);
    assert_eq!(
        written["mcp_servers"],
        json!({"foldbots": {"type": "http", "url": ours}})
    );
    assert_eq!(written["port"], json!(service::PROVIDER_PORT));
    // How long a start waits for another is the launcher's to say, not a bot's.
    assert_eq!(written["wait_seconds"], json!(10));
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
    assert!(!lab.program("b").exists());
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
    b["launch"]["protect"] = json!(["../engine.json"]);
    let node = start(&lab, engine.clone(), vec![lab.bot("a"), b]).await;
    assert_eq!(node.refused()[0].bot, "b");
    assert!(
        node.refused()[0].reason.contains("not a plain path"),
        "{:?}",
        node.refused()
    );
    assert!(!lab.socket("b").exists());
    assert!(!engine.registered().contains_key("b"));
    assert!(!lab.program("b").exists());
    assert!(!lab.root.join("run/b/launch.json").exists());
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
    assert!(!lab.program("b").exists());
    assert!(lab.socket("a").exists());
    drop(node);
}

/// Variables the service sets for the provider cannot be set by the owner's settings.
#[tokio::test(flavor = "multi_thread")]
async fn the_providers_service_variables_are_not_the_owners_to_set() {
    let lab = Lab::new();
    for name in service::SERVICE_VARIABLES {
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

/// `launch.env` names only the variables of the allow-list: each that moves the provider's
/// calls, adds to them, loads code, trusts another certificate or reads settings from elsewhere
/// is refused by name, and so is a name that is not a string or holds `=` or a NUL. The
/// allow-list itself passes.
#[tokio::test(flavor = "multi_thread")]
async fn launch_env_names_only_allowed_variables() {
    let lab = Lab::new();
    let mut refused = vec![
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_VERTEX",
        "CLAUDE_CODE_USE_FOUNDRY",
        "ANTHROPIC_BEDROCK_BASE_URL",
        "ANTHROPIC_VERTEX_BASE_URL",
        "ANTHROPIC_FOUNDRY_BASE_URL",
        "ANTHROPIC_FOUNDRY_API_KEY",
        "ANTHROPIC_CUSTOM_HEADERS",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDE_CONFIG_DIR",
        "NODE_OPTIONS",
        "NODE_EXTRA_CA_CERTS",
        "SSL_CERT_FILE",
        "LD_PRELOAD",
        "LD_LIBRARY_PATH",
        "SOMETHING_NEW",
    ];
    let proxies: Vec<String> = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"]
        .iter()
        .flat_map(|p| [(*p).to_owned(), p.to_lowercase()])
        .collect();
    refused.extend(proxies.iter().map(String::as_str));
    let mut cases: Vec<(Value, String)> = refused
        .iter()
        .map(|name| (json!([[name, "x"]]), (*name).to_owned()))
        .collect();
    cases.extend([
        (json!([[7, "x"]]), "not a string".to_owned()),
        (json!([["A=B", "x"]]), "'='".to_owned()),
        (json!([["A\0B", "x"]]), "NUL".to_owned()),
        (json!([["TZ", 7]]), "not a string".to_owned()),
        (json!([["TZ"]]), "not a [name, value] pair".to_owned()),
    ]);
    for (env, said) in cases {
        let mut b = lab.bot("b");
        b["launch"]["env"] = env.clone();
        let node = start(&lab, LabEngine::default(), vec![b]).await;
        assert!(
            node.refused().len() == 1 && node.refused()[0].reason.contains(&said),
            "{env}: {:?}",
            node.refused()
        );
        drop(node);
    }
    let mut b = lab.bot("b");
    let allowed: Vec<Value> = service::OWNER_VARIABLES
        .iter()
        .map(|name| json!([name, "x"]))
        .collect();
    b["launch"]["env"] = json!(allowed);
    let node = start(&lab, LabEngine::default(), vec![b]).await;
    assert!(node.refused().is_empty(), "{:?}", node.refused());
    drop(node);
}

/// An engine that hands its tool servers in either channel the launcher closes runs its bots.
#[tokio::test(flavor = "multi_thread")]
async fn an_engine_that_hands_its_tool_servers_where_the_launcher_reads_runs_its_bots() {
    for channel in [
        broker::ToolServerChannel::Argument,
        broker::ToolServerChannel::StandardInput,
    ] {
        let lab = Lab::new();
        let engine = LabEngine {
            channel: Some(channel.clone()),
            ..LabEngine::default()
        };
        let node = start(&lab, engine, vec![lab.bot("a")]).await;
        assert!(
            node.refused().is_empty(),
            "{channel:?}: {:?}",
            node.refused()
        );
        assert_eq!(node.serving().len(), 1, "{channel:?}");
        drop(node);
    }
}

/// An engine that hands its tool servers some way the launcher does not close runs no bot, and
/// the refusal says how it hands them.
#[tokio::test(flavor = "multi_thread")]
async fn an_engine_that_hands_its_tool_servers_another_way_runs_no_bot() {
    let lab = Lab::new();
    let engine = LabEngine {
        channel: Some(broker::ToolServerChannel::Other("in a file".into())),
        ..LabEngine::default()
    };
    let node = start(&lab, engine.clone(), vec![lab.bot("a")]).await;
    assert!(
        node.refused()[0].reason.contains("in a file"),
        "{:?}",
        node.refused()
    );
    assert!(node.serving().is_empty());
    assert!(!engine.registered().contains_key("a"));
    assert!(!lab.program("a").exists());
    drop(node);
}

/// A link, a file with another name, or a folder named like one of the service's own files is
/// the owner's: the bot is refused, and the entry and what it leads to stay as they were.
#[tokio::test(flavor = "multi_thread")]
async fn an_entry_named_like_the_services_own_that_is_not_its_file_is_left() {
    let lab = Lab::new();
    let owners = lab.root.join("owners-notes");
    std::fs::write(&owners, "the owner's").unwrap();
    type Plant = fn(&std::path::Path, &std::path::Path);
    let plants: [(&str, Plant); 3] = [
        ("a link", |entry, owners| {
            std::os::unix::fs::symlink(owners, entry).unwrap()
        }),
        ("a second name", |entry, owners| {
            std::fs::hard_link(owners, entry).unwrap()
        }),
        ("a folder", |entry, _| std::fs::create_dir(entry).unwrap()),
    ];
    for name in ["provider", "launch.json"] {
        for (what, plant) in plants {
            let folder = lab.root.join("run/b");
            let _ = std::fs::remove_dir_all(&folder);
            private(&folder);
            let entry = folder.join(name);
            plant(&entry, &owners);
            let node = start(&lab, LabEngine::default(), vec![lab.bot("a"), lab.bot("b")]).await;
            assert!(
                node.refused()
                    .iter()
                    .any(|r| r.bot == "b" && r.reason.contains(name)),
                "{what} at {name}: {:?}",
                node.refused()
            );
            assert!(
                std::fs::symlink_metadata(&entry).is_ok(),
                "{what} at {name} went"
            );
            assert_eq!(std::fs::read_to_string(&owners).unwrap(), "the owner's");
            drop(node);
        }
    }
}

/// Which list each bot is in, and that none is in two.
fn listed(node: &Node<LabEngine>) -> [Vec<String>; 3] {
    let mut lists = [
        node.serving().iter().map(|(b, _)| b.to_string()).collect(),
        node.refused()
            .iter()
            .map(|r| r.bot.clone())
            .collect::<Vec<_>>(),
        node.withdrawn().iter().map(|b| b.to_string()).collect(),
    ];
    let mut all: Vec<&String> = lists.iter().flatten().collect();
    let count = all.len();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), count, "a bot in two lists: {lists:?}");
    lists.iter_mut().for_each(|l| l.sort_unstable());
    lists
}

/// A bot that does not run now leaves nothing to start: its files from an earlier run go and
/// its registration is withdrawn, whether it is refused at load, waits for descriptor room, is
/// refused in its run folder, or is gone from the configuration. Only the last is said to be
/// withdrawn: the others are refused, and the reason says so. A registration of another node's
/// program stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_does_not_run_now_is_withdrawn() {
    let lab = Lab::new();
    let engine = LabEngine::default();
    // c: refused at load. d: refused in its folder. e: gone from the configuration.
    for bot in ["c", "d", "e"] {
        lab.earlier_run(bot, &engine);
    }
    std::fs::write(lab.root.join("run/d/notes.txt"), "the owner's").unwrap();
    engine
        .registered
        .lock()
        .unwrap()
        .insert("f".into(), lab.root.join("elsewhere/f/provider"));
    let mut c = lab.bot("c");
    c["provider"] = json!("codex");
    let config = lab.config(&lab.file(vec![lab.bot("a"), c, lab.bot("d")], "http://127.0.0.1:9"));
    let node = Node::start(config, engine.clone()).await.unwrap();
    let registered = engine.registered();
    let [serving, refused, withdrawn] = listed(&node);
    assert_eq!(serving, ["a"]);
    assert_eq!(refused, ["c", "d"], "{:?}", node.refused());
    assert_eq!(withdrawn, ["e"]);
    for refusal in node.refused() {
        assert!(refusal.reason.contains("is withdrawn"), "{refusal:?}");
    }
    assert!(
        registered.contains_key("a") && registered.contains_key("f"),
        "{registered:?}"
    );
    assert_eq!(registered.len(), 2, "{registered:?}");
    for bot in ["c", "d", "e"] {
        assert!(!lab.program(bot).exists(), "{bot}");
        assert!(
            !lab.root.join("run").join(bot).join("launch.json").exists(),
            "{bot}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(lab.root.join("run/d/notes.txt")).unwrap(),
        "the owner's"
    );
    drop(node);

    // b: no room for it.
    let engine = LabEngine::default();
    lab.earlier_run("b", &engine);
    let config = lab.config(&lab.file(vec![lab.bot("a"), lab.bot("b")], "http://127.0.0.1:9"));
    let room = room_for(service::fds::per_bot(LAB_DESCRIPTORS_PER_CALL));
    let node = Node::start_within(config, engine.clone(), room)
        .await
        .unwrap();
    let [serving, refused, withdrawn] = listed(&node);
    assert_eq!((serving, refused), (vec!["a".into()], vec!["b".into()]));
    assert!(withdrawn.is_empty(), "{withdrawn:?}");
    assert!(
        node.refused()[0].reason.contains("descriptor"),
        "{:?}",
        node.refused()
    );
    assert!(!engine.registered().contains_key("b"));
    assert!(!lab.program("b").exists());
    drop(node);
}

/// A bot whose start fails is withdrawn too, its files from an earlier run gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_whose_start_fails_is_withdrawn() {
    let lab = Lab::new();
    let engine = LabEngine::default();
    lab.earlier_run("b", &engine);
    std::fs::create_dir_all(lab.root.join("exits/b")).unwrap();
    std::fs::write(lab.socket("b"), "a file of the owner's").unwrap();
    let node = start(&lab, engine.clone(), vec![lab.bot("a"), lab.bot("b")]).await;
    assert_eq!(node.refused()[0].bot, "b", "{:?}", node.refused());
    assert!(!engine.registered().contains_key("b"));
    assert!(!lab.program("b").exists());
    assert!(!lab.root.join("run/b/launch.json").exists());
    drop(node);
}

/// A withdrawal the engine refuses is reported, and the bot is not said to be gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_withdrawal_the_engine_refuses_is_reported() {
    let lab = Lab::new();
    let engine = LabEngine {
        refuse_unregister: vec!["e".into()],
        ..LabEngine::default()
    };
    lab.earlier_run("e", &engine);
    let node = start(&lab, engine.clone(), vec![lab.bot("a")]).await;
    assert!(node.withdrawn().is_empty());
    assert!(
        node.refused()
            .iter()
            .any(|r| r.bot == "e" && r.reason.contains("refused to withdraw")),
        "{:?}",
        node.refused()
    );
    drop(node);
}

/// A bot whose start fails gives its descriptors back: with room for one bot, the next bot runs
/// in its place.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_start_gives_its_descriptor_room_to_the_next_bot() {
    let lab = Lab::new();
    std::fs::create_dir_all(lab.root.join("exits/a")).unwrap();
    std::fs::write(lab.socket("a"), "a file of the owner's").unwrap();
    let config = lab.config(&lab.file(vec![lab.bot("a"), lab.bot("b")], "http://127.0.0.1:9"));
    let room = room_for(service::fds::per_bot(LAB_DESCRIPTORS_PER_CALL));
    let node = Node::start_within(config, LabEngine::default(), room)
        .await
        .unwrap();
    let serving: Vec<String> = node.serving().iter().map(|(b, _)| b.to_string()).collect();
    assert_eq!(serving, ["b"], "{:?}", node.refused());
    drop(node);
}

/// A bot that waited for descriptor room and then ran keeps the registration of its earlier run:
/// it is never withdrawn, and it is in the serving list alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_waited_for_room_and_ran_is_not_withdrawn() {
    let lab = Lab::new();
    let engine = LabEngine {
        // The program of its earlier run is gone while it waits.
        watch: Some(lab.program("b")),
        ..LabEngine::default()
    };
    lab.earlier_run("b", &engine);
    std::fs::create_dir_all(lab.root.join("exits/a")).unwrap();
    std::fs::write(lab.socket("a"), "a file of the owner's").unwrap();
    let config = lab.config(&lab.file(vec![lab.bot("a"), lab.bot("b")], "http://127.0.0.1:9"));
    let room = room_for(service::fds::per_bot(LAB_DESCRIPTORS_PER_CALL));
    let node = Node::start_within(config, engine.clone(), room)
        .await
        .unwrap();
    let [serving, refused, withdrawn] = listed(&node);
    assert_eq!((serving, refused), (vec!["b".into()], vec!["a".into()]));
    assert!(withdrawn.is_empty(), "{withdrawn:?}");
    let seen = engine.seen.all();
    assert!(!seen.contains(&"unregister b".to_owned()), "{seen:?}");
    let first = seen.iter().find(|l| l.starts_with("channel"));
    assert_eq!(first.map(String::as_str), Some("channel absent"));
    assert_eq!(engine.registered()["b"], lab.program("b"));
    drop(node);
}

/// A bot's room counts its engine calls: with room for its exit alone, it does not run.
#[tokio::test(flavor = "multi_thread")]
async fn a_bots_room_counts_its_engine_calls() {
    let lab = Lab::new();
    let whole =
        service::fds::PER_EXIT + LAB_DESCRIPTORS_PER_CALL * broker::MAX_ENGINE_CALLS_PER_BOT;
    for (room, runs) in [(service::fds::PER_EXIT, 0), (whole - 1, 0), (whole, 1)] {
        let config = lab.config(&lab.file(vec![lab.bot("a")], "http://127.0.0.1:9"));
        let node = Node::start_within(config, LabEngine::default(), room_for(room))
            .await
            .unwrap();
        assert_eq!(node.serving().len(), runs, "room {room}");
        drop(node);
    }
}

/// Room for `descriptors`, and memory without end.
fn room_for(descriptors: usize) -> service::Room {
    service::Room {
        descriptors,
        memory: u64::MAX,
    }
}

/// Each bot holds back 176 MiB for the filter of its provider's input: with the memory for one,
/// one runs, and the other is refused with the number, its program and registration of an earlier
/// run gone. A bot whose start fails gives its share to the next.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_runs_only_with_memory_for_its_providers_filter() {
    let mib = |n: u64| service::Room {
        descriptors: usize::MAX,
        memory: n << 20,
    };
    for (room, runs) in [(175, 0), (176, 1), (351, 1), (352, 2)] {
        let lab = Lab::new();
        let engine = LabEngine::default();
        lab.earlier_run("b", &engine);
        let file = lab.file(vec![lab.bot("a"), lab.bot("b")], "http://127.0.0.1:9");
        let node = Node::start_within(lab.config(&file), engine.clone(), mib(room))
            .await
            .unwrap();
        assert_eq!(node.serving().len(), runs, "{room} MiB");
        for refusal in node.refused() {
            assert!(
                refusal.reason.contains("memory") && refusal.reason.contains("176 MiB"),
                "{refusal:?}"
            );
        }
        assert_eq!(engine.registered().contains_key("b"), runs == 2, "{room}");
        assert_eq!(lab.program("b").exists(), runs == 2, "{room}");
        drop(node);
    }

    let lab = Lab::new();
    std::fs::create_dir_all(lab.root.join("exits/a")).unwrap();
    std::fs::write(lab.socket("a"), "a file of the owner's").unwrap();
    let config = lab.config(&lab.file(vec![lab.bot("a"), lab.bot("b")], "http://127.0.0.1:9"));
    let node = Node::start_within(config, LabEngine::default(), mib(176))
        .await
        .unwrap();
    let [serving, refused, _] = listed(&node);
    assert_eq!((serving, refused), (vec!["b".into()], vec!["a".into()]));
    drop(node);
}

/// A tested engine version says nothing. One that was not tested runs its bots, with a warning
/// that names it, its control characters escaped.
#[tokio::test(flavor = "multi_thread")]
async fn an_engine_version_that_was_not_tested_runs_with_a_warning() {
    let lab = Lab::new();
    let node = start(&lab, LabEngine::default(), vec![lab.bot("a")]).await;
    assert!(node.warnings().is_empty(), "{:?}", node.warnings());
    drop(node);
    let engine = LabEngine {
        version: Some(Ok(EngineVersion::Untested(format!(
            "9.9.9\u{1b}[2J{}",
            "x".repeat(4096)
        )))),
        ..LabEngine::default()
    };
    let node = start(&lab, engine, vec![lab.bot("a")]).await;
    assert_eq!(node.serving().len(), 1, "{:?}", node.refused());
    let [warning] = node.warnings() else {
        panic!("{:?}", node.warnings());
    };
    assert!(
        warning.contains("9.9.9") && warning.contains("not tested"),
        "{warning}"
    );
    assert!(
        !warning.contains('\u{1b}') && warning.len() < 1024,
        "{warning}"
    );
    drop(node);
}

/// A version known not to work, or an engine that does not say its version, runs no bot, and each
/// says why. The program and the registration of an earlier run go.
#[tokio::test(flavor = "multi_thread")]
async fn an_engine_version_known_not_to_work_runs_no_bot() {
    for (version, said) in [
        (
            Ok(EngineVersion::Incompatible {
                version: "0.0.1".into(),
                why: "it speaks another protocol".into(),
            }),
            ["0.0.1", "it speaks another protocol"],
        ),
        (Err(broker::EngineError), ["version", "cannot be read"]),
    ] {
        let lab = Lab::new();
        let engine = LabEngine {
            version: Some(version),
            ..LabEngine::default()
        };
        lab.earlier_run("a", &engine);
        let node = start(&lab, engine.clone(), vec![lab.bot("a"), lab.bot("b")]).await;
        let [serving, refused, withdrawn] = listed(&node);
        assert_eq!((serving, refused), (vec![], vec!["a".into(), "b".into()]));
        assert!(withdrawn.is_empty() && node.warnings().is_empty());
        for refusal in node.refused() {
            for part in said {
                assert!(refusal.reason.contains(part), "{refusal:?}");
            }
        }
        assert!(engine.registered().is_empty());
        assert!(!lab.program("a").exists() && !lab.program("b").exists());
        drop(node);
    }
}

/// A bot's folder in `run` that others may enter, or with a set-id or sticky bit, is refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_bots_run_folder_is_private_with_no_special_bit() {
    let lab = Lab::new();
    let folder = lab.root.join("run/a");
    private(&folder);
    for (mode, runs) in [
        (0o1700, 0),
        (0o2700, 0),
        (0o4700, 0),
        (0o750, 0),
        (0o700, 1),
    ] {
        std::fs::set_permissions(&folder, PermissionsExt::from_mode(mode)).unwrap();
        let node = start(&lab, LabEngine::default(), vec![lab.bot("a")]).await;
        assert_eq!(node.serving().len(), runs, "{mode:o}: {:?}", node.refused());
        drop(node);
    }
}

/// The engine holds a registration under the bot's name that starts another program: an owner's,
/// or this node's own from a `run` that moved. The bot is refused with the program named, opens
/// no exit, and the registration stays as it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_registration_that_is_not_provably_the_nodes_is_left_and_reported() {
    let lab = Lab::new();
    let engine = LabEngine::default();
    let elsewhere = lab.root.join("old-run/b/provider");
    for bot in ["b", "gone"] {
        engine
            .registered
            .lock()
            .unwrap()
            .insert(bot.into(), elsewhere.clone());
    }
    let node = start(&lab, engine.clone(), vec![lab.bot("a"), lab.bot("b")]).await;
    let [serving, refused, withdrawn] = listed(&node);
    assert_eq!((serving, refused), (vec!["a".into()], vec!["b".into()]));
    assert!(withdrawn.is_empty(), "{withdrawn:?}");
    let reason = &node.refused()[0].reason;
    assert!(
        reason.contains(&elsewhere.display().to_string()),
        "{reason}"
    );
    assert_eq!(engine.registered()["b"], elsewhere);
    assert_eq!(engine.registered()["gone"], elsewhere);
    let mut unproven: Vec<&str> = node.unproven().iter().map(|(b, _)| b.as_str()).collect();
    unproven.sort_unstable();
    assert_eq!(unproven, ["b", "gone"]);
    assert!(!lab.socket("b").exists());
    drop(node);
}

/// Settings the launcher reads but the jail refuses never register: the start runs the jail's own
/// checks. `/usr` is the system's inside every jail, and a state below `~/.config` is a place
/// where a write runs code as the owner.
#[tokio::test(flavor = "multi_thread")]
async fn settings_the_jail_would_refuse_never_register() {
    let lab = Lab::new();
    let mut inside = lab.bot("b");
    inside["launch"]["inside"] = json!("/usr/project");
    let mut state = lab.bot("c");
    let below = lab.root.join("c-home/.config/state");
    std::fs::create_dir_all(&below).unwrap();
    state["launch"]["state"] = json!(below);
    let engine = LabEngine::default();
    let node = start(&lab, engine.clone(), vec![lab.bot("a"), inside, state]).await;
    let [serving, refused, _] = listed(&node);
    assert_eq!(serving, ["a"]);
    assert_eq!(refused, ["b", "c"], "{:?}", node.refused());
    let seen = engine.seen.all();
    for bot in ["b", "c"] {
        assert!(!seen.contains(&format!("register {bot}")), "{seen:?}");
        assert!(!lab.program(bot).exists() && !lab.socket(bot).exists());
    }
    drop(node);
}

/// A reload judges the policy file as the load did. One others may write, a link, a second name
/// or a folder in its place fails the reload, and every tool call is refused until a good one.
#[tokio::test(flavor = "multi_thread")]
async fn a_policy_changed_since_the_start_fails_the_reload() {
    let lab = Lab::new();
    let node = start(&lab, LabEngine::default(), vec![lab.bot("a")]).await;
    let policy = lab.root.join("policy.json");
    let read = async || {
        let args = json!({"threadId": "t-p-a"});
        let answer = tool(&lab.socket("a"), "thread_read", args).await;
        text(&answer).contains("secret of p-a")
    };
    assert!(read().await, "the control");
    let mode = |mode| std::fs::set_permissions(&policy, PermissionsExt::from_mode(mode)).unwrap();
    let mut revision = 1;
    let mut good = async || {
        revision += 1;
        let _ = std::fs::remove_file(&policy);
        lab.policy(revision, &["a", "b"]);
        assert_eq!(node.reload_policy().unwrap(), revision);
        assert!(read().await, "after a good reload");
    };
    let aside = lab.root.join("aside.json");
    good().await;

    mode(0o666);
    assert!(node.reload_policy().is_err(), "others may write it");
    assert!(!read().await, "answered on a refused policy");
    good().await;

    std::fs::hard_link(&policy, &aside).unwrap();
    assert!(node.reload_policy().is_err(), "a second name");
    assert!(!read().await);
    std::fs::remove_file(&aside).unwrap();
    good().await;

    std::fs::rename(&policy, &aside).unwrap();
    std::os::unix::fs::symlink(&aside, &policy).unwrap();
    assert!(node.reload_policy().is_err(), "a link");
    assert!(!read().await);
    good().await;
    drop(node);
}

/// The program of an earlier run is gone before the node first asks the engine anything for
/// the bot: an engine that starts the bot meanwhile finds nothing to run.
#[tokio::test(flavor = "multi_thread")]
async fn the_program_of_an_earlier_run_leaves_first() {
    let lab = Lab::new();
    let engine = LabEngine {
        watch: Some(lab.program("a")),
        ..LabEngine::default()
    };
    lab.earlier_run("a", &engine);
    let node = start(&lab, engine.clone(), vec![lab.bot("a")]).await;
    assert!(node.refused().is_empty(), "{:?}", node.refused());
    let seen = engine.seen.all();
    let first = seen.iter().find(|l| l.starts_with("channel"));
    assert_eq!(
        first.map(String::as_str),
        Some("channel absent"),
        "{seen:?}"
    );
    drop(node);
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

/// Every path below `at`, with its kind, size and content or link.
fn everything(at: &std::path::Path) -> Vec<String> {
    let mut all = Vec::new();
    let mut pending = vec![at.to_owned()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            let meta = std::fs::symlink_metadata(&path).unwrap();
            let held = if meta.is_dir() {
                pending.push(path.clone());
                Vec::new()
            } else {
                std::fs::read(&path).unwrap()
            };
            all.push(format!("{} {:?} {held:?}", path.display(), meta.modified()));
        }
    }
    all.sort();
    all
}

/// The node's start judges a bot's launch and makes nothing of it: nothing new and nothing
/// changed in the bot's places. The first launch then takes the owner's repository as it is at
/// that moment, a commit and a branch made after the node started among it.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_makes_nothing_in_a_bots_places_and_a_launch_sees_the_owners_last_commit() {
    let lab = Lab::new();
    let bot = lab.bot("a");
    let project = lab.root.join("a-project");
    lab.repository(&project);
    let places = ["a-project", "a-private", "a-state"].map(|p| lab.root.join(p));
    let held = || -> Vec<String> { places.iter().flat_map(|p| everything(p)).collect() };
    let before = held();
    let node = start(&lab, LabEngine::default(), vec![bot]).await;
    assert_eq!(node.serving().len(), 1, "{:?}", node.refused());
    let mut changed = held();
    changed.retain(|entry| !before.contains(entry));
    assert!(changed.is_empty(), "{changed:#?}");
    assert_eq!(held().len(), before.len(), "something is gone");

    lab.git(&project, &["checkout", "-qb", "later"]);
    lab.git(&project, &["commit", "-q", "--allow-empty", "-m", "two"]);
    let last = lab.git(&project, &["rev-parse", "HEAD"]);
    let settings = launch::settings::Settings::load(&lab.root.join("run/a/launch.json")).unwrap();
    launch::run::prepare(&settings).unwrap();
    let branch = lab.root.join("a-private/git/refs/heads/later");
    assert_eq!(std::fs::read_to_string(branch).unwrap().trim(), last);
    drop(node);
}

/// The checks still judge what a first launch would make: a bot whose owner's index is split, or
/// whose launcher folder holds something else where its git directory or its mount goes, never
/// registers.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_launch_that_would_fail_never_registers() {
    let lab = Lab::new();
    let bots = ["a", "b", "c", "d"].map(|id| lab.bot(id));
    let split = lab.root.join("b-project");
    lab.repository(&split);
    lab.git(&split, &["update-index", "--split-index"]);
    std::fs::write(lab.root.join("c-private/git"), "").unwrap();
    std::os::unix::fs::symlink("/nonexistent", lab.root.join("d-private/mnt")).unwrap();
    let node = start(&lab, LabEngine::default(), bots.to_vec()).await;
    let [serving, refused, _] = listed(&node);
    assert_eq!(serving, ["a"], "{:?}", node.refused());
    assert_eq!(refused, ["b", "c", "d"]);
    drop(node);
}

/// A launcher folder the launcher cannot write in fails every launch, so it is refused before the
/// bot registers.
#[tokio::test(flavor = "multi_thread")]
async fn a_launcher_folder_that_cannot_be_written_never_registers() {
    let lab = Lab::new();
    let (a, b) = (lab.bot("a"), lab.bot("b"));
    let private = lab.root.join("a-private");
    let mode = |mode| std::fs::set_permissions(&private, PermissionsExt::from_mode(mode)).unwrap();
    mode(0o500);
    let engine = LabEngine::default();
    let node = start(&lab, engine.clone(), vec![a, b]).await;
    mode(0o700);
    let [serving, refused, _] = listed(&node);
    assert_eq!((serving, refused), (vec!["b".into()], vec!["a".into()]));
    let said = &node.refused()[0].reason;
    assert!(
        said.contains("a-private") && said.contains("write"),
        "{said}"
    );
    assert!(!engine.registered().contains_key("a"));
    drop(node);
}

/// Starts `bots`, of which `a` can never pass its checks, and `c`, then calls `release`. Only `a`
/// is refused, at the limit, and never registers.
async fn refused_at_the_limit(lab: &Lab, a: Value, release: impl FnOnce()) {
    let engine = LabEngine::default();
    // Room for a slow machine past the limit.
    let limit = service::bot::CHECK_LIMIT + Duration::from_secs(20);
    let bots = vec![a, lab.bot("c")];
    let node = tokio::time::timeout(limit, start(lab, engine.clone(), bots)).await;
    release();
    let node = node.expect("the start never ended");
    let [serving, refused, _] = listed(&node);
    assert_eq!(serving, ["c"], "{:?}", node.refused());
    assert_eq!(refused, ["a"]);
    let reason = &node.refused()[0].reason;
    assert!(reason.contains("did not end within"), "{reason}");
    assert!(!engine.seen.all().contains(&"register a".to_owned()));
    drop(node);
}

/// A bot whose git never returns is refused at the limit, that git is killed with its child, and
/// the next bot runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_whose_git_never_returns_is_refused_and_the_next_runs() {
    let lab = Lab::new();
    let mut a = lab.bot("a");
    lab.hanging_git(&mut a);
    let mut outlived = Vec::new();
    refused_at_the_limit(&lab, a, || {
        let pids = lab.hung().expect("control: the stand-in ran");
        if !soon(|| pids.iter().all(|pid| !runs(*pid))) {
            pids.iter().for_each(|pid| kill(*pid));
            outlived = pids;
        }
    })
    .await;
    assert!(outlived.is_empty(), "{outlived:?} outlived the limit");
}

/// A bot whose repository holds a file that never answers is refused at the limit, and the next
/// bot runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_whose_repository_never_answers_is_refused_and_the_next_runs() {
    let lab = Lab::new();
    let mut a = lab.bot("a");
    let fifo = lab.silent_file(&mut a);
    refused_at_the_limit(&lab, a, || {
        assert!(fifo.exists(), "control: git answered");
        release(&fifo);
    })
    .await;
}

/// What the launcher refused is still in its file while it is told, so a service that ends in the
/// middle of it leaves it to the next one.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_launcher_refused_goes_only_once_it_is_told() {
    use launch::refused::{What, write};
    let lab = Lab::new();
    let folder = lab.root.join("a-private/refused");
    let left = || std::fs::read_dir(&folder).unwrap().count();
    let bot = lab.bot("a");
    write(&folder, What::Run, "line 3: one").unwrap();
    let mut node = start(&lab, LabEngine::default(), vec![bot]).await;

    let ends = std::panic::AssertUnwindSafe(|| node.refused_runs(|_, _| panic!("it ended here")));
    assert!(std::panic::catch_unwind(ends).is_err(), "control: untold");
    assert_eq!(left(), 1, "gone, and no one was told");
    let mut told = 0;
    node.refused_runs(|_, why| {
        assert!(why.contains("line 3: one"), "{why}");
        assert_eq!(left(), 1, "gone before it was told");
        told += 1;
    });
    assert_eq!((told, left()), (1, 0));
}

/// What the launcher refused is told once, with the bot's name, whether it was there at the start or
/// came later, and all of it when several come at once; another bot's stays its own; a control
/// character of a reason is shown escaped; and a later start tells none of it again.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_launcher_refused_is_told_once_and_for_its_bot_alone() {
    use launch::refused::{What, write};
    let lab = Lab::new();
    let at = |bot: &str| lab.root.join(format!("{bot}-private/refused"));
    let bots = || vec![lab.bot("a"), lab.bot("b")];
    let made = bots();
    write(&at("a"), What::Run, "argument 2: an old one").unwrap();
    let mut node = start(&lab, LabEngine::default(), made).await;
    let told = |node: &mut Node<LabEngine>| -> Vec<(String, String)> {
        let mut new = Vec::new();
        node.refused_runs(|bot, why| new.push((bot.to_string(), why.to_owned())));
        new
    };
    let first = told(&mut node);
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(first[0].0, "a");
    assert!(first[0].1.contains("argument 2: an old one"), "{first:?}");
    assert!(told(&mut node).is_empty(), "told twice");

    // Three between two looks, one of them a session refused for another.
    write(&at("b"), What::Run, "line 3: a new\u{1b}[2J one").unwrap();
    write(&at("b"), What::Session, "another one is open").unwrap();
    write(&at("b"), What::Run, "line 3: a new\u{1b}[2J one").unwrap();
    let new = told(&mut node);
    assert_eq!(new.len(), 3, "{new:?}");
    assert!(new.iter().all(|(bot, _)| bot == "b"));
    let ended = |(_, why): &&(String, String)| {
        why.starts_with("its run was ended") && why.contains("line 3: a new\\u{1b}[2J one")
    };
    assert_eq!(new.iter().filter(ended).count(), 2, "{new:?}");
    let session = |(_, why): &(String, String)| {
        why.starts_with("a session was not started") && why.contains("another one is open")
    };
    assert!(new.iter().any(session), "{new:?}");
    assert!(told(&mut node).is_empty(), "told twice");

    // A file the launcher did not write is said, once, and stays.
    let strange = at("a").join("notes");
    std::fs::write(&strange, "{}").unwrap();
    let said = told(&mut node);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].1.contains("cannot be read"), "{said:?}");
    assert!(told(&mut node).is_empty(), "told twice");
    assert!(strange.exists());
    std::fs::remove_file(&strange).unwrap();
    assert_eq!(node.serving().len(), 2, "both still serve");
    drop(node);
    let mut again = start(&lab, LabEngine::default(), bots()).await;
    assert_eq!(told(&mut again), [], "told again after a restart");
}
