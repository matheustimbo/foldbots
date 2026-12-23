//! Bots from the app, in process: made, changed, stopped and forgotten beside running ones, judged
//! alone, and found again after a kill at each step. No jail: that side is `mise run node`.

#![allow(clippy::unwrap_used)]

mod support;

use std::collections::BTreeSet;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use service::app::{Change, Make, No};
use service::config::OwnerKind;
use service::records::{Publishes, State};
use service::steps::Steps;
use service::{Node, Room, StartError};
use support::*;

const LOGIN: &str = "claude-login-in-jail";

/// A lab whose configuration takes bots from the app.
struct App {
    lab: Lab,
    file: Value,
}

impl App {
    /// With the file's bots `bots`, each on the lab's key.
    fn new(bots: &[&str]) -> App {
        let lab = Lab::new();
        private(&lab.root.join("fb"));
        std::fs::create_dir_all(lab.root.join("owner")).unwrap();
        let bots = bots.iter().map(|bot| lab.bot(bot)).collect();
        let mut file = lab.file(bots, "http://127.0.0.1:9");
        file["app"] = json!({
            "home": lab.root.join("fb"),
            "never": [lab.root.join("never")],
            "models": {"strongest": "one", "fastest": "two"},
            "bot": {"provider": "claude-code", "launch": {
                "home": lab.root.join("owner"),
                "provider": "/usr/bin/true",
                "tools": {"bwrap": "/usr/bin/true", "gitfilter": "/usr/bin/true",
                          "entry": "/usr/bin/true", "git": "/usr/bin/git",
                          "fusermount": "/usr/bin/true"},
            }},
        });
        App { lab, file }
    }

    /// The mould's bots on a made-up login of the owner's.
    fn on_login(mut self) -> App {
        let folder = self.lab.root.join("owner/.claude");
        std::fs::create_dir_all(&folder).unwrap();
        let login = folder.join(".credentials.json");
        let text = json!({"claudeAiOauth": {"accessToken": "sk-ant-oat01-MADE-UP",
                                            "refreshToken": "sk-ant-ort01-MADE-UP"}});
        std::fs::write(&login, text.to_string()).unwrap();
        std::fs::set_permissions(&login, PermissionsExt::from_mode(0o600)).unwrap();
        self.file["app"]["bot"]["model_credential"] = json!(LOGIN);
        self
    }

    async fn try_start(&self, engine: &LabEngine) -> Result<Node<LabEngine>, StartError> {
        Node::start(self.lab.config(&self.file), engine.clone()).await
    }

    async fn start(&self, engine: &LabEngine) -> Node<LabEngine> {
        self.try_start(engine).await.unwrap()
    }

    /// An ordinary folder of the owner's to work in.
    fn folder(&self, name: &str) -> PathBuf {
        let folder = self.lab.root.join("work").join(name);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn ask(&self, bot: &str) -> Make {
        self.ask_in(bot, &self.folder(bot))
    }

    fn ask_in(&self, bot: &str, folder: &Path) -> Make {
        Make {
            bot: bot.into(),
            generation: 1,
            folder: folder.to_str().unwrap().into(),
            publishes: Publishes::AsksToSend,
        }
    }

    fn record(&self, bot: &str) -> PathBuf {
        self.lab.root.join(format!("fb/node/bots/{bot}.json"))
    }

    fn places(&self, bot: &str) -> PathBuf {
        self.lab.root.join("fb/bots").join(bot)
    }

    fn socket(&self, bot: &str) -> PathBuf {
        self.places(bot).join("g1/exit").join(node::SOCKET_NAME)
    }

    fn read(&self, bot: &str) -> Value {
        serde_json::from_slice(&std::fs::read(self.record(bot)).unwrap()).unwrap()
    }

    /// Writes `record` over the bot's, as no step would.
    fn write(&self, bot: &str, record: &str) {
        private(&self.lab.root.join("fb/node"));
        private(&self.lab.root.join("fb/node/bots"));
        std::fs::write(self.record(bot), record).unwrap();
        std::fs::set_permissions(self.record(bot), PermissionsExt::from_mode(0o600)).unwrap();
    }

    /// A kept record of `bot` in `folder`, with its places, as an earlier node left them.
    fn kept(&self, bot: &str, folder: &Path) {
        self.write(bot, &self.text(bot, folder, "asksToSend", &json!("kept")));
        private(&self.lab.root.join("fb/bots"));
        for at in ["", "g1", "g1/private", "g1/state"] {
            private(&self.places(bot).join(at));
        }
    }

    fn text(&self, bot: &str, folder: &Path, publishes: &str, state: &Value) -> String {
        json!({"format": 1, "bot": bot, "state": state,
               "now": {"generation": 1, "folder": folder, "made": false, "publishes": publishes}})
        .to_string()
    }

    /// Nothing of `bot` is anywhere.
    fn gone(&self, bot: &str, engine: &LabEngine) {
        assert!(!self.record(bot).exists(), "{bot}'s record");
        assert!(!self.places(bot).exists(), "{bot}'s places");
        assert!(
            !self.lab.root.join("run").join(bot).exists(),
            "{bot}'s run folder"
        );
        assert!(
            !engine.registered().contains_key(bot),
            "{bot}'s registration"
        );
    }
}

/// Whether `bot` of the file answers with what its own project says.
async fn answers(app: &App, bot: &str) -> bool {
    let args = json!({"threadId": format!("t-p-{bot}")});
    let answer = tool(&app.lab.socket(bot), "thread_read", args).await;
    text(&answer).contains(&format!("secret of p-{bot}"))
}

/// Whether the bot from the app has an exit that answers, and reads nothing of the owner's.
async fn answers_with_nothing(app: &App, bot: &str) -> bool {
    let answer = tool(
        &app.socket(bot),
        "thread_read",
        json!({"threadId": "t-p-a"}),
    )
    .await;
    answer.status == 200 && !answer.body.contains("secret of")
}

fn why(node: &Node<LabEngine>, bot: &str) -> String {
    let listed = node.list();
    let listed = listed.iter().find(|l| l.bot == bot).expect("it is listed");
    listed.runs.clone().expect_err("it does not run")
}

fn state(node: &Node<LabEngine>, bot: &str) -> State {
    let listed = node.list();
    let listed = listed.iter().find(|l| l.bot == bot).expect("it is listed");
    listed.record.clone().expect("a record").state
}

fn refusal(node: &Node<LabEngine>, bot: &str) -> String {
    let found = node.refused().iter().find(|r| r.bot == bot);
    found.map(|r| r.reason.clone()).unwrap_or_default()
}

// The section.

#[tokio::test(flavor = "multi_thread")]
async fn a_fault_in_the_section_refuses_the_file_and_names_the_section() {
    let app = App::new(&["a"]);
    app.lab.try_config(&app.file).expect("the control");
    let refused = |change: &dyn Fn(&mut Value), says: &str| {
        let mut file = app.file.clone();
        change(&mut file);
        let error = app.lab.try_config(&file).expect_err(says).to_string();
        assert!(
            error.contains(says) && error.contains("app"),
            "{says}: {error}"
        );
        assert!(!error.contains('\n'), "{error}");
    };
    for field in [
        "project",
        "private",
        "state",
        "socket_dir",
        "socket",
        "port",
    ] {
        refused(
            &|file| file["app"]["bot"]["launch"][field] = json!("/x"),
            &format!("{field:?}, which the node makes"),
        );
    }
    refused(
        &|file| file["app"]["bot"]["launch"]["env"] = json!([["TZ", "UTC"], ["HOME", "/x"]]),
        "HOME, which the node makes",
    );
    let at = |path: &str| json!(app.lab.root.join(path));
    for inside in ["owner/.local/share/fb", "owner/.config/fb"] {
        private(&app.lab.root.join(inside));
        refused(
            &|file| file["app"]["home"] = at(inside),
            "lets no bot write",
        );
    }
    private(&app.lab.root.join("open"));
    let open = PermissionsExt::from_mode(0o750);
    std::fs::set_permissions(app.lab.root.join("open"), open).unwrap();
    refused(&|file| file["app"]["home"] = at("open"), "open");
    refused(&|file| file["app"]["home"] = at("missing"), "missing");
    // A home in a bot's place, or around one, is in that bot's hands.
    private(&app.lab.root.join("a-project/fb"));
    refused(
        &|file| file["app"]["home"] = at("a-project/fb"),
        "a-project",
    );
    refused(
        &|file| file["app"]["never"] = json!(["miniconda3"]),
        "miniconda3",
    );
    refused(
        &|file| file["app"]["models"]["fastest"] = json!(""),
        "models.fastest",
    );
    refused(
        &|file| file["app"]["bot"]["provider"] = json!("other"),
        "other",
    );
    refused(
        &|file| {
            file["upstream"]
                .as_object_mut()
                .unwrap()
                .remove("credential");
            file["upstream"].as_object_mut().unwrap().remove("kind");
            file["bots"] = json!([]);
        },
        "model_credential",
    );
    refused(
        &|file| {
            file["upstream"]["origin"] = json!("http://example.com");
            file["app"]["bot"]["model_credential"] = json!(LOGIN);
        },
        "app.bot",
    );
}

/// Another program that reads the file for its own bots finds each as it is without the section.
#[tokio::test(flavor = "multi_thread")]
async fn the_section_changes_nothing_of_the_files_bots() {
    let mut app = App::new(&["a", "b"]);
    app.file["bots"][0]["launch"]["env"] = json!([["HOME", "/by/hand"], ["TZ", "UTC"]]);
    app.file["app"]["bot"]["launch"]["env"] = json!([["TZ", "CET"]]);
    let mut without = app.file.clone();
    without.as_object_mut().unwrap().remove("app");
    let bots = |file: &Value| {
        let config = app.lab.config(file);
        assert!(config.refused.is_empty(), "{:?}", config.refused);
        format!("{:#?}", config.bots)
    };
    let with = bots(&app.file);
    assert_eq!(with, bots(&without));
    assert_eq!(with.matches("\"HOME\"").count(), 1, "{with}");
    assert!(with.contains("/by/hand"), "{with}");
}

/// The longest id in the last generation still has a socket.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_whose_sockets_would_not_fit_is_refused_by_how_much() {
    let app = App::new(&[]);
    let rest = "/bots/".len() + 32 + "/g9999/exit/".len() + node::SOCKET_NAME.len();
    let fits = node::MAX_SOCKET_PATH - rest - app.lab.root.as_os_str().len() - 1;
    for (length, fine) in [(fits, true), (fits + 1, false)] {
        let home = app.lab.root.join("h".repeat(length));
        private(&home);
        let mut file = app.file.clone();
        file["app"]["home"] = json!(home);
        match app.lab.try_config(&file) {
            Ok(_) => assert!(fine, "{length}"),
            Err(e) => assert!(!fine && e.to_string().contains("1 bytes too long"), "{e}"),
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_section_the_node_takes_no_bot() {
    let mut app = App::new(&["a"]);
    app.file.as_object_mut().unwrap().remove("app");
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    assert!(!node.takes_bots());
    assert_eq!(node.make(app.ask("c")).await, Err(No::NoApp));
    assert_eq!(node.stop("c", 1).await, Err(No::NoApp));
    assert_eq!(node.list(), []);
    assert_eq!(
        std::fs::read_dir(app.lab.root.join("fb")).unwrap().count(),
        0
    );
    assert!(answers(&app, "a").await);
}

// Coming and going beside others.

/// Calls a tool on one connection until told to stop: how many answers came, all of them right.
/// `answered` counts them as they come, for whoever waits for the calls to go on.
async fn keeps_calling(
    socket: PathBuf,
    bot: &'static str,
    stop: Arc<AtomicBool>,
    answered: Arc<AtomicUsize>,
) -> usize {
    let stream = tokio::net::UnixStream::connect(socket).await.unwrap();
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .unwrap();
    tokio::spawn(connection);
    let mut calls = 0;
    while !stop.load(Ordering::Relaxed) {
        let body = json!({"jsonrpc": "2.0", "id": calls, "method": "tools/call", "params":
            {"name": "thread_read", "arguments": {"threadId": format!("t-p-{bot}")}}});
        let request = http::Request::post("/mcp")
            .header("host", "localhost")
            .header("content-type", "application/json")
            .header("accept", "application/json")
            .body(Full::new(Bytes::from(body.to_string())))
            .unwrap();
        sender.ready().await.expect("the connection is still there");
        let answer = sender.send_request(request).await.expect("an answer");
        let body = answer.into_body().collect().await.unwrap().to_bytes();
        let body = String::from_utf8_lossy(&body).into_owned();
        assert!(
            body.contains(&format!("secret of p-{bot}")),
            "{bot}: {body}"
        );
        calls += 1;
        answered.store(calls, Ordering::Relaxed);
    }
    calls
}

#[tokio::test(flavor = "multi_thread")]
async fn a_third_bot_comes_and_goes_and_the_two_lose_no_call() {
    let app = App::new(&["a", "b"]);
    let engine = LabEngine {
        // So that calls of both are under way at every step.
        delay: Duration::from_millis(20),
        ..LabEngine::default()
    };
    let mut node = app.start(&engine).await;
    assert!(node.refused().is_empty(), "{:?}", node.refused());
    let stop = Arc::new(AtomicBool::new(false));
    let answered = ["a", "b"].map(|_| Arc::new(AtomicUsize::new(0)));
    let callers = [("a", &answered[0]), ("b", &answered[1])].map(|(bot, answered)| {
        tokio::spawn(keeps_calling(
            app.lab.socket(bot),
            bot,
            stop.clone(),
            answered.clone(),
        ))
    });
    for _ in 0..3 {
        let before = answered.each_ref().map(|n| n.load(Ordering::Relaxed));
        let made = node.make(app.ask("c")).await.unwrap();
        assert_eq!(made.program, app.lab.program("c"));
        assert_eq!(engine.registered()["c"], made.program);
        assert!(answers_with_nothing(&app, "c").await);
        node.keep("c", 1).await.unwrap();
        let publishes = Some(Publishes::AsksAlways);
        node.change(
            "c",
            1,
            Change {
                publishes,
                ..Change::default()
            },
        )
        .await
        .unwrap();
        node.keep("c", 1).await.unwrap();
        node.stop("c", 1).await.unwrap();
        assert!(!app.socket("c").exists() && !engine.registered().contains_key("c"));
        node.forget("c", 1).await.unwrap();
        app.gone("c", &engine);
        // The two go on being answered after each coming and going, however fast the steps were:
        // a machine that takes the steps faster than the calls must not end the test with too few.
        for (answered, before) in answered.iter().zip(before) {
            let waited = std::time::Instant::now();
            while answered.load(Ordering::Relaxed) < before + 4 {
                assert!(
                    waited.elapsed() < Duration::from_secs(120),
                    "the calls stopped"
                );
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
    }
    stop.store(true, Ordering::Relaxed);
    for caller in callers {
        let calls = caller.await.expect("no call was lost");
        assert!(calls > 10, "{calls}: too few to have met every step");
    }
    let seen = engine.seen.all();
    for bot in ["a", "b"] {
        let times = |what: &str| {
            seen.iter()
                .filter(|l| **l == format!("{what} {bot}"))
                .count()
        };
        assert_eq!((times("register"), times("unregister")), (1, 0), "{bot}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_with_no_bot_takes_one_and_finds_it_at_its_next_start() {
    let app = App::new(&[]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    assert!(node.refused().is_empty() && node.list().is_empty());
    node.make(app.ask("c")).await.unwrap();
    assert_eq!(app.read("c")["state"], "held");
    for at in [
        "fb/node",
        "fb/node/bots",
        "fb/bots",
        "fb/bots/c",
        "fb/bots/c/g1",
    ] {
        let mode = std::fs::metadata(app.lab.root.join(at)).unwrap().mode();
        assert_eq!(mode & 0o7777, 0o700, "{at}");
    }
    assert_eq!(
        std::fs::metadata(app.record("c")).unwrap().mode() & 0o777,
        0o600
    );
    // One not for good yet goes on too.
    for state in ["held", "kept"] {
        drop(node);
        node = app.start(&engine).await;
        assert!(answers_with_nothing(&app, "c").await);
        assert_eq!(app.read("c")["state"], state);
        node.keep("c", 1).await.unwrap();
    }
    node.stop("c", 1).await.unwrap();
    drop(node);
    let node = app.start(&engine).await;
    assert!(node.refused().is_empty(), "{:?}", node.refused());
    assert_eq!(why(&node, "c"), "it was stopped");
    assert!(!engine.registered().contains_key("c"));
}

/// A provider writes in its home. The jail lets it write in its bot's state folder alone, which the
/// mould cannot name.
#[tokio::test(flavor = "multi_thread")]
async fn each_bots_home_is_its_own_state() {
    for own in [None, Some(json!(["TZ", "UTC"]))] {
        let mut app = App::new(&[]);
        if let Some(pair) = &own {
            app.file["app"]["bot"]["launch"]["env"] = json!([pair]);
        }
        let mut node = app.start(&LabEngine::default()).await;
        for bot in ["c", "d"] {
            node.make(app.ask(bot)).await.unwrap();
            let settings = app.lab.root.join(format!("run/{bot}/launch.json"));
            let read = launch::settings::Settings::load(&settings).unwrap();
            let env: Vec<Value> = read.env.iter().map(|pair| json!(pair)).collect();
            let homes: Vec<&Value> = env.iter().filter(|pair| pair[0] == "HOME").collect();
            assert_eq!(homes, [&json!(["HOME", app.places(bot).join("g1/state")])]);
            assert!(own.iter().all(|pair| env.contains(pair)), "{env:?}");
        }
    }
}

/// The computer must hold every running bot's worst and one more.
#[tokio::test(flavor = "multi_thread")]
async fn each_new_bot_counts_the_room_of_all_again() {
    let app = App::new(&["a"]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    let room = |bots: usize| Room {
        memory: service::memory::PER_BOT * bots as u64,
        descriptors: 1_000_000,
    };
    let full = node.make_within(app.ask("c"), room(1)).await;
    assert!(
        matches!(&full, Err(No::Full(why)) if why.contains("memory")),
        "{full:?}"
    );
    app.gone("c", &engine);
    node.make_within(app.ask("c"), room(2)).await.unwrap();
    let full = node.make_within(app.ask("d"), room(2)).await;
    assert!(matches!(full, Err(No::Full(_))), "{full:?}");
    let descriptors = Room {
        descriptors: 1,
        ..room(9)
    };
    let full = node.make_within(app.ask("d"), descriptors).await;
    assert!(
        matches!(&full, Err(No::Full(why)) if why.contains("descriptor limit")),
        "{full:?}"
    );
    assert!(answers(&app, "a").await && answers_with_nothing(&app, "c").await);
}

// Judged alone.

/// Every fault of one bot is that bot's: nothing of it stays, and the others run on.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_touches_what_is_not_its_own_is_refused_alone() {
    let mut app = App::new(&["a"]);
    let root = app.lab.root.clone();
    let tools = root.join("work/tools");
    std::fs::create_dir_all(&tools).unwrap();
    app.file["app"]["bot"]["launch"]["read_only"] = json!([tools]);
    std::fs::create_dir_all(root.join("never/env")).unwrap();
    std::fs::create_dir_all(root.join("a-project/sub")).unwrap();
    std::fs::create_dir_all(root.join("owner/.claude")).unwrap();
    std::fs::write(root.join("owner/.claude/.credentials.json"), "made up").unwrap();
    std::os::unix::fs::symlink(app.folder("real"), root.join("work/link")).unwrap();
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    node.make(app.ask("c")).await.unwrap();
    std::fs::create_dir_all(app.folder("c").join("sub")).unwrap();
    for (folder, says) in [
        ("a-project", "a's project"),
        ("a-project/sub", "a's project"),
        ("a-private", "a's launcher folder"),
        ("a-state", "a's state folder"),
        ("exits/a", "a's"),
        ("work/c", "c's project"),
        ("work/c/sub", "c's project"),
        ("work", "work"),
        ("fb/bots/c/g1/state", "c's state folder"),
        ("fb", "fb"),
        ("fb/node", "records"),
        ("run", "run"),
        ("never", "forbids"),
        ("never/env", "forbids"),
        ("owner/.claude", "login"),
        ("owner", "owner"),
        ("work/link", "link"),
        ("work/missing", "missing"),
        ("key", "key"),
    ] {
        let refused = node.make(app.ask_in("d", &root.join(folder))).await;
        let Err(No::Refused(why)) = refused else {
            panic!("{folder}: {refused:?}");
        };
        assert!(why.contains(says), "{folder}: {why}");
        assert!(!why.contains("made up"), "{why}");
        app.gone("d", &engine);
    }
    let relative = node.make(app.ask_in("d", Path::new("work/d"))).await;
    assert!(matches!(relative, Err(No::Refused(_))), "{relative:?}");
    assert!(answers(&app, "a").await && answers_with_nothing(&app, "c").await);
    node.make(app.ask("d")).await.expect("the control");
}

/// The engine's own paths are the owner's, and only the engine's section says what they are.
#[tokio::test(flavor = "multi_thread")]
async fn a_path_the_engine_said_is_the_owners_is_no_bots_folder() {
    let app = App::new(&["a"]);
    let config = app.lab.config(&app.file);
    let owners = app.folder("engine-keeps");
    let engine = LabEngine::default();
    config
        .owner
        .clone()
        .check("engine folder", &owners, service::config::OwnerKind::Folder)
        .unwrap();
    let mut node = Node::start(config, engine.clone()).await.unwrap();
    let refused = node.make(app.ask_in("c", &owners)).await;
    assert!(
        matches!(&refused, Err(No::Refused(why)) if why.contains("engine folder")),
        "{refused:?}"
    );
    app.gone("c", &engine);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_the_file_has_or_no_bot_may_have_is_refused_before_anything_is_written() {
    let app = App::new(&["a"]);
    let mut file = app.file.clone();
    file["bots"][0]["id"] = json!("Ana");
    let engine = LabEngine::default();
    let mut node = Node::start(app.lab.config(&file), engine).await.unwrap();
    assert_eq!(node.make(app.ask("ana")).await, Err(No::InFile));
    for id in [
        "",
        "Bia",
        "../x",
        "a b",
        "claudeAgent_x/..",
        &"x".repeat(33),
    ] {
        let refused = node.make(app.ask(id.trim_matches('/'))).await;
        assert!(
            matches!(refused, Err(No::Invalid(_))),
            "{id:?}: {refused:?}"
        );
    }
    for generation in [0, 10_000] {
        let ask = Make {
            generation,
            ..app.ask("c")
        };
        assert!(
            matches!(node.make(ask).await, Err(No::Invalid(_))),
            "{generation}"
        );
    }
    let records = app.lab.root.join("fb/node/bots");
    assert_eq!(std::fs::read_dir(records).unwrap().count(), 0);
}

/// What an earlier node left and what someone else wrote: each bad record is one bot's refusal.
#[tokio::test(flavor = "multi_thread")]
async fn a_bad_record_refuses_its_bot_alone() {
    let app = App::new(&["a"]);
    let work = app.folder("w");
    app.kept("good", &app.folder("good"));
    let fine = app.text("x", &work, "asksToSend", &json!("kept"));
    let edited = |change: &dyn Fn(&mut Value)| {
        let mut record: Value = serde_json::from_str(&fine).unwrap();
        change(&mut record);
        record.to_string()
    };
    for (bot, text) in [
        ("garbage", "{\"bot\": \"SECRET-WORD".to_owned()),
        (
            "format",
            edited(&|r| {
                r["bot"] = json!("format");
                r["format"] = json!(2);
            }),
        ),
        ("other", fine.clone()),
        (
            "zero",
            edited(&|r| {
                r["bot"] = json!("zero");
                r["now"]["generation"] = json!(0);
            }),
        ),
        ("Upper", edited(&|r| r["bot"] = json!("Upper"))),
        (
            "more",
            edited(&|r| {
                r["bot"] = json!("more");
                r["more"] = json!("SECRET-WORD");
            }),
        ),
        ("a", edited(&|r| r["bot"] = json!("a"))),
        ("lost", edited(&|r| r["bot"] = json!("lost"))),
    ] {
        app.write(bot, &text);
    }
    std::fs::write(app.lab.root.join("fb/node/bots/README"), "x").unwrap();
    app.write("loose", &fine);
    std::fs::set_permissions(app.record("loose"), PermissionsExt::from_mode(0o666)).unwrap();
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    for (bot, says) in [
        ("garbage", "line 1"),
        ("format", "format 2"),
        ("other", "another bot"),
        ("zero", "generation"),
        ("Upper", "lower case"),
        ("more", "line 1"),
        ("a (from the app)", "configuration has a bot of this name"),
        ("lost", "cannot resolve"),
        ("README", "no record"),
        ("loose", "loose"),
    ] {
        let reason = refusal(&node, bot);
        assert!(reason.contains(says), "{bot}: {reason:?}");
        assert!(!reason.contains("SECRET-WORD"), "{reason}");
    }
    assert_eq!(node.refused().len(), 10, "{:?}", node.refused());
    assert!(answers(&app, "a").await && answers_with_nothing(&app, "good").await);
    // What is not read is not written over or removed.
    assert!(matches!(
        node.make(app.ask("garbage")).await,
        Err(No::Unreadable(_))
    ));
    assert!(matches!(
        node.forget("garbage", 1).await,
        Err(No::Unreadable(_))
    ));
    assert_eq!(node.forget("a", 1).await, Err(No::InFile));
    assert!(app.record("garbage").exists() && app.record("a").exists());
    // And the file's bot runs: the list does not say so of the record's.
    assert!(why(&node, "a").contains("configuration has a bot of this name"));
}

/// A folder of the node's that others may enter is not taken as it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_of_the_nodes_open_to_others_is_refused() {
    let app = App::new(&["a"]);
    let engine = LabEngine::default();
    app.kept("c", &app.folder("c"));
    let held = app.text("c", &app.folder("c"), "asksToSend", &json!("held"));
    app.write("c", &held);
    let mode = |at: &Path, mode| {
        std::fs::set_permissions(at, PermissionsExt::from_mode(mode)).unwrap();
    };
    for shared in ["fb/node", "fb/node/bots", "fb/bots"] {
        let shared = app.lab.root.join(shared);
        mode(&shared, 0o750);
        let error = app.try_start(&engine).await.err().expect("it is open");
        assert!(error.to_string().contains("mode 0700"), "{error}");
        mode(&shared, 0o700);
    }
    for own in ["", "g1", "g1/private", "g1/state"] {
        let own = app.places("c").join(own);
        mode(&own, 0o750);
        let node = app.start(&engine).await;
        let reason = refusal(&node, "c");
        assert!(reason.contains("mode 0700"), "{own:?}: {reason}");
        assert!(answers(&app, "a").await);
        mode(&own, 0o700);
    }
    let node = app.start(&engine).await;
    assert!(
        answers_with_nothing(&app, "c").await,
        "{:?}",
        node.refused()
    );
}

/// Two records of one folder: the one that is for good has it.
#[tokio::test(flavor = "multi_thread")]
async fn of_two_records_that_touch_the_kept_one_runs() {
    let app = App::new(&[]);
    let work = app.folder("w");
    app.kept("zoe", &work);
    app.write("ana", &app.text("ana", &work, "asksToSend", &json!("held")));
    app.write(
        "bia",
        &app.text("bia", &work.join("in"), "asksToSend", &json!("held")),
    );
    std::fs::create_dir_all(work.join("in")).unwrap();
    let node = app.start(&LabEngine::default()).await;
    for bot in ["ana", "bia"] {
        assert!(
            refusal(&node, bot).contains("zoe's project"),
            "{:?}",
            node.refused()
        );
    }
    assert!(answers_with_nothing(&app, "zoe").await);
}

/// The file wins over a record, whatever its bot now names.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_that_touches_a_bot_of_the_file_loses() {
    let app = App::new(&["a"]);
    app.kept("c", &app.lab.root.join("a-project"));
    let node = app.start(&LabEngine::default()).await;
    assert!(
        refusal(&node, "c").contains("a's project"),
        "{:?}",
        node.refused()
    );
    assert!(answers(&app, "a").await);
}

/// Whether a stop of the start says that the bot may know the credential at `path`.
fn says_known(error: &str, path: &Path) -> bool {
    let known = format!("{} as known to that bot", path.display());
    error.contains(&known) && error.contains("replace the credential itself, not only the file")
}

/// What the node runs, reads as a secret or obeys, where a bot from the app writes, stops the node:
/// the bot may have written it. Back in its place, the node starts and the bot runs.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_node_runs_reads_or_obeys_where_an_app_bot_writes_stops_the_start() {
    let app = App::new(&["a"]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    let folder = app.folder("c");
    for bot in ["c", "d"] {
        node.make(app.ask(bot)).await.unwrap();
        node.keep(bot, 1).await.unwrap();
    }
    node.stop("d", 1).await.unwrap();
    app.write("e", "not one the node reads");
    for at in ["", "g1", "g1/state"] {
        private(&app.places("e").join(at));
    }
    let state = |bot: &str| app.places(bot).join("g1/state");
    let outside = app.folder("outside");
    for at in [
        &folder,
        &app.folder("d"),
        &state("c"),
        &state("e"),
        &outside,
    ] {
        std::fs::copy("/usr/bin/true", at.join("program")).unwrap();
        std::fs::write(at.join("secret"), "MADE-UP-KEY").unwrap();
        std::fs::set_permissions(at.join("secret"), PermissionsExt::from_mode(0o600)).unwrap();
        std::fs::copy(app.lab.root.join("policy.json"), at.join("rules")).unwrap();
        private(&at.join("kept"));
    }

    type Edit<'a> = &'a dyn Fn(&mut Value, &Path);
    let launcher: Edit = &|file, at| file["launcher"] = json!(at.join("program"));
    let key: Edit = &|file, at| file["upstream"]["credential"] = json!(at.join("secret"));
    let hand: Edit = &|file, at| {
        file["bots"][0]["launch"]["tools"]["git"] = json!(at.join("program"));
    };
    let mould: Edit = &|file, at| {
        file["app"]["bot"]["launch"]["tools"]["bwrap"] = json!(at.join("program"));
    };
    let login: Edit = &|file, at| {
        std::fs::copy(at.join("secret"), at.join(".credentials.json")).unwrap();
        file["app"]["bot"]["model_credential"] = json!(LOGIN);
        file["app"]["bot"]["claude_config_dir"] = json!(at);
    };
    let rules: Edit = &|file, at| file["policy"] = json!(at.join("rules"));
    let run: Edit = &|file, at| file["run"] = json!(at.join("kept"));
    let root: Edit = &|file, at| file["upstream"]["extra_root"] = json!(at.join("rules"));
    let hand_home: Edit = &|file, at| {
        file["bots"][0]["launch"]["home"] = json!(at.join("kept"));
    };
    let mould_home: Edit = &|file, at| {
        file["app"]["bot"]["launch"]["home"] = json!(at.join("kept"));
    };
    for (edit, field, at, bot) in [
        (rules, "policy", folder.clone(), "c"),
        (rules, "policy", state("c"), "c"),
        (rules, "policy", app.folder("d"), "d"),
        (run, "run", folder.clone(), "c"),
        (root, "upstream.extra_root", folder.clone(), "c"),
        (hand_home, "launch.home", folder.clone(), "c"),
        (mould_home, "app.bot.launch.home", folder.clone(), "c"),
        (launcher, "launcher", folder.clone(), "c"),
        (launcher, "launcher", state("c"), "c"),
        (launcher, "launcher", app.folder("d"), "d"),
        (launcher, "launcher", state("e"), "e"),
        (key, "upstream.credential", folder.clone(), "c"),
        (hand, "launch.tools.git", folder.clone(), "c"),
        (mould, "app.bot.launch.tools.bwrap", folder.clone(), "c"),
        (
            login,
            "the Claude Code login of app.bot",
            folder.clone(),
            "c",
        ),
    ] {
        let mut file = app.file.clone();
        edit(&mut file, &at);
        let started = Node::start(app.lab.config(&file), engine.clone()).await;
        let error = started.err().unwrap_or_else(|| panic!("{field} in {at:?}"));
        let error = error.to_string();
        let path = at.to_str().unwrap();
        let secret = match field {
            "upstream.credential" => Some("secret"),
            "the Claude Code login of app.bot" => Some(".credentials.json"),
            _ => None,
        };
        let way_out = match field {
            "run" => "name in the configuration the place `run` had before",
            _ if secret.is_some() => "a new credential, not the one that is there or a copy of it",
            _ => "a copy from a source you trust, not the one that is there",
        };
        match secret {
            Some(name) => assert!(says_known(&error, &at.join(name)), "{field}: {error}"),
            None => assert!(!error.contains("known to that bot"), "{field}: {error}"),
        }
        for says in [
            path,
            &format!("bot {bot}"),
            "run, read or obey",
            "End its sessions first: stop the engine",
            way_out,
        ] {
            assert!(error.contains(says), "{field}: {error}");
        }
        assert!(error.starts_with(field), "{field}: {error}");
        assert!(
            !error.contains('\n') && !error.contains("MADE-UP"),
            "{error}"
        );
        // Each way out it names lets the node start. One in the bot's own folder goes with that
        // folder, so there it names only the first.
        let mut moved = app.file.clone();
        edit(&mut moved, &outside);
        let started = Node::start(app.lab.config(&moved), LabEngine::default()).await;
        started.unwrap_or_else(|e| panic!("{field} moved out: {e}"));
        let by_hand = [app.record(bot), app.places(bot)];
        let named = by_hand
            .each_ref()
            .map(|p| error.contains(p.to_str().unwrap()));
        if at.starts_with(app.places(bot)) {
            assert!(!error.contains("by hand"), "{error}");
            continue;
        }
        assert_eq!(named, [true, true], "{error}");
        let home = app.lab.root.join("fb");
        let away = format!("move that bot away by hand, out of {}", home.display());
        assert!(error.contains(&away), "{error}");
        assert!(error.contains("its memory"), "{error}");
        let aside = by_hand
            .each_ref()
            .map(|p| app.lab.root.join("aside").join(p.file_name().unwrap()));
        std::fs::create_dir_all(app.lab.root.join("aside")).unwrap();
        for (path, aside) in by_hand.iter().zip(&aside) {
            std::fs::rename(path, aside).unwrap();
        }
        let started = Node::start(app.lab.config(&file), LabEngine::default()).await;
        started.unwrap_or_else(|e| panic!("{field}, {bot} removed: {e}"));
        for (path, aside) in by_hand.iter().zip(&aside) {
            std::fs::rename(aside, path).unwrap();
        }
    }
    drop(node);

    // Each credential there is told, whatever it is that stops the start.
    let mut file = app.file.clone();
    rules(&mut file, &folder);
    login(&mut file, &folder);
    let error = app.lab.config(&file);
    let error = Node::start(error, engine.clone()).await.err().unwrap();
    let error = error.to_string();
    assert!(error.starts_with("policy"), "{error}");
    assert!(
        says_known(&error, &folder.join(".credentials.json")),
        "{error}"
    );

    // The configuration names where the credentials are, and holds none.
    let there = folder.join("node.json");
    app.lab.config(&app.file);
    std::fs::copy(app.lab.root.join("node.json"), &there).unwrap();
    let config = Config::load(&there).unwrap();
    let error = Node::start(config, engine.clone()).await.err().unwrap();
    let error = error.to_string();
    assert!(error.starts_with("the configuration"), "{error}");
    assert!(!error.contains("known to that bot"), "{error}");

    // The engine's folder in the bot's stops it too, with the secrets in it, and so does its
    // session. Around the bot's, it is not the bot's to write, and refuses that bot alone.
    let with = |field: &str, path: &Path, kind| {
        let config = app.lab.config(&app.file);
        config.owner.check(field, path, kind).unwrap();
        Node::start(config, engine.clone())
    };
    for (field, name, kind) in [
        ("engine.base_dir", "kept", OwnerKind::Folder),
        ("engine.session", "secret", OwnerKind::Secret),
    ] {
        let path = folder.join(name);
        let error = with(field, &path, kind).await.err().expect(field);
        let error = error.to_string();
        assert!(error.starts_with(field), "{error}");
        assert!(says_known(&error, &path), "{error}");
    }
    let work = app.lab.root.join("work");
    let around = with("engine.base_dir", &work, OwnerKind::Folder).await;
    let around = around.unwrap();
    assert!(
        refusal(&around, "c").contains("engine.base_dir"),
        "{:?}",
        around.refused()
    );
    assert!(answers(&app, "a").await);
    drop(around);

    let node = app.start(&engine).await;
    assert!(answers(&app, "a").await && answers_with_nothing(&app, "c").await);
    drop(node);

    // Beside them it stops nothing, and there the same clash is the new bot's.
    let beside = app.folder("beside");
    std::fs::copy("/usr/bin/true", beside.join("program")).unwrap();
    let mut file = app.file.clone();
    launcher(&mut file, &beside);
    let mut node = Node::start(app.lab.config(&file), engine).await.unwrap();
    let refused = node.make(app.ask_in("f", &beside)).await;
    assert!(
        matches!(&refused, Err(No::Refused(why)) if why.contains("launcher")),
        "{refused:?}"
    );
    assert!(answers(&app, "a").await && answers_with_nothing(&app, "c").await);
}

/// The engine starts a bot by its program in `run`. With `run` at a new place the node cannot tell
/// that registration for its own; with `run` back at the old one it can.
#[tokio::test(flavor = "multi_thread")]
async fn the_bots_the_engine_has_run_with_run_where_it_was() {
    let app = App::new(&["a"]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    node.make(app.ask("c")).await.unwrap();
    node.keep("c", 1).await.unwrap();
    drop(node);
    let third = app.lab.root.join("third");
    private(&third);
    let mut file = app.file.clone();
    file["run"] = json!(third);
    let node = Node::start(app.lab.config(&file), engine.clone()).await;
    let node = node.unwrap();
    for bot in ["a", "c"] {
        let why = refusal(&node, bot);
        assert!(why.contains("cannot prove its own"), "{bot}: {why}");
    }
    drop(node);
    let node = app.start(&engine).await;
    assert!(node.refused().is_empty(), "{:?}", node.refused());
    assert!(answers(&app, "a").await && answers_with_nothing(&app, "c").await);
}

/// A make refused for its folder is refused before anything of it is written or asked of the engine:
/// what a stop there left would be a record of that folder.
#[tokio::test(flavor = "multi_thread")]
async fn a_make_refused_for_its_folder_writes_nothing() {
    let mut app = App::new(&["a"]);
    let git = app.folder("tools").join("git");
    std::fs::copy("/usr/bin/true", &git).unwrap();
    app.file["app"]["bot"]["launch"]["tools"]["git"] = json!(git);
    let engine = LabEngine::default();
    let mut config = app.lab.config(&app.file);
    let done = Arc::new(AtomicUsize::new(0));
    let count = done.clone();
    config.app.as_mut().unwrap().steps = Steps::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    let mut node = Node::start(config, engine.clone()).await.unwrap();
    node.make(app.ask("zed")).await.unwrap();
    let before = (done.load(Ordering::Relaxed), engine.seen.all());
    for (folder, says) in [
        (app.folder("zed"), "zed's project"),
        (app.folder("tools"), "app.bot.launch.tools.git"),
        (app.lab.root.join("a-project"), "a's project"),
        (app.lab.root.join("run"), "run"),
        (app.lab.root.join("owner"), "app.bot.launch.home"),
    ] {
        let refused = node.make(app.ask_in("abc", &folder)).await;
        assert!(
            matches!(&refused, Err(No::Refused(why))
                if why.contains(says) && !why.contains("not start")),
            "{folder:?}: {refused:?}"
        );
        let after = (done.load(Ordering::Relaxed), engine.seen.all());
        assert_eq!(after, before, "{folder:?}");
        app.gone("abc", &engine);
    }
}

/// A bot on its way out takes no folder from one that stays, whatever their names.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_being_undone_takes_no_folder_from_another() {
    for (stays, ran) in [("kept", true), ("kept", false), ("held", true)] {
        let app = App::new(&["a"]);
        let work = app.folder("w");
        for (bot, state) in [
            ("zed", json!(stays)),
            ("abc", json!({"undoing": {"ran": ran}})),
        ] {
            app.kept(bot, &work);
            app.write(bot, &app.text(bot, &work, "asksToSend", &state));
        }
        let own = app.places("abc").join("g1/private");
        let session = std::fs::File::create(launch::settings::Private::at(&own).lock()).unwrap();
        session.lock().unwrap();
        let engine = LabEngine::default();
        let node = app.start(&engine).await;
        assert!(
            answers_with_nothing(&app, "zed").await,
            "{:?}",
            node.refused()
        );
        assert_eq!(engine.registered()["zed"], app.lab.program("zed"));
        assert!(refusal(&node, "abc").contains("still runs"));
        drop((node, session));
        let node = app.start(&engine).await;
        assert!(
            answers_with_nothing(&app, "zed").await,
            "{:?}",
            node.refused()
        );
        app.gone("abc", &engine);
        assert!(
            node.warnings().iter().any(|line| line.contains("bot abc")),
            "{:?}",
            node.warnings()
        );
    }
}

/// While its session runs, one being undone still has its folder.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_being_undone_keeps_its_folder_until_it_is_gone() {
    let app = App::new(&[]);
    let engine = LabEngine::default();
    let work = app.folder("w");
    app.kept("abc", &work);
    let undoing = json!({"undoing": {"ran": true}});
    app.write("abc", &app.text("abc", &work, "asksToSend", &undoing));
    let own = app.places("abc").join("g1/private");
    let session = std::fs::File::create(launch::settings::Private::at(&own).lock()).unwrap();
    session.lock().unwrap();
    let mut node = app.start(&engine).await;
    let taken = node.make(app.ask_in("d", &work)).await;
    assert!(
        matches!(&taken, Err(No::Refused(why)) if why.contains("abc's project")),
        "{taken:?}"
    );
    drop(session);
    node.take_back("abc", 1).await.unwrap();
    node.make(app.ask_in("d", &work)).await.unwrap();
}

/// A bot that never ran wrote nothing in the folder it was to work in, so what the node obeys there
/// is as the owner left it. One that may have run stops the node, whatever became of it.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_bot_that_may_have_run_stops_the_start() {
    let app = App::new(&["a"]);
    let work = app.folder("c");
    let policy = work.join("rules");
    std::fs::copy(app.lab.root.join("policy.json"), &policy).unwrap();
    let mut file = app.file.clone();
    file["policy"] = json!(policy);
    let undoing = |ran: bool| json!({"undoing": {"ran": ran}});
    let before = json!({"changing": {"before": {"generation": 1, "folder": work, "made": false,
                                               "publishes": "asksAlways"}}});
    // What is where the launcher makes the bot's git before its first session.
    let (nothing, git, link, closed) = ("nothing", "git", "a broken link", "a closed folder");
    for (state, generation, there, stops) in [
        (json!("held"), 1, nothing, false),
        (json!("held"), 1, git, true),
        (json!("held"), 7, nothing, false),
        (json!("held"), 7, git, true),
        (json!("held"), 1, link, true),
        // It cannot be told, so it may have run.
        (json!("held"), 1, closed, true),
        (undoing(false), 1, nothing, false),
        // It began as its making was taken back.
        (undoing(false), 1, git, true),
        (undoing(false), 7, git, true),
        (undoing(true), 1, nothing, true),
        (json!("kept"), 1, nothing, true),
        (before, 1, nothing, true),
        (json!({"leaving": {"forgetting": false}}), 1, nothing, true),
        (json!({"leaving": {"forgetting": true}}), 1, nothing, true),
    ] {
        let _ = std::fs::remove_dir_all(app.places("c"));
        app.kept("c", &work);
        let text = app.text("c", &work, "asksToSend", &state);
        let mut record: Value = serde_json::from_str(&text).unwrap();
        record["now"]["generation"] = json!(generation);
        app.write("c", &record.to_string());
        let own = app.places("c").join(format!("g{generation}"));
        for at in ["", "private", "state"] {
            private(&own.join(at));
        }
        let at = launch::settings::Private::at(&own.join("private")).git();
        match there {
            "git" => private(&at),
            "a broken link" => std::os::unix::fs::symlink("nowhere", &at).unwrap(),
            _ => {}
        }
        let mode = |mode| std::fs::Permissions::from_mode(mode);
        if there == closed {
            std::fs::set_permissions(own.join("private"), mode(0)).unwrap();
        }
        let engine = LabEngine::default();
        let started = Node::start(app.lab.config(&file), engine.clone()).await;
        if there == closed {
            std::fs::set_permissions(own.join("private"), mode(0o700)).unwrap();
        }
        assert_eq!(started.is_err(), stops, "{state} g{generation} {there}");
        let Ok(node) = started else { continue };
        assert!(answers(&app, "a").await, "{state}");
        assert!(!engine.registered().contains_key("c"));
        if state == json!("held") {
            assert!(
                refusal(&node, "c").contains("policy"),
                "{:?}",
                node.refused()
            );
        } else {
            app.gone("c", &engine);
            assert!(node.warnings().iter().any(|line| line.contains("bot c")));
        }
    }
}

/// What shows that a bot ran goes with its places. A stop between them and its record leaves one that
/// says it did, also when its session began after its making was taken back.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_left_without_its_places_says_that_the_bot_ran() {
    let app = App::new(&["a"]);
    let work = app.folder("c");
    std::fs::copy(app.lab.root.join("policy.json"), work.join("rules")).unwrap();
    let undoing = json!({"undoing": {"ran": false}});
    app.kept("c", &work);
    app.write("c", &app.text("c", &work, "asksToSend", &undoing));
    private(&launch::settings::Private::at(&app.places("c").join("g1/private")).git());
    let engine = LabEngine::default();
    let mut config = app.lab.config(&app.file);
    let left = Arc::new(Mutex::new(None));
    let (found, places, record) = (left.clone(), app.places("c"), app.record("c"));
    config.app.as_mut().unwrap().steps = Steps::new(move || {
        if !places.exists()
            && let Ok(text) = std::fs::read_to_string(&record)
        {
            *found.lock().unwrap() = Some(text);
        }
    });
    drop(Node::start(config, engine.clone()).await.unwrap());
    app.gone("c", &engine);
    let left = left.lock().unwrap().take();
    app.write("c", &left.expect("the record goes after the places"));
    let mut file = app.file.clone();
    file["policy"] = json!(work.join("rules"));
    let started = Node::start(app.lab.config(&file), engine).await;
    let error = started.err().expect("the bot may have written the policy");
    assert!(error.to_string().starts_with("policy"), "{error}");
}

/// A bot of the file whose place is named through a link in the folder of a bot from the app would
/// have its place where that bot says.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_with_a_link_on_the_way_to_a_file_bots_place_is_no_bots() {
    let mut app = App::new(&["a", "b"]);
    let work = app.folder("c");
    let project = app.lab.root.join("b-project");
    std::os::unix::fs::symlink(&project, work.join("way")).unwrap();
    std::os::unix::fs::symlink(&project, app.lab.root.join("work/to-b")).unwrap();
    app.file["bots"][1]["launch"]["project"] = json!(work.join("way"));
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    for (folder, says) in [("c", "a link in bot c's project"), ("to-b", "b's project")] {
        let ask = app.ask_in("c", &app.lab.root.join("work").join(folder));
        let refused = node.make(ask).await;
        assert!(
            matches!(&refused, Err(No::Refused(why)) if why.contains(says)),
            "{folder}: {refused:?}"
        );
        app.gone("c", &engine);
    }
    std::fs::remove_file(work.join("way")).unwrap();
    app.file["bots"][1]["launch"]["project"] = json!(project);
    let mut node = app.start(&engine).await;
    node.make(app.ask("c")).await.expect("the control");
}

/// What the mould shows every bot is not the node's records. A folder around them holds the bot's
/// own places too, and is refused for that.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_only_path_does_not_show_the_records() {
    let mut app = App::new(&["a"]);
    let engine = LabEngine::default();
    drop(app.start(&engine).await);
    for path in ["fb/node", "fb/node/bots"] {
        app.file["app"]["bot"]["launch"]["read_only"] = json!([app.lab.root.join(path)]);
        let mut node = app.start(&engine).await;
        let refused = node.make(app.ask("c")).await;
        assert!(
            matches!(&refused, Err(No::Refused(why))
                if why.contains("read-only path") && why.contains("node's own records")),
            "{path}: {refused:?}"
        );
    }
}

/// A bot stopped or refused keeps its folder until it is forgotten.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_bots_folder_is_still_its_own() {
    let app = App::new(&[]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    node.make(app.ask("c")).await.unwrap();
    node.keep("c", 1).await.unwrap();
    node.stop("c", 1).await.unwrap();
    for _ in 0..2 {
        let taken = node.make(app.ask_in("d", &app.folder("c"))).await;
        assert!(
            matches!(&taken, Err(No::Refused(why)) if why.contains("c's project")),
            "{taken:?}"
        );
        drop(node);
        node = app.start(&engine).await;
    }
    node.forget("c", 1).await.unwrap();
    node.make(app.ask_in("d", &app.folder("c"))).await.unwrap();
}

// The forbidden pair.

#[tokio::test(flavor = "multi_thread")]
async fn a_bot_on_the_owners_login_that_publishes_by_itself_is_refused_alone() {
    let app = App::new(&["a"]).on_login();
    let engine = LabEngine::default();
    let mut config = app.lab.config(&app.file);
    let done = Arc::new(AtomicUsize::new(0));
    let count = done.clone();
    config.app.as_mut().unwrap().steps = Steps::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    let mut node = Node::start(config, engine.clone()).await.unwrap();
    let before = done.load(Ordering::Relaxed);
    let alone = Make {
        publishes: Publishes::OnItsOwn,
        ..app.ask("c")
    };
    assert_eq!(node.make(alone.clone()).await, Err(No::LoginMayNotPublish));
    assert_eq!(done.load(Ordering::Relaxed), before, "it wrote something");
    app.gone("c", &engine);
    assert!(answers(&app, "a").await, "the others' tools");
    node.make(app.ask("c")).await.unwrap();
    node.keep("c", 1).await.unwrap();
    let change = Change {
        publishes: Some(Publishes::OnItsOwn),
        ..Change::default()
    };
    assert_eq!(
        node.change("c", 1, change.clone()).await,
        Err(No::LoginMayNotPublish)
    );
    assert_eq!(app.read("c")["now"]["publishes"], "asksToSend");
    assert_eq!(app.read("c")["state"], "kept");
    assert!(answers(&app, "a").await && answers_with_nothing(&app, "c").await);

    // Written by another hand, or by a node whose mould was not on the login yet.
    drop(node);
    app.write(
        "c",
        &app.text("c", &app.folder("c"), "onItsOwn", &json!("kept")),
    );
    let mut node = app.start(&engine).await;
    assert!(
        refusal(&node, "c").contains("no one looking"),
        "{:?}",
        node.refused()
    );
    assert!(!app.socket("c").exists() && !engine.registered().contains_key("c"));
    assert!(answers(&app, "a").await, "the others' tools");
    let taken = node.make(app.ask_in("d", &app.folder("c"))).await;
    assert!(
        matches!(&taken, Err(No::Refused(why)) if why.contains("c's project")),
        "refused, it still has its folder: {taken:?}"
    );
    app.lab.policy(2, &["a"]);
    assert_eq!(node.reload_policy().unwrap(), 2);
    assert!(answers(&app, "a").await, "after a reload");
    // The way out is the app's: another rule.
    let publishes = Some(Publishes::AsksToSend);
    node.change(
        "c",
        1,
        Change {
            publishes,
            ..Change::default()
        },
    )
    .await
    .unwrap();
    assert!(answers_with_nothing(&app, "c").await);

    // With no login in the mould the same choice is the owner's to make.
    drop(node);
    let mut app = app;
    app.file["app"]["bot"]
        .as_object_mut()
        .unwrap()
        .remove("model_credential");
    std::fs::remove_file(app.lab.root.join("owner/.claude/.credentials.json")).unwrap();
    let mut node = app.start(&engine).await;
    node.keep("c", 1).await.unwrap();
    node.change("c", 1, change).await.unwrap();
}

/// A change goes back only to what the bot may still do: the mould came to the owner's login after
/// it was asked for.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_is_not_taken_back_to_the_forbidden_pair() {
    let app = App::new(&["a"]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    let alone = Make {
        publishes: Publishes::OnItsOwn,
        ..app.ask("c")
    };
    node.make(alone).await.unwrap();
    node.keep("c", 1).await.unwrap();
    let asks = Change {
        publishes: Some(Publishes::AsksToSend),
        ..Change::default()
    };
    node.change("c", 1, asks).await.unwrap();
    drop(node);

    let app = app.on_login();
    let mut node = app.start(&engine).await;
    assert!(answers_with_nothing(&app, "c").await, "what it is now may");
    let written = std::fs::read(app.record("c")).unwrap();
    for _ in 0..2 {
        let no = node.take_back("c", 1).await.unwrap_err();
        assert_eq!(no, No::CannotGoBack);
        assert!(no.to_string().contains("keep"), "{no}");
        assert_eq!(std::fs::read(app.record("c")).unwrap(), written);
    }
    assert!(answers(&app, "a").await && answers_with_nothing(&app, "c").await);
    node.keep("c", 1).await.unwrap();
    assert_eq!(state(&node, "c"), State::Kept);
    drop(node);
    let node = app.start(&engine).await;
    assert!(node.refused().is_empty(), "{:?}", node.refused());
    assert_eq!(app.read("c")["now"]["publishes"], "asksToSend");
}

// The owner's policy file.

#[tokio::test(flavor = "multi_thread")]
async fn the_owners_reload_goes_on_by_the_files_own_revisions() {
    let app = App::new(&["a"]);
    app.lab.policy(7, &["a"]);
    let mut node = app.start(&LabEngine::default()).await;
    for bot in ["c", "d", "e"] {
        node.make(app.ask(bot)).await.unwrap();
    }
    app.lab.policy(8, &["a"]);
    assert_eq!(node.reload_policy().unwrap(), 8);
    assert!(answers(&app, "a").await && answers_with_nothing(&app, "c").await);

    // An edit waits for the owner's word, and a bot that comes or goes is not it.
    app.lab.policy(9, &[]);
    node.make(app.ask("f")).await.unwrap();
    node.take_back("d", 1).await.unwrap();
    assert!(
        answers(&app, "a").await,
        "an edit nobody announced took hold"
    );
    assert_eq!(node.reload_policy().unwrap(), 9);
    assert!(!answers(&app, "a").await);

    // An older file, or another under the same number, is refused as ever.
    app.lab.policy(8, &["a"]);
    node.reload_policy().unwrap_err();
    app.lab.policy(9, &["a"]);
    node.reload_policy().unwrap_err();
    assert!(!answers(&app, "a").await);
    node.take_back("e", 1).await.unwrap();
    assert!(
        !answers(&app, "a").await,
        "a bot that goes brought a refused file back"
    );
    app.lab.policy(10, &["a"]);
    assert_eq!(node.reload_policy().unwrap(), 10);
    assert!(answers(&app, "a").await && answers_with_nothing(&app, "c").await);

    // Nor does the last good one come back after a reload that failed.
    app.lab.policy(9, &["a"]);
    node.reload_policy().unwrap_err();
    assert!(!answers(&app, "a").await);
    node.make(app.ask("d")).await.unwrap();
    node.take_back("c", 1).await.unwrap();
    assert!(!answers(&app, "a").await, "the policy before the bad one");
}

// The steps.

#[tokio::test(flavor = "multi_thread")]
async fn each_step_twice_is_once_and_a_step_out_of_turn_changes_nothing() {
    let app = App::new(&[]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    let to = |publishes| Change {
        publishes: Some(publishes),
        ..Change::default()
    };
    let open = |answer: Result<(), No>| matches!(answer, Err(No::Open(_)));

    assert_eq!(node.keep("c", 1).await, Err(No::Unknown));
    assert_eq!(node.take_back("c", 1).await, Ok(()));
    assert_eq!(node.forget("c", 1).await, Ok(()));
    let made = node.make(app.ask("c")).await.unwrap();
    assert_eq!(node.make(app.ask("c")).await.unwrap(), made);
    let other = Make {
        publishes: Publishes::AsksAlways,
        ..app.ask("c")
    };
    assert_eq!(node.make(other).await, Err(No::Exists));
    let next = Make {
        generation: 2,
        ..app.ask("c")
    };
    assert_eq!(node.make(next).await, Err(No::Exists));
    assert!(No::Exists.to_string().contains("generation"));
    assert!(open(node.stop("c", 1).await) && open(node.forget("c", 1).await));
    assert!(open(node.change("c", 1, to(Publishes::AsksAlways)).await));
    for answer in [
        node.keep("c", 2).await,
        node.take_back("c", 2).await,
        node.stop("c", 2).await,
        node.forget("c", 2).await,
        node.change("c", 2, to(Publishes::AsksAlways)).await,
    ] {
        assert_eq!(answer, Err(No::OtherGeneration(1)));
    }
    assert_eq!(state(&node, "c"), State::Held);

    for _ in 0..2 {
        node.keep("c", 1).await.unwrap();
        // For good now: nothing to take back.
        node.take_back("c", 1).await.unwrap();
        assert_eq!(state(&node, "c"), State::Kept);
        assert_eq!(node.make(app.ask("c")).await.unwrap(), made);
    }
    assert!(
        open(node.forget("c", 1).await),
        "one that runs is stopped first"
    );

    for _ in 0..2 {
        node.change("c", 1, to(Publishes::AsksAlways))
            .await
            .unwrap();
        assert_eq!(app.read("c")["now"]["publishes"], "asksAlways");
        assert_eq!(
            app.read("c")["state"]["changing"]["before"]["publishes"],
            "asksToSend"
        );
    }
    assert!(open(node.change("c", 1, to(Publishes::OnItsOwn)).await));
    assert!(open(node.stop("c", 1).await));
    for _ in 0..2 {
        node.take_back("c", 1).await.unwrap();
        assert_eq!(app.read("c")["now"]["publishes"], "asksToSend");
        assert_eq!(state(&node, "c"), State::Kept);
    }
    let folder = Some(app.folder("other").to_str().unwrap().to_owned());
    let moved = Change {
        folder,
        ..Change::default()
    };
    assert_eq!(node.change("c", 1, moved).await, Err(No::NoNewFolder));

    std::fs::write(app.places("c").join("g1/state/memory"), "kept").unwrap();
    for _ in 0..2 {
        node.stop("c", 1).await.unwrap();
        assert!(!app.socket("c").exists() && !engine.registered().contains_key("c"));
        assert_eq!(state(&node, "c"), State::Leaving { forgetting: false });
    }
    assert!(open(node.keep("c", 1).await));
    assert!(matches!(node.make(app.ask("c")).await, Err(No::Open(_))));
    node.take_back("c", 1).await.unwrap();
    assert!(answers_with_nothing(&app, "c").await, "it came back");
    let memory = std::fs::read_to_string(app.places("c").join("g1/state/memory"));
    assert_eq!(memory.unwrap(), "kept");

    std::fs::write(app.folder("c").join("work"), "the owner's").unwrap();
    node.stop("c", 1).await.unwrap();
    for _ in 0..2 {
        node.forget("c", 1).await.unwrap();
        app.gone("c", &engine);
    }
    let work = std::fs::read_to_string(app.folder("c").join("work"));
    assert_eq!(work.unwrap(), "the owner's");
    assert_eq!(node.list(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bot_the_engine_does_not_take_leaves_nothing() {
    let app = App::new(&["a"]);
    let engine = LabEngine {
        refuse: vec!["c".into()],
        ..LabEngine::default()
    };
    let mut node = app.start(&engine).await;
    let refused = node.make(app.ask("c")).await;
    assert!(matches!(refused, Err(No::NotStarted(_))), "{refused:?}");
    app.gone("c", &engine);
    // Nor does one whose name the engine already starts something else for, and that stays.
    let elsewhere = PathBuf::from("/srv/elsewhere/provider");
    engine
        .registered
        .lock()
        .unwrap()
        .insert("d".into(), elsewhere.clone());
    let refused = node.make(app.ask("d")).await;
    assert!(
        matches!(&refused, Err(No::NotStarted(why)) if why.contains("elsewhere")),
        "{refused:?}"
    );
    assert_eq!(engine.registered()["d"], elsewhere);
    assert!(!app.record("d").exists() && !app.places("d").exists());
    assert!(answers(&app, "a").await);
}

/// A bot that was for good and does not run is not made by asking again, and nor is it lost.
#[tokio::test(flavor = "multi_thread")]
async fn a_make_of_a_kept_bot_that_does_not_run_says_so() {
    let app = App::new(&[]);
    let engine = LabEngine::default();
    app.kept("c", &app.folder("c"));
    let private = app.places("c").join("g1/private");
    std::fs::remove_dir(&private).unwrap();
    let mut node = app.start(&engine).await;
    let reason = why(&node, "c");
    assert!(reason.contains("private"), "{reason}");
    for _ in 0..2 {
        assert_eq!(
            node.make(app.ask("c")).await,
            Err(No::DoesNotRun(reason.clone()))
        );
        assert_eq!(state(&node, "c"), State::Kept);
        assert!(app.places("c").join("g1/state").exists());
    }
    crate::private(&private);
    drop(node);
    let mut node = app.start(&engine).await;
    node.make(app.ask("c")).await.unwrap();
}

/// What cannot be undone is told and still known, so it can be asked again.
#[tokio::test(flavor = "multi_thread")]
async fn a_withdrawal_the_engine_refuses_keeps_the_record() {
    let app = App::new(&[]);
    let engine = LabEngine {
        refuse_unregister: vec!["c".into()],
        ..LabEngine::default()
    };
    let mut node = app.start(&engine).await;
    node.make(app.ask("c")).await.unwrap();
    let stays = node.take_back("c", 1).await;
    assert!(
        matches!(&stays, Err(No::Stays(why)) if why.contains("withdraw")),
        "{stays:?}"
    );
    assert!(!app.socket("c").exists(), "it still serves");
    assert!(app.record("c").exists() && app.places("c").exists());
    drop(node);
    let engine = LabEngine {
        refuse_unregister: Vec::new(),
        ..engine
    };
    let mut node = app.start(&engine).await;
    node.take_back("c", 1).await.unwrap();
    app.gone("c", &engine);
}

/// The launcher holds a bot's lock for as long as its session runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_whose_session_runs_keeps_its_places_until_it_ends() {
    let app = App::new(&[]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    node.make(app.ask("c")).await.unwrap();
    let own = app.places("c").join("g1/private");
    let private = launch::settings::Private::at(&own);
    let session = std::fs::File::create(private.lock()).unwrap();
    session.lock().unwrap();
    for _ in 0..2 {
        assert_eq!(node.take_back("c", 1).await, Err(No::StillRuns));
        assert!(app.record("c").exists() && app.places("c").join("g1/state").exists());
        assert!(!app.socket("c").exists() && !engine.registered().contains_key("c"));
        // It is on its way out, whatever is asked, and a start does not bring it back.
        assert!(matches!(node.keep("c", 1).await, Err(No::Open(_))));
        assert!(matches!(node.make(app.ask("c")).await, Err(No::Open(_))));
        drop(node);
        node = app.start(&engine).await;
        assert!(refusal(&node, "c").contains("still runs"));
        assert!(!app.socket("c").exists() && !engine.registered().contains_key("c"));
    }
    drop(session);
    node.take_back("c", 1).await.unwrap();
    app.gone("c", &engine);
}

/// A take back that a session cut short is ended by the next start alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_taken_back_does_not_start_again() {
    let app = App::new(&[]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    node.make(app.ask("c")).await.unwrap();
    let own = app.places("c").join("g1/private");
    let session = std::fs::File::create(launch::settings::Private::at(&own).lock()).unwrap();
    session.lock().unwrap();
    std::fs::create_dir(launch::settings::Private::at(&own).git()).unwrap();
    for _ in 0..2 {
        assert_eq!(node.take_back("c", 1).await, Err(No::StillRuns));
        assert_eq!(app.read("c")["state"], json!({"undoing": {"ran": true}}));
    }
    drop(node);
    drop(session);
    let node = app.start(&engine).await;
    assert_eq!(node.list(), []);
    app.gone("c", &engine);
}

/// Nor does one whose making failed, and of which something stayed.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_whose_making_failed_does_not_start_later() {
    let app = App::new(&[]);
    app.kept("c", &app.folder("c"));
    let held = app.text("c", &app.folder("c"), "asksToSend", &json!("held"));
    app.write("c", &held);
    let own = app.places("c").join("g1/private");
    let session = std::fs::File::create(launch::settings::Private::at(&own).lock()).unwrap();
    session.lock().unwrap();
    let engine = LabEngine {
        refuse: vec!["c".into()],
        ..LabEngine::default()
    };
    let mut node = app.start(&engine).await;
    let failed = node.make(app.ask("c")).await;
    assert!(
        matches!(&failed, Err(No::Stays(why)) if why.contains("still runs")),
        "{failed:?}"
    );
    assert_eq!(app.read("c")["state"], json!({"undoing": {"ran": false}}));
    drop(node);
    drop(session);
    let engine = LabEngine::default();
    let node = app.start(&engine).await;
    assert_eq!(node.list(), []);
    app.gone("c", &engine);
}

/// Once its removal for good has begun, no step brings a bot back, nor does a start.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_being_forgotten_does_not_come_back() {
    let app = App::new(&[]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    node.make(app.ask("c")).await.unwrap();
    node.keep("c", 1).await.unwrap();
    node.stop("c", 1).await.unwrap();
    let own = app.places("c").join("g1/private");
    let session = std::fs::File::create(launch::settings::Private::at(&own).lock()).unwrap();
    session.lock().unwrap();
    for _ in 0..2 {
        assert_eq!(node.forget("c", 1).await, Err(No::StillRuns));
        assert_eq!(node.take_back("c", 1).await, Err(No::Forgotten));
        assert!(matches!(node.keep("c", 1).await, Err(No::Open(_))));
        assert!(matches!(node.make(app.ask("c")).await, Err(No::Open(_))));
        assert_eq!(state(&node, "c"), State::Leaving { forgetting: true });
        assert!(!app.socket("c").exists() && !engine.registered().contains_key("c"));
        drop(node);
        node = app.start(&engine).await;
    }
    drop(session);
    node.forget("c", 1).await.unwrap();
    app.gone("c", &engine);
}

/// A removal a stop cut short is of the bot from the app, also when the file has since named a bot
/// so: that one runs on, and only what was the other's goes.
#[tokio::test(flavor = "multi_thread")]
async fn a_removal_cut_short_leaves_the_files_bot_of_that_name_alone() {
    let app = App::new(&["a", "b"]);
    let folder = app.folder("old-a");
    app.kept("a", &folder);
    for state in [
        json!({"leaving": {"forgetting": true}}),
        json!({"undoing": {"ran": true}}),
    ] {
        app.kept("a", &folder);
        app.write("a", &app.text("a", &folder, "asksToSend", &state));
        let own = app.places("a").join("g1/private");
        let session = std::fs::File::create(launch::settings::Private::at(&own).lock()).unwrap();
        session.lock().unwrap();
        let engine = LabEngine::default();
        for runs in [true, false] {
            if !runs {
                session.unlock().unwrap();
            }
            let node = app.start(&engine).await;
            assert!(answers(&app, "a").await && answers(&app, "b").await);
            assert_eq!(engine.registered()["a"], app.lab.program("a"));
            assert!(app.lab.program("a").exists());
            assert_eq!(app.record("a").exists(), runs);
            assert_eq!(app.places("a").exists(), runs);
            assert_eq!(refusal(&node, "a"), "");
            assert_eq!(
                refusal(&node, "a (from the app)").contains("still runs"),
                runs,
                "{:?}",
                node.refused()
            );
            let told = node
                .warnings()
                .iter()
                .any(|l| l.contains("bot a from the app"));
            assert_eq!(told, !runs, "{:?}", node.warnings());
        }
        assert!(folder.exists());
    }
}

/// A stop while the start ends an earlier removal leaves no program, as at any other moment of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_dropped_as_it_ends_a_removal_leaves_no_program() {
    let app = App::new(&["a"]);
    app.kept("c", &app.folder("c"));
    let leaving = json!({"leaving": {"forgetting": true}});
    app.write(
        "c",
        &app.text("c", &app.folder("c"), "asksToSend", &leaving),
    );
    // The start's own listing is the first.
    let engine = LabEngine {
        hang_listing: Some(2),
        ..LabEngine::default()
    };
    let starting = Node::start(app.lab.config(&app.file), engine.clone());
    let hangs = async {
        let asked = || {
            engine
                .seen
                .all()
                .iter()
                .filter(|l| *l == "registered")
                .count()
        };
        while asked() < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        // Looked at before the start is dropped.
        assert!(app.lab.program("a").exists(), "the control");
    };
    tokio::select! {
        _ = starting => panic!("it did not wait for the engine"),
        () = hangs => {}
    }
    assert!(!app.lab.program("a").exists() && !app.lab.socket("a").exists());
    assert!(app.record("c").exists());
}

/// The launcher's lock is the node's until the places are gone, also when no session ever made it.
#[tokio::test(flavor = "multi_thread")]
async fn no_session_can_start_while_the_places_go() {
    let app = App::new(&[]);
    let engine = LabEngine::default();
    let own = app.places("c").join("g1/private");
    let lock = launch::settings::Private::at(&own).lock();
    let (record, places) = (app.record("c"), app.places("c"));
    let (held, looks) = (Arc::new(OnceLock::<std::fs::File>::new()), Arc::default());
    let (mine, count): (_, Arc<AtomicUsize>) = (held.clone(), Arc::clone(&looks));
    let mut config = app.lab.config(&app.file);
    config.app.as_mut().unwrap().steps = Steps::new(move || {
        if let Some(lock) = mine.get()
            && !places.exists()
            && record.exists()
        {
            count.fetch_add(1, Ordering::Relaxed);
            assert!(lock.try_lock().is_err(), "a session could start");
        }
    });
    let mut node = Node::start(config, engine.clone()).await.unwrap();
    node.make(app.ask("c")).await.unwrap();
    held.set(std::fs::File::create(lock).unwrap()).unwrap();
    node.take_back("c", 1).await.unwrap();
    assert_eq!(looks.load(Ordering::Relaxed), 1);
    app.gone("c", &engine);
}

/// Places with no record are of a bot nobody knows any more. A new one of its name does not get
/// them, and they are told, not removed.
#[tokio::test(flavor = "multi_thread")]
async fn places_no_record_names_are_told_and_given_to_no_bot() {
    let app = App::new(&["a"]);
    let engine = LabEngine::default();
    app.kept("good", &app.folder("good"));
    app.kept("c", &app.folder("c"));
    let memory = app.places("c").join("g1/state/memory");
    std::fs::write(&memory, "another bot's").unwrap();
    std::fs::remove_file(app.record("c")).unwrap();
    let mut node = app.start(&engine).await;
    assert!(node.refused().is_empty(), "{:?}", node.refused());
    let told: Vec<&String> = node.warnings().iter().collect();
    assert!(
        matches!(told[..], [one] if one.contains(app.places("c").to_str().unwrap())),
        "{told:?}"
    );
    for generation in [1, 2] {
        let ask = Make {
            generation,
            ..app.ask("c")
        };
        let refused = node.make(ask).await;
        assert!(
            matches!(&refused, Err(No::Refused(why)) if why.contains("no record")),
            "{refused:?}"
        );
        assert!(!app.record("c").exists() && !engine.registered().contains_key("c"));
        assert_eq!(std::fs::read_to_string(&memory).unwrap(), "another bot's");
    }
    std::fs::remove_dir_all(app.places("c")).unwrap();
    // A link there that leads nowhere is not nothing.
    let nowhere = app.lab.root.join("nowhere");
    std::os::unix::fs::symlink(&nowhere, app.places("c")).unwrap();
    let refused = node.make(app.ask("c")).await;
    assert!(
        matches!(&refused, Err(No::Refused(why)) if why.contains("no record")),
        "{refused:?}"
    );
    assert!(!app.record("c").exists() && !nowhere.exists());
    std::fs::remove_file(app.places("c")).unwrap();
    node.make(app.ask("c")).await.unwrap();
    assert!(!memory.exists());
    drop(node);
    let node = app.start(&engine).await;
    assert!(node.warnings().is_empty(), "{:?}", node.warnings());
    assert!(answers_with_nothing(&app, "good").await && answers_with_nothing(&app, "c").await);
}

/// A bot writes what it likes in its state folder.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_bot_left_in_its_places_does_not_keep_them() {
    let app = App::new(&[]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    node.make(app.ask("c")).await.unwrap();
    let state = app.places("c").join("g1/state");
    let outside = app.folder("outside");
    std::fs::write(outside.join("file"), "the owner's").unwrap();
    std::os::unix::fs::symlink(&outside, state.join("link")).unwrap();
    std::fs::create_dir_all(state.join("closed/in")).unwrap();
    std::fs::set_permissions(state.join("closed"), PermissionsExt::from_mode(0o000)).unwrap();
    node.take_back("c", 1).await.unwrap();
    app.gone("c", &engine);
    assert!(outside.join("file").exists());
}

// Kills.

/// Names what the child below does, to the child alone.
const KILL: &str = "FOLDBOTS_APP_KILL";

/// A step under test: what comes before it, and it.
const STEPS: [&str; 7] = [
    "make",
    "take_back make",
    "keep",
    "change",
    "take_back change",
    "stop",
    "forget",
];

async fn step(app: &App, node: &mut Node<LabEngine>, step: &str) -> Result<(), No> {
    let publishes = Some(Publishes::AsksAlways);
    let change = Change {
        publishes,
        ..Change::default()
    };
    match step {
        "make" => node.make(app.ask("c")).await.map(|_| ()),
        "keep" => node.keep("c", 1).await,
        "change" => node.change("c", 1, change).await,
        "stop" => node.stop("c", 1).await,
        "forget" => node.forget("c", 1).await,
        _ => node.take_back("c", 1).await,
    }
}

fn before(step: &str) -> &'static [&'static str] {
    match step {
        "make" => &[],
        "keep" | "take_back make" => &["make"],
        "change" | "stop" => &["make", "keep"],
        "take_back change" => &["make", "keep", "change"],
        _ => &["make", "keep", "stop"],
    }
}

/// The child: a node on the lab at the given root, killed after the given thing it did.
async fn killed(root: PathBuf, name: &str, nth: usize) {
    let app = App {
        lab: Lab::at(root),
        file: Value::Null,
    };
    let mut config = Config::load(&app.lab.root.join("node.json")).unwrap();
    let (armed, count) = (Arc::new(AtomicBool::new(false)), AtomicUsize::new(0));
    let now = armed.clone();
    config.app.as_mut().unwrap().steps = Steps::new(move || {
        if now.load(Ordering::Relaxed) && count.fetch_add(1, Ordering::Relaxed) + 1 == nth {
            kill(std::process::id() as i32);
        }
    });
    let engine = LabEngine::on_disk(app.lab.root.join("engine.json"));
    let mut node = Node::start(config, engine).await.unwrap();
    for before in before(name) {
        step(&app, &mut node, before).await.unwrap();
    }
    armed.store(true, Ordering::Relaxed);
    step(&app, &mut node, name).await.unwrap();
    std::process::exit(0);
}

/// Every place and every registration has a record that names its bot.
fn all_known(app: &App, engine: &LabEngine, at: &str) {
    let names = |folder: &str| -> BTreeSet<String> {
        let Ok(entries) = std::fs::read_dir(app.lab.root.join(folder)) else {
            return BTreeSet::new();
        };
        entries
            .flatten()
            .map(|e| e.file_name().into_string().unwrap())
            .collect()
    };
    let known: BTreeSet<String> = names("fb/node/bots")
        .into_iter()
        .filter_map(|name| name.strip_suffix(".json").map(str::to_owned))
        .collect();
    let places = names("fb/bots");
    assert!(
        places.is_subset(&known),
        "{at}: places {places:?}, records {known:?}"
    );
    let mut registered: BTreeSet<String> = engine.registered().into_keys().collect();
    registered.remove("a");
    assert!(
        registered.is_subset(&known),
        "{at}: registered {registered:?}, records {known:?}"
    );
}

/// Kills the node after each thing each step does. Whatever is left has a record; the next start
/// goes on from it, with the file's bot running; and the step asked again is then done, as is its
/// taking back.
#[test]
fn a_kill_at_any_point_leaves_nothing_nobody_knows() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    if let Some(plan) = std::env::var_os(KILL) {
        let plan: Vec<String> = serde_json::from_str(plan.to_str().unwrap()).unwrap();
        let nth = plan[2].parse().unwrap();
        runtime.block_on(killed((&plan[0]).into(), &plan[1], nth));
        return;
    }
    let points: Vec<(&str, usize)> = std::thread::scope(|scope| {
        let each = STEPS.map(|name| {
            let runtime = &runtime;
            scope.spawn(move || {
                let nth = (1..).find(|nth| !killed_and_found_again(runtime, name, *nth));
                (name, nth.unwrap() - 1)
            })
        });
        each.map(|step| step.join().unwrap()).into()
    });
    println!("kill points: {points:?}");
    let least = [
        ("make", 14),
        ("take_back make", 7),
        ("keep", 2),
        ("change", 2),
        ("take_back change", 2),
        ("stop", 5),
        ("forget", 6),
    ];
    for ((name, points), (_, least)) in points.iter().zip(least) {
        assert!(*points >= least, "{name}: {points} kill points");
    }
}

/// `false` when the step ended before its `nth` thing.
fn killed_and_found_again(runtime: &tokio::runtime::Runtime, name: &str, nth: usize) -> bool {
    let app = App::new(&["a"]);
    app.folder("c");
    app.lab.config(&app.file);
    let at = format!("{name}, killed after its thing {nth}");
    let plan = json!([app.lab.root, name, nth.to_string()]);
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_kill_at_any_point_leaves_nothing_nobody_knows"])
        .env_clear()
        .env(KILL, plan.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .unwrap();
    if status.success() {
        return false;
    }
    assert_eq!(status.signal(), Some(9), "{at}: {status}");
    let engine = LabEngine::on_disk(app.lab.root.join("engine.json"));
    all_known(&app, &engine, &at);
    runtime.block_on(async {
        for again in [true, false] {
            let mut node = app.start(&engine).await;
            assert!(node.refused().is_empty(), "{at}: {:?}", node.refused());
            all_known(&app, &engine, &at);
            assert!(answers(&app, "a").await, "{at}");
            // Once a removal is asked for on disk, the start alone ends it.
            if matches!(name, "forget" | "take_back make") && nth >= 2 {
                app.gone("c", &engine);
            }
            for listed in node.list() {
                let stopped = matches!(
                    listed.record.as_ref().map(|r| &r.state),
                    Some(State::Leaving { .. } | State::Undoing { .. })
                );
                assert_eq!(listed.runs.is_ok(), !stopped, "{at}: {listed:?}");
                let registered = engine.registered().contains_key("c");
                assert_eq!(registered, !stopped, "{at}");
            }
            if again {
                step(&app, &mut node, name)
                    .await
                    .unwrap_or_else(|no| panic!("{at}: {no}"));
            } else {
                undone(&app, &mut node, &engine, name, &at).await;
            }
            all_known(&app, &engine, &at);
        }
    });
    true
}

/// After the step was asked again and the node started again, its taking back.
async fn undone(app: &App, node: &mut Node<LabEngine>, engine: &LabEngine, name: &str, at: &str) {
    match name {
        "make" => {
            node.take_back("c", 1).await.unwrap();
            app.gone("c", engine);
        }
        "take_back make" | "forget" => app.gone("c", engine),
        "keep" => assert_eq!(state(node, "c"), State::Kept, "{at}"),
        "change" => {
            assert_eq!(app.read("c")["now"]["publishes"], "asksAlways", "{at}");
            node.take_back("c", 1).await.unwrap();
            assert_eq!(app.read("c")["now"]["publishes"], "asksToSend", "{at}");
        }
        "take_back change" => {
            assert_eq!(app.read("c")["now"]["publishes"], "asksToSend", "{at}");
            assert_eq!(state(node, "c"), State::Kept, "{at}");
        }
        _ => {
            node.take_back("c", 1).await.unwrap();
            assert!(answers_with_nothing(app, "c").await, "{at}");
        }
    }
}
