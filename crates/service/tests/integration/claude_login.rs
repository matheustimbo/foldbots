//! A bot whose owner chose `claude-login-in-jail`: what the service writes for its launcher, the
//! exit it opens, and the configurations and policies it refuses. Every login is made up.

#![allow(clippy::unwrap_used)]

use crate::support;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use service::Node;
use support::*;

const MODE: &str = "claude-login-in-jail";
const ACCESS: &str = "sk-ant-oat01-MADE-UP-ACCESS";
const REFRESH: &str = "sk-ant-ort01-MADE-UP-REFRESH";

fn sign_in(folder: &Path) -> PathBuf {
    std::fs::create_dir_all(folder).unwrap();
    let file = folder.join(".credentials.json");
    let login = json!({"claudeAiOauth": {"accessToken": ACCESS, "refreshToken": REFRESH}});
    std::fs::write(&file, login.to_string()).unwrap();
    std::fs::set_permissions(&file, PermissionsExt::from_mode(0o600)).unwrap();
    file
}

/// Bot `id` with the owner's login, in its home's `.claude`.
fn with_login(lab: &Lab, id: &str) -> Value {
    let mut bot = lab.bot(id);
    sign_in(&lab.root.join(format!("{id}-home/.claude")));
    bot["model_credential"] = json!(MODE);
    bot
}

async fn start(lab: &Lab, file: &Value, engine: LabEngine) -> Node<LabEngine> {
    Node::start(lab.config(file), engine).await.unwrap()
}

fn env(lab: &Lab, bot: &str) -> Vec<(String, String)> {
    let written = std::fs::read(lab.root.join(format!("run/{bot}/launch.json"))).unwrap();
    let written: Value = serde_json::from_slice(&written).unwrap();
    serde_json::from_value(written["env"].clone()).unwrap()
}

fn names(env: &[(String, String)]) -> Vec<&str> {
    env.iter().map(|(name, _)| name.as_str()).collect()
}

/// Every file below `at` but logins that holds a made-up token, by its path.
fn holding_a_token(at: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(at).unwrap().flatten() {
        let (path, kind) = (entry.path(), entry.file_type().unwrap());
        if kind.is_dir() {
            found.extend(holding_a_token(&path));
        } else if kind.is_file() && !path.ends_with(".credentials.json") {
            let bytes = std::fs::read(&path).unwrap();
            if String::from_utf8_lossy(&bytes).contains("MADE-UP") {
                found.push(path);
            }
        }
    }
    found
}

/// One bot of each mode side by side. The one with the login has the login's path in its
/// settings, no key and no token; the other's settings are what they always were.
#[tokio::test(flavor = "multi_thread")]
async fn the_mode_is_one_bots_alone_and_no_file_holds_the_token() {
    let lab = Lab::new();
    let engine = LabEngine::default();
    let file = lab.file(
        vec![with_login(&lab, "a"), lab.bot("b")],
        "http://127.0.0.1:9",
    );
    let config = lab.config(&file);
    assert!(!format!("{config:?}").contains("MADE-UP"), "Debug");
    let node = Node::start(config, engine.clone()).await.unwrap();
    assert!(node.refused().is_empty(), "{:?}", node.refused());

    let (a, b) = (env(&lab, "a"), env(&lab, "b"));
    assert_eq!(
        names(&a),
        [
            "ANTHROPIC_BASE_URL",
            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
            "CLAUDE_CODE_DISABLE_AUTO_MEMORY",
            "PATH",
            "FORCE_PROMPT_CACHING_5M",
        ]
    );
    assert_eq!(
        names(&b),
        [
            "ANTHROPIC_BASE_URL",
            "ANTHROPIC_API_KEY",
            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
            "CLAUDE_CODE_DISABLE_AUTO_MEMORY",
            "PATH",
        ]
    );
    let settings = |bot: &str| {
        launch::settings::Settings::load(&lab.root.join(format!("run/{bot}/launch.json"))).unwrap()
    };
    let login = lab.root.join("a-home/.claude/.credentials.json");
    assert_eq!(settings("a").claude_login, Some(login));
    assert_eq!(settings("b").claude_login, None);
    assert_eq!(holding_a_token(&lab.root), [] as [PathBuf; 0]);
    let seen = format!("{:?} {:?}", engine.seen.all(), engine.registered());
    assert!(!seen.contains("MADE-UP"), "the engine got a token");
    drop(node);
}

/// The exit of a bot with the login takes the login's token; the other's removes what its bot
/// sends. Nothing listens upstream, so a call that passes ends with 502.
#[tokio::test(flavor = "multi_thread")]
async fn each_bots_exit_judges_by_its_own_mode() {
    let lab = Lab::new();
    let file = lab.file(
        vec![with_login(&lab, "a"), lab.bot("b")],
        "http://127.0.0.1:9",
    );
    let node = start(&lab, &file, LabEngine::default()).await;
    for (bot, token, status) in [
        ("a", ACCESS, 502),
        ("a", REFRESH, 401),
        ("a", "another", 401),
        ("b", ACCESS, 502),
        ("b", "another", 502),
    ] {
        let request = http::Request::post("/v1/messages")
            .header("host", "x")
            .header("authorization", format!("Bearer {token}"))
            .body(http_body_util::Full::new(bytes::Bytes::from("{}")))
            .unwrap();
        let answer = send(&lab.socket(bot), request).await;
        assert_eq!(answer.status, status, "{bot}");
        assert!(!answer.body.contains("MADE-UP"), "{bot}");
    }
    drop(node);
}

/// With every bot on the login, the owner needs no key at all. With one that is not, the file is
/// refused as it was.
#[tokio::test(flavor = "multi_thread")]
async fn the_owner_needs_no_key_when_every_bot_uses_the_login() {
    let lab = Lab::new();
    let mut file = lab.file(vec![with_login(&lab, "a")], "http://127.0.0.1:9");
    file["upstream"] = json!({"origin": "http://127.0.0.1:9"});
    let node = start(&lab, &file, LabEngine::default()).await;
    assert!(node.refused().is_empty(), "{:?}", node.refused());
    assert_eq!(node.serving().len(), 1);
    drop(node);

    file["bots"] = json!([with_login(&lab, "a"), lab.bot("b")]);
    let error = lab.try_config(&file).unwrap_err().0;
    assert!(
        error.contains("bot b") && error.contains("credential"),
        "{error}"
    );
    let key = lab.root.join("key");
    for half in [json!({"credential": key}), json!({"kind": "bearer"})] {
        let mut upstream = half;
        upstream["origin"] = json!("http://127.0.0.1:9");
        file["upstream"] = upstream;
        let error = lab.try_config(&file).unwrap_err().0;
        assert!(error.contains("credential and kind"), "{error}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn another_configuration_folder_may_be_named() {
    let lab = Lab::new();
    let folder = lab.root.join("work-account");
    let login = sign_in(&folder);
    let mut a = lab.bot("a");
    a["model_credential"] = json!(MODE);
    a["claude_config_dir"] = json!(folder);
    let node = start(
        &lab,
        &lab.file(vec![a], "http://127.0.0.1:9"),
        LabEngine::default(),
    )
    .await;
    assert!(node.refused().is_empty(), "{:?}", node.refused());
    let settings = launch::settings::Settings::load(&lab.root.join("run/a/launch.json")).unwrap();
    assert_eq!(settings.claude_login, Some(login));
    drop(node);
}

/// Each refuses its bot alone, in a sentence that quotes nothing of the login.
#[tokio::test(flavor = "multi_thread")]
async fn a_login_that_is_not_right_refuses_that_bot_alone() {
    type Break = fn(&Lab, &mut Value, &Path);
    let cases: [(&str, Break, &str); 9] = [
        (
            "missing",
            |_, _, f| std::fs::remove_file(f).unwrap(),
            "is not there: sign in",
        ),
        (
            "a link",
            |lab, _, f| {
                std::fs::rename(f, lab.root.join("real")).unwrap();
                std::os::unix::fs::symlink(lab.root.join("real"), f).unwrap();
            },
            "is a link",
        ),
        (
            "open",
            |_, _, f| {
                std::fs::set_permissions(f, PermissionsExt::from_mode(0o644)).unwrap();
            },
            "has mode 644",
        ),
        (
            "not a login",
            |_, _, f| std::fs::write(f, ACCESS).unwrap(),
            "is not the JSON",
        ),
        (
            "a folder others write",
            |_, _, f| {
                std::fs::set_permissions(f.parent().unwrap(), PermissionsExt::from_mode(0o777))
                    .unwrap();
            },
            "others can write",
        ),
        (
            "shown to the bot",
            |_, bot, f| {
                bot["launch"]["read_only"] = json!([f.parent().unwrap()]);
            },
            "is or holds a Claude Code login",
        ),
        (
            "an unknown mode",
            |_, bot, _| bot["model_credential"] = json!("claude-login"),
            "\"claude-login-in-jail\"",
        ),
        (
            "a folder with no mode",
            |lab, bot, _| {
                bot.as_object_mut().unwrap().remove("model_credential");
                bot["claude_config_dir"] = json!(lab.root);
            },
            "claude_config_dir",
        ),
        (
            "a relative folder",
            |_, bot, _| bot["claude_config_dir"] = json!(".claude"),
            "not an absolute path",
        ),
    ];
    for (what, spoil, reason) in cases {
        let lab = Lab::new();
        let mut a = with_login(&lab, "a");
        spoil(
            &lab,
            &mut a,
            &lab.root.join("a-home/.claude/.credentials.json"),
        );
        let file = lab.file(vec![a, lab.bot("b")], "http://127.0.0.1:9");
        let node = start(&lab, &file, LabEngine::default()).await;
        let refused = node.refused();
        assert_eq!(refused.len(), 1, "{what}: {refused:?}");
        assert_eq!(refused[0].bot, "a", "{what}");
        assert!(refused[0].reason.contains(reason), "{what}: {refused:?}");
        assert!(!refused[0].reason.contains("MADE-UP"), "{what}: quoted");
        assert_eq!(node.serving().len(), 1, "{what}");
        drop(node);
    }
}

/// A bot that holds the owner's token gets no publish without the owner's approval: the policy
/// that would give it one is refused, at the start and at a reload. Free imports, and a free
/// publish for a bot in the other mode, are not.
#[tokio::test(flavor = "multi_thread")]
async fn a_policy_that_lets_such_a_bot_publish_alone_is_refused() {
    let lab = Lab::new();
    let policy = |revision: u64, a: &str, b: &str| {
        let bot = |mode: &str| json!({"launch_budget": 0, "projects": {}, "git": {"mode": mode}});
        let policy = json!({"format": 1, "revision": revision, "bots": {"a": bot(a), "b": bot(b)}});
        std::fs::write(lab.root.join("policy.json"), policy.to_string()).unwrap();
    };
    let file = lab.file(
        vec![with_login(&lab, "a"), lab.bot("b")],
        "http://127.0.0.1:9",
    );

    policy(1, "own_branches", "approve");
    let started = Node::start(lab.config(&file), LabEngine::default()).await;
    let error = started.map(drop).unwrap_err().0;
    for word in ["\"a\"", MODE, "own_branches", "approve_push"] {
        assert!(error.contains(word), "{word}: {error}");
    }
    assert!(error.contains("whole diff"), "{error}");
    policy(2, "approve_push", "own_branches");
    let node = start(&lab, &file, LabEngine::default()).await;
    assert_eq!(node.serving().len(), 2, "{:?}", node.refused());
    policy(3, "own_branches", "approve");
    let error = node.reload_policy().unwrap_err().to_string();
    assert!(error.contains(MODE), "{error}");
    policy(4, "approve", "approve");
    assert_eq!(node.reload_policy().unwrap(), 4);
    drop(node);
}

/// The rule holds for each bot on the login, not for the first alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_policy_that_lets_the_second_such_bot_publish_alone_is_refused() {
    let lab = Lab::new();
    let file = lab.file(
        vec![with_login(&lab, "a"), with_login(&lab, "b")],
        "http://127.0.0.1:9",
    );
    let bot = |mode: &str| json!({"launch_budget": 0, "projects": {}, "git": {"mode": mode}});
    let policy = |a: &str, b: &str| {
        let policy = json!({"format": 1, "revision": 1, "bots": {"a": bot(a), "b": bot(b)}});
        std::fs::write(lab.root.join("policy.json"), policy.to_string()).unwrap();
    };
    for (a, b, named) in [
        ("approve", "own_branches", "bot \"b\""),
        ("own_branches", "approve", "bot \"a\""),
    ] {
        policy(a, b);
        let started = Node::start(lab.config(&file), LabEngine::default()).await;
        let error = started.map(drop).unwrap_err().0;
        assert!(error.contains(named) && error.contains(MODE), "{error}");
    }
    policy("approve", "approve");
    let node = start(&lab, &file, LabEngine::default()).await;
    assert_eq!(node.serving().len(), 2, "{:?}", node.refused());
    drop(node);
}

/// A bot that shares a project with one on the login can read the token where that one wrote it.
/// So it publishes nothing alone either, whatever pays for its own calls, and whether or not it
/// is a bot of this configuration.
#[tokio::test(flavor = "multi_thread")]
async fn a_policy_that_lets_a_bot_beside_such_a_bot_publish_alone_is_refused() {
    let lab = Lab::new();
    let file = lab.file(
        vec![with_login(&lab, "a"), lab.bot("b")],
        "http://127.0.0.1:9",
    );
    let policy = |publisher: &str, project: &str, access: &str| {
        let policy = json!({"format": 1, "revision": 1, "bots": {
            "a": {"launch_budget": 0, "projects": {"p-a": ["read"], "p-common": ["launch"]}},
            publisher: {"launch_budget": 0, "projects": {project: [access]},
                        "git": {"mode": "own_branches"}},
        }});
        std::fs::write(lab.root.join("policy.json"), policy.to_string()).unwrap();
    };
    for (publisher, project, access) in [
        ("b", "p-common", "read"),
        ("b", "p-a", "launch"),
        ("not-here", "p-a", "read"),
    ] {
        policy(publisher, project, access);
        let started = Node::start(lab.config(&file), LabEngine::default()).await;
        let error = started.map(drop).unwrap_err().0;
        for word in [
            &format!("bot {publisher:?}"),
            "bot \"a\"",
            MODE,
            "shares a project",
        ] {
            assert!(error.contains(word), "{word}: {error}");
        }
    }
    policy("b", "p-b", "read");
    let node = start(&lab, &file, LabEngine::default()).await;
    assert_eq!(node.serving().len(), 2, "{:?}", node.refused());
    drop(node);
}

/// The rule looks at the projects of every bot on the login, not of the first alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_policy_that_lets_a_bot_beside_the_second_such_bot_publish_alone_is_refused() {
    let lab = Lab::new();
    let file = lab.file(
        vec![with_login(&lab, "a"), with_login(&lab, "b")],
        "http://127.0.0.1:9",
    );
    let policy = json!({"format": 1, "revision": 1, "bots": {
        "a": {"launch_budget": 0, "projects": {"p-a": ["read"]}},
        "b": {"launch_budget": 0, "projects": {"p-b": ["read"]}},
        "c": {"launch_budget": 0, "projects": {"p-b": ["read"]}, "git": {"mode": "own_branches"}},
    }});
    std::fs::write(lab.root.join("policy.json"), policy.to_string()).unwrap();
    let started = Node::start(lab.config(&file), LabEngine::default()).await;
    let error = started.map(drop).unwrap_err().0;
    assert!(
        error.contains("bot \"c\"") && error.contains("bot \"b\""),
        "{error}"
    );
}

/// A bot whose entry says anything of the login and is refused now, for that or not, may have written the token in a project in an
/// earlier run. So it counts as one that has it, whenever and by whomever it is refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_bot_on_the_login_still_keeps_its_neighbour_from_publishing_alone() {
    let lab = Lab::new();
    let file = lab.file(
        vec![with_login(&lab, "a"), lab.bot("b")],
        "http://127.0.0.1:9",
    );
    let policy = |revision: u64, project: &str| {
        let policy = json!({"format": 1, "revision": revision, "bots": {
            "a": {"launch_budget": 0, "projects": {"p-a": ["read"]}},
            "b": {"launch_budget": 0, "projects": {project: ["read"]},
                  "git": {"mode": "own_branches"}},
        }});
        std::fs::write(lab.root.join("policy.json"), policy.to_string()).unwrap();
    };
    let refused_by_the_engine = || {
        let mut config = lab.config(&file);
        config.refuse(service::config::Refusal {
            bot: "a".into(),
            reason: "the engine's".into(),
        });
        config
    };
    let refused_at_load = || {
        let login = lab.root.join("a-home/.claude/.credentials.json");
        let _ = std::fs::remove_file(login);
        lab.config(&file)
    };
    let with = |field: &str, value: Value| {
        let mut file = file.clone();
        let bot = file["bots"][0].as_object_mut().unwrap();
        bot.remove("model_credential");
        bot.insert(field.into(), value);
        lab.config(&file)
    };
    let mistyped = || with("model_credential", json!(format!("{MODE} ")));
    let mode_taken_out = || with("claude_config_dir", json!(lab.root.join("a-home/.claude")));
    let ways: [(&str, &dyn Fn() -> service::config::Config); 4] = [
        ("by the engine", &refused_by_the_engine),
        ("for a mode typed wrong", &mistyped),
        ("for a folder with no mode", &mode_taken_out),
        ("at load", &refused_at_load),
    ];
    for (how, config) in ways {
        policy(1, "p-a");
        let config_now = config();
        assert_eq!(config_now.refused.len(), 1, "{how}");
        let started = Node::start(config_now, LabEngine::default()).await;
        let Err(service::StartError(error)) = started else {
            panic!("{how}: b serves beside a");
        };
        assert!(
            error.contains("bot \"b\"") && error.contains("bot \"a\""),
            "{how}: {error}"
        );

        policy(1, "p-b");
        let node = Node::start(config(), LabEngine::default()).await.unwrap();
        assert_eq!(node.serving().len(), 1, "{how}: {:?}", node.refused());
        policy(2, "p-a");
        let error = node.reload_policy().unwrap_err().to_string();
        assert!(error.contains(MODE), "{how}: {error}");
        drop(node);
    }
}
