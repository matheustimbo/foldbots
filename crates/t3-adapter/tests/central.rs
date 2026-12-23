//! `foldbots-server` between a client of the owner's and a T3 Code that does on demand what the real
//! one does not. The contract suite has the same path over the real one, with the bot confined.

#[path = "central/t3.rs"]
mod t3;

mod fake;
mod owner;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use central::engine::{Delivery, Engine, EngineError};
use central::{
    Bots, Clock, EngineSection, Options, Seed, SeedChannel, Setup, Store, Timing, serve,
};
use client_contract::bounds::MESSAGE_TEXT_MAX;
use client_contract::{BotActivity, BotId, EntryRefusal, FailureReason, MessageState};
use owner::device::{self, knock, token_of};
use owner::{Owner, Said, Server, ch, text, whole};
use serde_json::{Value, json};
use t3::T3;
use t3_adapter::central::Connector;

const TOKEN: &str = "tok-of-the-connector-1f9a";

/// The two services' files over one T3 Code, for the bots `lia` and `teo`.
struct Lab {
    dir: tempfile::TempDir,
    t3: T3,
}

fn private(path: &Path) {
    std::fs::create_dir_all(path).expect("a folder");
    std::fs::set_permissions(path, PermissionsExt::from_mode(0o700)).expect("chmod");
}

fn file(path: &Path, text: &str, mode: u32) {
    std::fs::write(path, text).expect("written");
    std::fs::set_permissions(path, PermissionsExt::from_mode(mode)).expect("chmod");
}

fn instance(bot: &str) -> String {
    format!("claudeAgent_foldbots_{bot}")
}

impl Lab {
    /// Both bots are registered.
    async fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let lab = Self {
            dir,
            t3: T3::start().await,
        };
        for folder in ["run", "owner", "owner/base", "central", "central/store"] {
            private(&lab.at(folder));
        }
        owner::let_in(&lab.at("central/store/central.db"));
        file(&lab.at("key"), "lab-key\n", 0o600);
        file(&lab.at("policy.json"), "{}", 0o644);
        file(&lab.at("owner/node-session"), "tok-of-the-node\n", 0o600);
        file(&lab.at("owner/session"), &format!("{TOKEN}\n"), 0o600);
        let cli = lab.at("owner/t3");
        std::fs::copy("/usr/bin/true", &cli).expect("copied");
        std::fs::set_permissions(&cli, PermissionsExt::from_mode(0o700)).expect("chmod");
        let bots: Vec<Value> = ["lia", "teo"].map(|bot| lab.of_node(bot)).into();
        let node = json!({
            "format": 1,
            "run": lab.at("run"),
            "launcher": "/usr/bin/true",
            "policy": lab.at("policy.json"),
            "upstream": {
                "origin": "http://127.0.0.1:9", "credential": lab.at("key"), "kind": "x-api-key"
            },
            "bots": bots,
            "engine": {
                "endpoint": format!("http://127.0.0.1:{}", lab.t3.port),
                "session": lab.at("owner/node-session"),
                "cli": cli,
                "base_dir": lab.at("owner/base"),
                "model": "lab-model",
            },
        });
        file(&lab.at("node.json"), &node.to_string(), 0o600);
        for bot in ["lia", "teo"] {
            lab.register(bot);
        }
        lab.config(json!({}));
        lab
    }

    fn at(&self, path: &str) -> PathBuf {
        self.dir.path().canonicalize().expect("a folder").join(path)
    }

    fn of_node(&self, bot: &str) -> Value {
        let at = |what: &str| self.at(&format!("{bot}-{what}"));
        for what in ["project", "state", "home"] {
            std::fs::create_dir_all(at(what)).expect("a folder");
        }
        private(&at("private"));
        json!({
            "id": bot,
            "provider": "claude-code",
            "socket_dir": at("exit"),
            "launch": {
                "project": at("project"), "private": at("private"), "state": at("state"),
                "home": at("home"), "provider": "/usr/bin/true",
                "tools": {
                    "bwrap": "/usr/bin/true", "gitfilter": "/usr/bin/true",
                    "entry": "/usr/bin/true", "git": "/usr/bin/git"
                },
            },
        })
    }

    /// The instance the node service makes for the bot.
    fn registered(&self, bot: &str) -> Value {
        let program = service::bot::program(&self.at("run"), bot);
        json!({ "driver": "claudeAgent", "enabled": true, "config": { "binaryPath": program } })
    }

    fn register(&self, bot: &str) {
        let made = self.registered(bot);
        self.t3.state().instances.insert(instance(bot), made);
    }

    fn bots() -> Value {
        let bot = |id: &str, name: &str| {
            json!({
                "id": id, "name": name, "role": "Lab",
                "look": {
                    "shape": "cat", "color": "grape", "eyes": "moon",
                    "mouth": "smile", "cheek": "spot", "temperament": "calm"
                }
            })
        };
        json!([bot("lia", "Lia"), bot("teo", "Teo")])
    }

    fn section(&self) -> Value {
        json!({ "node": self.at("node.json"), "session": self.at("owner/session") })
    }

    /// Writes the central service's file, with these fields over the usual ones.
    fn config(&self, over: Value) {
        let mut config = json!({
            "store": self.at("central/store/central.db"),
            "listen": "127.0.0.1:0",
            "space": "Casa",
            "machine": "torre",
            "bots": Self::bots(),
            "engine": self.section(),
        });
        for (field, value) in over.as_object().expect("fields") {
            config[field] = value.clone();
        }
        file(&self.at("central/central.json"), &config.to_string(), 0o600);
    }

    async fn server(&self) -> Server {
        Server::start(&self.at("central/central.json")).await
    }

    /// The program and its owner, with a turn of `lia` that runs.
    async fn at_work(&self) -> (Server, Owner) {
        let server = self.server().await;
        let mut owner = Owner::open(server.addr()).await;
        owner.write("lia", "go").await;
        self.t3.until_asked(1).await;
        self.t3.run(1, "running");
        owner.until_it("lia", BotActivity::Working).await;
        (server, owner)
    }

    fn setup(&self) -> Setup {
        let read = |value: Value| serde_json::from_value::<EngineSection>(value);
        Setup {
            section: read(self.section()).expect("a section"),
            bots: serde_json::from_value::<Bots>(Self::bots()).expect("bots"),
        }
    }
}

/// What the program said, which never holds a session token.
fn clean(said: String) -> String {
    for token in [TOKEN, "tok-of-the-node", "tic-fake"] {
        assert!(!said.contains(token), "a token was printed: {said}");
    }
    said
}

// ---------- the owner and a bot ----------

/// The door of the central service is closed in this program too: only a device that was let in enters.
#[tokio::test]
async fn a_client_with_no_credential_of_a_device_is_kept_out() {
    let lab = Lab::new().await;
    let server = lab.server().await;
    let no_one = (401, Some(EntryRefusal::NotPaired));
    assert_eq!(knock(server.addr(), "owner", "").await, no_one);
    let wrong = format!("Authorization: Bearer {}\r\n", token_of("another"));
    assert_eq!(knock(server.addr(), "owner", &wrong).await, no_one);
    let socket = lab.at("central/store/control.sock");
    let phone = device::let_in(server.addr(), &socket, "phone").await;
    phone.client(server.addr()).await;
    clean(server.stop().await);
}

#[tokio::test]
async fn a_message_reaches_the_bots_own_instance_and_its_answer_grows_in_the_app() {
    let lab = Lab::new().await;
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    owner.until_it("lia", BotActivity::Idle).await;
    owner.write("lia", "Olá, Lia").await;
    assert_eq!(lab.t3.until_asked(1).await, ["Olá, Lia"]);

    let made = &lab.t3.done("thread.create")[0];
    let own = json!({ "instanceId": instance("lia"), "model": "lab-model" });
    assert_eq!(made["modelSelection"], own);
    assert_eq!(made["runtimeMode"], "full-access");
    assert_eq!(made["interactionMode"], "default");
    assert_eq!(made["title"], "Lia");
    // Else T3 Code asks a title of an instance of its own choice, with the owner's words.
    assert_eq!(made["titleRenamed"], true);
    let project = &lab.t3.done("project.create")[0];
    assert_eq!(project["workspaceRoot"], json!(lab.at("lia-project")));
    assert_eq!(made["projectId"], project["projectId"]);
    let sent = &lab.t3.done("message.dispatch")[0];
    assert_eq!(sent["modelSelection"], own);
    assert_eq!(sent["dispatchMode"], json!({ "type": "start_immediately" }));

    owner.until_it("lia", BotActivity::Thinking).await;
    lab.t3.run(1, "running");
    owner.until_it("lia", BotActivity::Working).await;
    lab.t3.say(1, "m1", "Um 🌍", true);
    owner.until_it("lia", BotActivity::Writing).await;
    owner
        .until_reads_just("lia", &[Said::growing("Um 🌍")])
        .await;
    lab.t3.say(1, "m1", "Um 🌍 dois", true);
    owner
        .until_reads_just("lia", &[Said::growing("Um 🌍 dois")])
        .await;
    // Not streaming, and still not over: only the turn says so.
    lab.t3.say(1, "m1", "Um 🌍 dois três", false);
    owner.until_it("lia", BotActivity::Working).await;
    owner
        .until_reads_just("lia", &[Said::growing("Um 🌍 dois três")])
        .await;
    lab.t3.run(1, "completed");
    owner
        .until_reads_just("lia", &[Said::whole("Um 🌍 dois três")])
        .await;
    owner.until_it("lia", BotActivity::Done).await;
    assert_eq!(
        owner.did("lia"),
        [
            BotActivity::Thinking,
            BotActivity::Working,
            BotActivity::Writing,
            BotActivity::Working,
            BotActivity::Done
        ]
    );
    // The other bot heard and did nothing.
    assert_eq!(owner.reads("teo").await, []);
    assert_eq!(owner.does("teo").await, BotActivity::Idle);
    assert_eq!(lab.t3.done("thread.create").len(), 1);
    clean(server.stop().await);
}

#[tokio::test]
async fn a_second_message_goes_in_while_the_bot_works_and_is_answered_after() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    owner.write("lia", "and this").await;
    assert_eq!(lab.t3.until_asked(2).await, ["go", "and this"]);
    assert_eq!(owner.does("lia").await, BotActivity::Working);
    lab.t3.say(1, "m1", "first", false);
    lab.t3.run(1, "completed");
    owner.until_it("lia", BotActivity::Thinking).await;
    lab.t3.run(2, "running");
    lab.t3.say(2, "m2", "second", false);
    lab.t3.run(2, "completed");
    let both = [Said::whole("first"), Said::whole("second")];
    owner.until_reads_just("lia", &both).await;
    clean(server.stop().await);
}

/// The owner's own project of the folder is used, and a thread someone set to another mode goes back.
#[tokio::test]
async fn the_owners_project_is_used_and_the_thread_goes_back_to_full_access() {
    let lab = Lab::new().await;
    let folder = |of: &str| lab.at(of);
    lab.t3.state().projects = vec![
        json!({ "id": "gone", "workspaceRoot": folder("lia-project"), "deletedAt": "2026" }),
        json!({ "id": "other", "workspaceRoot": folder("teo-project"), "deletedAt": null }),
        json!({ "id": "mine", "workspaceRoot": folder("lia-project"), "deletedAt": null }),
    ];
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    owner.write("lia", "one").await;
    lab.t3.until_asked(1).await;
    assert!(lab.t3.done("project.create").is_empty());
    assert_eq!(lab.t3.done("thread.create")[0]["projectId"], "mine");

    lab.t3.run(1, "completed");
    lab.t3.set("runtimeMode", json!("approval-required"));
    owner.write("lia", "two").await;
    lab.t3.until_asked(2).await;
    let kinds: Vec<Value> = lab
        .t3
        .state()
        .done
        .iter()
        .map(|c| c["type"].clone())
        .collect();
    assert_eq!(
        kinds,
        [
            "thread.create",
            "message.dispatch",
            "thread.runtime-mode.set",
            "message.dispatch"
        ]
    );
    clean(server.stop().await);
}

// ---------- only the bot's own confined instance ----------

/// Each way an instance can fail to be the one the node service made for this bot. Nothing at all
/// is sent to T3 Code then, and the message waits for the bot.
#[tokio::test]
async fn a_bot_that_is_not_registered_gets_nothing_and_its_message_waits() {
    let mut cases = tokio::task::JoinSet::new();
    for case in [
        "missing",
        "off",
        "another program",
        "another bot's program",
        "another driver",
    ] {
        cases.spawn(async move {
            let lab = Lab::new().await;
            let id = instance("lia");
            let mut held = lab.registered("lia");
            match case {
                "off" => held["enabled"] = json!(false),
                "another program" => held["config"]["binaryPath"] = json!("/usr/bin/claude"),
                // Each has the same name, `provider`, in a folder of its bot.
                "another bot's program" => held = lab.registered("teo"),
                "another driver" => held["driver"] = json!("codex"),
                _ => {}
            }
            if case == "missing" {
                lab.t3.state().instances.remove(&id);
            } else {
                lab.t3.state().instances.insert(id.clone(), held.clone());
            }
            let server = lab.server().await;
            let mut owner = Owner::open(server.addr()).await;
            owner.until_it("lia", BotActivity::Paused).await;
            owner.write("lia", "wait for it").await;
            server
                .says("bot lia: its provider instance is not registered")
                .await;
            tokio::time::sleep(Duration::from_secs(2)).await;
            let done = lab.t3.state().done.clone();
            assert!(done.is_empty(), "{case}: {done:?}");

            lab.register("lia");
            assert_eq!(lab.t3.until_asked(1).await, ["wait for it"], "{case}");
            let sent = &lab.t3.done("message.dispatch")[0];
            assert_eq!(sent["modelSelection"]["instanceId"], instance("lia"));
            owner.until_it("lia", BotActivity::Thinking).await;

            // The same once its thread is there: each message is sent only after a look.
            lab.t3.run(1, "completed");
            if case == "missing" {
                lab.t3.state().instances.remove(&id);
            } else {
                lab.t3.state().instances.insert(id, held);
            }
            owner.write("lia", "and again").await;
            tokio::time::sleep(Duration::from_secs(2)).await;
            assert_eq!(lab.t3.done("message.dispatch").len(), 1, "{case}");
            lab.register("lia");
            lab.t3.until_asked(2).await;
            clean(server.stop().await);
        });
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

/// Two channels in one thread would tell the bot in each what was said in the other. That bot gets
/// nothing, and the others go on.
#[tokio::test]
async fn a_bot_with_two_channels_is_not_run() {
    let lab = Lab::new().await;
    let path = lab.at("central/store/central.db");
    let mut store = Store::open(&path, Clock::system()).expect("a store");
    let bots: Vec<client_contract::Bot> = serde_json::from_value(json!([{
        "botId": "lia", "name": "Lia", "role": "Lab", "look": Lab::bots()[0]["look"],
        "pinned": false, "activity": "idle"
    }]))
    .expect("a bot");
    let channel = |id: &str| SeedChannel {
        channel_id: ch(id),
        name: Some(text(id)),
        bots: vec![BotId("lia".into())],
        history: vec![],
        read_up_to: None,
    };
    let seed = Seed {
        bots,
        channels: vec![channel("c1"), channel("c2")],
        ..Seed::empty(text("Casa"), text("torre"))
    };
    store.seed(&seed).expect("seeded");
    drop(store);

    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    owner.until_it("lia", BotActivity::Paused).await;
    owner.write("lia", "in one of two").await;
    owner.write("teo", "hello").await;
    assert_eq!(lab.t3.until_asked(1).await, ["hello"]);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(lab.t3.until_asked(1).await, ["hello"]);
    let said = clean(server.stop().await);
    assert!(said.contains("bot lia: it is in 2 channels"), "{said}");
    assert!(said.contains("declare another bot"), "{said}");
}

// ---------- what T3 Code refuses or changes ----------

/// T3 Code refuses an id for ever once it refused a command under it.
#[tokio::test]
async fn a_message_t3_code_refused_goes_again_and_is_there_once() {
    let lab = Lab::new().await;
    let busy = "Active run run-1 has no provider thread for queued dispatch.";
    let quotes = "Cannot take 'a rather private sentence'.";
    let refusals = vec![busy.to_owned(), quotes.to_owned()];
    lab.t3
        .state()
        .refuse
        .insert("message.dispatch".into(), refusals);
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    owner.write("lia", "a rather private sentence").await;
    lab.t3.until_asked(1).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(lab.t3.done("message.dispatch").len(), 1);
    let said = clean(server.stop().await);
    let line = "bot lia: T3 Code refused the message. Its own log says why\n";
    assert_eq!(said.matches(line).count(), 1, "{said}");
    assert!(
        !said.contains("private") && !said.contains("Active run"),
        "{said}"
    );
}

#[tokio::test]
async fn a_thread_the_owner_put_away_gets_nothing_until_it_is_back() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    let archived = |at: Value| lab.t3.set("archivedAt", at);
    archived(json!("2026-12-22T00:00:00Z"));
    owner.write("lia", "are you there?").await;
    server
        .says("bot lia: its thread in T3 Code is archived")
        .await;
    assert_eq!(lab.t3.done("message.dispatch").len(), 1);
    archived(Value::Null);
    assert_eq!(lab.t3.until_asked(2).await, ["go", "are you there?"]);
    clean(server.stop().await);
}

/// T3 Code changes no mode while a turn runs, or a command in the background. The message waits
/// for as long as that takes, and then goes.
#[tokio::test]
async fn a_message_waits_out_what_does_not_let_the_mode_be_set() {
    for background in [false, true] {
        let lab = Lab::new().await;
        let (server, mut owner) = lab.at_work().await;
        if background {
            let thread = lab.t3.thread();
            lab.t3.run(1, "completed");
            let mut state = lab.t3.state();
            state.threads.get_mut(&thread).expect("it").background = true;
        }
        lab.t3.set("runtimeMode", json!("approval-required"));
        owner.write("lia", "more").await;
        server
            .says("bot lia: T3 Code does not let the mode of its thread be set now")
            .await;
        // More than the few tries that once were all there were.
        let mode = "thread.runtime-mode.set";
        lab.t3
            .until(|state| state.refused.iter().filter(|c| c["type"] == mode).count() > 4)
            .await;
        assert_eq!(lab.t3.done("message.dispatch").len(), 1);
        if background {
            let thread = lab.t3.thread();
            let mut state = lab.t3.state();
            state.threads.get_mut(&thread).expect("it").background = false;
        } else {
            lab.t3.run(1, "completed");
        }
        assert_eq!(lab.t3.until_asked(2).await, ["go", "more"]);
        assert_eq!(lab.t3.done(mode).len(), 1);
        let said = clean(server.stop().await);
        assert!(said.contains("or once you stop it in T3 Code"), "{said}");
    }
}

/// T3 Code took the command, and the thread is not so. The connector looks, and does not believe.
#[tokio::test]
async fn what_the_thread_does_not_keep_is_set_again_and_nothing_goes_before() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.t3.run(1, "completed");
    let mode = "thread.runtime-mode.set";
    let undone = |n| lab.t3.state().undo.insert(mode.into(), n);
    undone(1);
    lab.t3.set("runtimeMode", json!("auto"));
    owner.write("lia", "two").await;
    lab.t3.until_asked(2).await;
    assert_eq!(lab.t3.done(mode).len(), 2);

    lab.t3.run(2, "completed");
    undone(u32::MAX);
    lab.t3.set("runtimeMode", json!("auto"));
    owner.write("lia", "three").await;
    server
        .says("bot lia: its thread in T3 Code does not keep what this program sets")
        .await;
    assert_eq!(lab.t3.done("message.dispatch").len(), 2);
    undone(0);
    assert_eq!(lab.t3.until_asked(3).await, ["go", "two", "three"]);
    clean(server.stop().await);
}

#[tokio::test]
async fn a_project_t3_code_refused_once_is_made_later() {
    let lab = Lab::new().await;
    let why = vec!["the folder is away".to_owned(); 2];
    lab.t3.state().refuse.insert("project.create".into(), why);
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    owner.write("lia", "go").await;
    assert_eq!(lab.t3.until_asked(1).await, ["go"]);
    assert_eq!(lab.t3.done("project.create").len(), 1);
    clean(server.stop().await);
}

/// T3 Code reads `/logout` and its like as commands of its own, by how a message begins.
#[tokio::test]
async fn what_looks_like_a_command_reaches_the_bot_as_words() {
    let lab = Lab::new().await;
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    for (n, words) in ["/logout", " /compact", "/goal eat", "either/or"]
        .into_iter()
        .enumerate()
    {
        owner.write("lia", words).await;
        let sent = lab.t3.until_asked(n + 1).await[n].clone();
        assert_eq!(sent.replace('\u{2060}', ""), words);
        assert!(!sent.trim().starts_with('/'), "{sent:?}");
        assert_eq!(sent == words, words == "either/or");
    }
    clean(server.stop().await);
}

// ---------- what others do to the thread ----------

/// A thread that an earlier connector made has no mark that keeps T3 Code from writing its title.
#[tokio::test]
async fn a_thread_without_the_mark_gets_it_before_the_next_message() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.t3.set("titleRenamed", json!(false));
    // Neither a turn nor a command in the background holds that back.
    owner.write("lia", "more").await;
    lab.t3.until_asked(2).await;
    let done = lab.t3.state().done.clone();
    let kinds: Vec<_> = done.iter().filter_map(|c| c["type"].as_str()).collect();
    let last = [
        "message.dispatch",
        "thread.metadata.update",
        "message.dispatch",
    ];
    assert_eq!(kinds[2..], last);
    assert_eq!(done[3]["title"], "Lia");
    clean(server.stop().await);
}

/// What the terminal says of a turn that ran on another instance.
const RAN_ELSEWHERE: &str =
    "bot lia: a turn ran in its thread on another provider instance than its own";
const LEAKED: &str = "the whole conversation may have gone to that instance, and the turn may have \
                      acted outside the confinement";

/// What the terminal says of a turn for another instance that this program stopped before that instance
/// got anything.
const STOPPED_EARLY: &str = "bot lia: a message in its thread was for another provider instance than \
                             its own, outside its confinement, and was stopped before it began";
const ENDED_BEFORE: &str = "It ended before this program could stop it";
const STOPPED: &str = "This program stopped what still ran of it";

fn interrupts(lab: &Lab) -> Vec<Value> {
    let done = lab.t3.done("run.interrupt");
    done.iter().map(|c| c["runId"].clone()).collect()
}

/// Whatever began it: another client, a message that waited, or T3 Code itself.
#[tokio::test]
async fn a_turn_on_another_instance_is_ended_and_told() {
    let mut lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    // One that waits is taken back, and the turn that runs goes on.
    lab.t3.foreign(2, "queued", "codex");
    lab.t3
        .until(|state| state.done.iter().any(|c| c["type"] == "queued-run.cancel"))
        .await;
    assert_eq!(lab.t3.done("queued-run.cancel")[0]["runId"], "run-2");
    server
        .says("bot lia: a message in its thread waited for another provider instance than its own")
        .await;
    assert_eq!(interrupts(&lab), Vec::<Value>::new());
    lab.t3.run(1, "completed");
    owner.until_it("lia", BotActivity::Done).await;

    // However far it came, and whether T3 Code names its instance or not.
    let elsewhere = json!({ "providerInstanceId": instance("teo") });
    let (mut ran, mut early) = (0, 0);
    for (n, status, over) in [
        (3, "running", elsewhere.clone()),
        (4, "preparing", elsewhere.clone()),
        (5, "starting", elsewhere.clone()),
        (6, "waiting", elsewhere),
        (7, "running", json!({})),
        (8, "a word of a later T3 Code", json!({})),
        // One this program cannot read is not thereby the bot's.
        (
            9,
            "running",
            json!({ "providerInstanceId": "codex", "userMessageId": 7 }),
        ),
        (10, "running", json!({ "userMessageId": 7 })),
    ] {
        lab.t3.foreign_run(n, status, over);
        lab.t3.say(n, &format!("m{n}"), "4711", true);
        lab.t3
            .until(|state| {
                let thread = state.threads.values().next().expect("a thread");
                thread.runs[n - 1]["status"] == "interrupted"
            })
            .await;
        assert_eq!(interrupts(&lab).len(), n - 2);
        if ["preparing", "starting"].contains(&status) {
            early += 1;
            server.says_times(STOPPED_EARLY, early).await;
        } else {
            ran += 1;
            server.says_times(RAN_ELSEWHERE, ran).await;
        }
    }
    assert_eq!((ran, early), (6, 2));
    assert_eq!(server.said().matches(LEAKED).count(), 6);
    assert!(lab.t3.done("thread.stop").is_empty());

    // T3 Code does not give the first back, since it begins just then, and the second only later.
    let refuse = |n: usize| {
        let why = vec!["Run x is not queued.".to_owned()];
        let kind = "queued-run.cancel";
        lab.t3.state().refuse.insert(kind.into(), why);
        lab.t3.foreign(n, "queued", "codex");
    };
    refuse(11);
    lab.t3.until(|state| state.refused.len() == 1).await;
    lab.t3.foreign(11, "running", "codex");
    server.says_times(RAN_ELSEWHERE, 7).await;
    assert_eq!(interrupts(&lab)[8], "run-11");
    refuse(12);
    server.says_times("and was taken back", 2).await;
    assert_eq!(interrupts(&lab).len(), 9);

    // A connection made anew tells the whole thread again, and the owner has heard of it.
    lab.t3.stop().await;
    owner.until_it("lia", BotActivity::Paused).await;
    lab.t3.again().await;
    owner.write("lia", "two").await;
    lab.t3.until_asked(2).await;
    lab.t3.run(13, "running");
    lab.t3.say(13, "m13", "here", false);
    lab.t3.run(13, "completed");
    owner.until_reads_just("lia", &[Said::whole("here")]).await;
    let said = clean(server.stop().await);
    assert_eq!(said.matches(RAN_ELSEWHERE).count(), 7, "{said}");
    assert_eq!(said.matches(STOPPED_EARLY).count(), 2, "{said}");
    assert_eq!(said.matches("and was taken back").count(), 2, "{said}");
}

/// A message of another client in the one thread, for this instance.
fn says(instance: &str, message: &str) -> Value {
    json!({
        "type": "message.dispatch", "messageId": message, "text": message,
        "modelSelection": { "instanceId": instance, "model": "lab-model" }
    })
}

/// An interrupt lets what waits begin. So what waits for another instance is taken back first.
#[tokio::test]
async fn what_waits_for_another_instance_behind_a_turn_there_never_begins() {
    let lab = Lab::new().await;
    let (server, _) = lab.at_work().await;
    clean(server.kill().await);
    lab.t3.run(1, "completed");
    lab.t3.other("c1", says("codex", "away")).expect("taken");
    lab.t3.run(2, "running");
    lab.t3.other("c2", says("codex", "too")).expect("taken");
    let own = says(&instance("lia"), "waits");
    lab.t3.other("c3", own).expect("taken");
    let server = lab.server().await;
    server.says(RAN_ELSEWHERE).await;
    server.says("and was taken back").await;
    let done = lab.t3.state().done.clone();
    let ends = ["queued-run.cancel", "run.interrupt"];
    let ends = done
        .iter()
        .filter(|c| ends.iter().any(|kind| c["type"] == *kind));
    let ends: Vec<_> = ends
        .map(|c| (c["type"].clone(), c["runId"].clone()))
        .collect();
    let end = |kind: &str, run: &str| (json!(kind), json!(run));
    assert_eq!(
        ends,
        [
            end("queued-run.cancel", "run-3"),
            end("run.interrupt", "run-2")
        ]
    );
    let runs = lab
        .t3
        .state()
        .threads
        .values()
        .next()
        .expect("it")
        .runs
        .clone();
    let stand: Vec<_> = runs.iter().map(|run| run["status"].clone()).collect();
    assert_eq!(stand, ["completed", "interrupted", "cancelled", "starting"]);
    let said = clean(server.stop().await);
    assert_eq!(said.matches(RAN_ELSEWHERE).count(), 1, "{said}");
}

/// It had not begun when this program looked, and it had when T3 Code took the interrupt. What is told is
/// what became of it.
#[tokio::test]
async fn a_turn_elsewhere_that_begins_as_it_is_stopped_is_told_as_one_that_ran() {
    let lab = Lab::new().await;
    let (server, _owner) = lab.at_work().await;
    lab.t3.run(1, "completed");
    let end = "run.interrupt";
    for (n, then) in [(2, "running"), (3, "interrupted")] {
        // What T3 Code does then is told below.
        lab.t3.state().undo.insert(end.into(), 1);
        lab.t3.foreign(n, "starting", "codex");
        let run = json!(format!("run-{n}"));
        lab.t3
            .until(|state| {
                let mut done = state.done.iter();
                done.any(|c| c["type"] == end && c["runId"] == run)
            })
            .await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(server.said().matches(RAN_ELSEWHERE).count(), n - 2);
        let began =
            json!({ "providerInstanceId": "codex", "startedAt": "2026-12-22T00:00:00.000Z" });
        lab.t3.foreign_run(n, then, began);
        server.says_times(RAN_ELSEWHERE, n - 1).await;
        lab.t3.run(n, "interrupted");
    }
    let said = clean(server.stop().await);
    assert_eq!(said.matches(STOPPED).count(), 2, "{said}");
    assert!(!said.contains(STOPPED_EARLY), "{said}");
}

/// That it was taken back while it waited says nothing of it once it runs.
#[tokio::test]
async fn a_turn_elsewhere_that_runs_after_all_is_interrupted() {
    let lab = Lab::new().await;
    let (server, _owner) = lab.at_work().await;
    lab.t3.run(1, "completed");
    let back = "queued-run.cancel";
    lab.t3.state().undo.insert(back.into(), 1);
    lab.t3.foreign(2, "queued", "codex");
    server.says("and was taken back").await;
    lab.t3.foreign(2, "running", "codex");
    lab.t3
        .until(|state| state.done.iter().any(|c| c["type"] == "run.interrupt"))
        .await;
    assert_eq!(interrupts(&lab), ["run-2"]);
    clean(server.stop().await);
}

/// While T3 Code does not stop it, the terminal does not say that it is over, and what it asks is not
/// answered as if the bot had asked.
#[tokio::test]
async fn a_turn_elsewhere_that_cannot_be_stopped_yet_is_not_told_as_over() {
    let mut cases = tokio::task::JoinSet::new();
    for over in [
        json!({ "providerInstanceId": "codex" }),
        json!({ "providerInstanceId": "codex", "userMessageId": 7 }),
    ] {
        cases.spawn(async move {
            let lab = Lab::new().await;
            let (server, _owner) = lab.at_work().await;
            lab.t3.run(1, "completed");
            let end = "run.interrupt";
            let why = vec!["Run x has no active attempt to interrupt.".to_owned(); 100];
            lab.t3.state().refuse.insert(end.into(), why);
            lab.t3.foreign_run(2, "running", over.clone());
            lab.t3
                .tell("runtime-request.updated", request("r", "command", true));
            lab.t3.tell(
                "turn-item.updated",
                json!({
                    "type": "approval_request", "id": "i", "threadId": lab.t3.thread(),
                    "requestId": "r", "nodeId": "n", "requestKind": "command", "prompt": "rm x",
                    "status": "waiting", "options": [{ "decision": "decline", "label": "No" }]
                }),
            );
            lab.t3
                .until(|state| state.refused.iter().any(|c| c["type"] == end))
                .await;
            tokio::time::sleep(Duration::from_secs(1)).await;
            let said = server.said();
            assert!(!said.contains(RAN_ELSEWHERE), "{over}: {said}");
            assert!(lab.t3.done("runtime-request.respond").is_empty(), "{over}");
            lab.t3.state().refuse.clear();
            server.says(RAN_ELSEWHERE).await;
            assert_eq!(interrupts(&lab), ["run-2"], "{over}");
            let said = clean(server.stop().await);
            assert_eq!(said.matches(STOPPED).count(), 1, "{over}: {said}");
            assert!(!said.contains(ENDED_BEFORE), "{over}: {said}");
        });
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

/// It is over, and what it left in the background is not.
#[tokio::test]
async fn what_a_turn_elsewhere_left_in_the_background_is_stopped() {
    let lab = Lab::new().await;
    let (server, _) = lab.at_work().await;
    clean(server.kill().await);
    lab.t3.run(1, "completed");
    lab.t3.foreign(2, "completed", "codex");
    let thread = lab.t3.thread();
    {
        let mut state = lab.t3.state();
        state.threads.get_mut(&thread).expect("it").background = true;
    }
    let server = lab.server().await;
    server.says(RAN_ELSEWHERE).await;
    assert_eq!(interrupts(&lab), ["run-2"]);
    let said = clean(server.stop().await);
    assert_eq!(said.matches(STOPPED).count(), 1, "{said}");
}

/// Without an id nothing but the whole thread can be stopped, and once.
#[tokio::test]
async fn a_turn_elsewhere_without_an_id_is_stopped_with_its_thread() {
    let lab = Lab::new().await;
    let (server, _owner) = lab.at_work().await;
    lab.t3.run(1, "completed");
    let nameless = json!({ "id": null, "providerInstanceId": "codex", "status": "running" });
    lab.t3.tell("run.updated", nameless);
    server.says(RAN_ELSEWHERE).await;
    lab.t3.set("title", json!("Another"));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(lab.t3.done("thread.stop").len(), 1);
    assert_eq!(server.said().matches(RAN_ELSEWHERE).count(), 1);
    clean(server.stop().await);
}

/// One that is over needs no stop, and to stop the thread would end a turn of the bot's own.
#[tokio::test]
async fn a_turn_elsewhere_without_an_id_that_ended_stops_nothing() {
    let lab = Lab::new().await;
    let (server, _owner) = lab.at_work().await;
    let nameless = json!({ "id": null, "providerInstanceId": "codex", "status": "completed" });
    lab.t3.tell("run.updated", nameless);
    server.says(RAN_ELSEWHERE).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(lab.t3.done("thread.stop").is_empty());
    let run = lab.t3.state().threads.values().next().expect("it").runs[0].clone();
    assert_eq!(run["status"], "running");
    let said = clean(server.stop().await);
    assert_eq!(said.matches(ENDED_BEFORE).count(), 1, "{said}");
}

/// It ran, and maybe to its end, while this program was off or had no connection. The owner hears of
/// it, once, and reads none of it as the bot's.
#[tokio::test]
async fn a_turn_elsewhere_that_ended_unseen_is_told_and_its_words_are_not_the_bots() {
    let mut cases = tokio::task::JoinSet::new();
    let codex = json!({ "providerInstanceId": "codex" });
    let began = json!({ "providerInstanceId": "codex", "startedAt": "2026-12-22T00:00:00.000Z" });
    let hidden = json!({ "providerInstanceId": "codex", "userMessageId": 7 });
    for off in [true, false] {
        for (status, over, times) in [
            ("completed", codex.clone(), 1),
            ("interrupted", began.clone(), 1),
            ("failed", began.clone(), 1),
            ("rolled_back", began.clone(), 1),
            // T3 Code ends a turn so that its own restart cut.
            ("cancelled", began.clone(), 1),
            // It ended before it began, and that instance got nothing.
            ("cancelled", codex.clone(), 0),
            ("interrupted", codex.clone(), 0),
            ("failed", codex.clone(), 0),
            ("rolled_back", codex.clone(), 0),
            ("completed", json!({}), 1),
            ("completed", hidden.clone(), 1),
        ] {
            cases.spawn(ended_unseen(off, status, over, times));
        }
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

/// `off`: whether the program was, and not only its connection.
async fn ended_unseen(off: bool, status: &'static str, over: Value, times: usize) {
    let what = format!("{status} {over}, off: {off}");
    let mut lab = Lab::new().await;
    let (mut server, mut owner) = lab.at_work().await;
    lab.t3.say(1, "m1", "mine", false);
    lab.t3.run(1, "completed");
    owner.until_reads_just("lia", &[Said::whole("mine")]).await;
    let elsewhere = |t3: &T3| {
        t3.foreign_run(2, status, over);
        t3.say(2, "m2", "4711", false);
    };
    if off {
        clean(server.kill().await);
        elsewhere(&lab.t3);
        server = lab.server().await;
        owner = Owner::open(server.addr()).await;
    } else {
        lab.t3.stop().await;
        elsewhere(&lab.t3);
        lab.t3.again().await;
    }
    // What was sent since is answered, so that all before it was read.
    owner.write("lia", "two").await;
    lab.t3.until_asked(2).await;
    lab.t3.run(3, "running");
    lab.t3.say(3, "m3", "mine too", false);
    lab.t3.run(3, "completed");
    let both = [Said::whole("mine"), Said::whole("mine too")];
    owner.until_reads_just("lia", &both).await;
    let said = clean(server.stop().await);
    assert_eq!(said.matches(RAN_ELSEWHERE).count(), times, "{what}: {said}");
    assert_eq!(said.matches(LEAKED).count(), times, "{what}: {said}");
    assert_eq!(said.matches(ENDED_BEFORE).count(), times, "{what}");
    assert!(!said.contains(STOPPED_EARLY), "{what}: {said}");
    assert!(!said.contains("4711"), "{said}");

    // The app has something the bot said later, so the terminal told of it before.
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    owner.until_it("lia", BotActivity::Idle).await;
    owner.until_reads_just("lia", &both).await;
    let said = clean(server.stop().await);
    assert_eq!(said.matches(RAN_ELSEWHERE).count(), 0, "{what}: {said}");
}

/// Only the turn elsewhere ends. What the owner wrote behind it in T3 Code goes on by itself.
#[tokio::test]
async fn what_waits_behind_a_turn_elsewhere_is_not_held() {
    let lab = Lab::new().await;
    let (server, _) = lab.at_work().await;
    clean(server.kill().await);
    lab.t3.run(1, "completed");
    lab.t3.other("c1", says("codex", "away")).expect("taken");
    lab.t3.run(2, "running");
    lab.t3
        .other("c2", says(&instance("lia"), "waits"))
        .expect("taken");
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    server.says(RAN_ELSEWHERE).await;
    let waits = lab.t3.state().threads.values().next().expect("it").runs[2].clone();
    assert_eq!(waits["status"], "starting");
    assert!(waits["queueHeld"].is_null(), "{waits}");
    lab.t3.run(3, "running");
    lab.t3.say(3, "m3", "both", false);
    lab.t3.run(3, "completed");
    owner.until_reads_just("lia", &[Said::whole("both")]).await;
    let said = clean(server.stop().await);
    assert!(!said.contains("T3 Code holds a message"), "{said}");
}

/// T3 Code begins turns by itself on the instance the thread names, and that is always the bot's.
#[tokio::test]
async fn a_thread_someone_put_on_another_instance_is_put_back() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    let other = json!({ "instanceId": "codex", "model": "m" });
    let set = "thread.model-selection.set";
    lab.t3.run(1, "completed");
    lab.t3.set("modelSelection", other.clone());
    // Without a word of the owner's.
    lab.t3
        .until(|state| state.done.iter().any(|c| c["type"] == set))
        .await;
    let own = json!({ "instanceId": instance("lia"), "model": "lab-model" });
    assert_eq!(lab.t3.done(set)[0]["modelSelection"], own);
    server
        .says("bot lia: someone picked another provider instance for its thread")
        .await;

    // While something runs T3 Code takes no other, so the message waits. The thread is never in
    // `full-access` on another instance: that comes after.
    owner.write("lia", "two").await;
    lab.t3.until_asked(2).await;
    lab.t3.run(2, "running");
    owner.until_it("lia", BotActivity::Working).await;
    lab.t3.set("runtimeMode", json!("approval-required"));
    lab.t3.set("modelSelection", other);
    owner.write("lia", "three").await;
    server
        .says("bot lia: T3 Code does not let the provider of its thread be set now")
        .await;
    assert_eq!(lab.t3.done("message.dispatch").len(), 2);
    lab.t3.run(2, "completed");
    lab.t3.until_asked(3).await;
    let done = lab.t3.state().done.clone();
    let kinds: Vec<_> = done.iter().filter_map(|c| c["type"].as_str()).collect();
    assert_eq!(
        kinds[kinds.len() - 3..],
        [set, "thread.runtime-mode.set", "message.dispatch"]
    );
    clean(server.stop().await);
}

/// With a command in the background T3 Code does not let the thread go back, and the owner hears of
/// that without having written.
#[tokio::test]
async fn a_thread_that_cannot_be_put_back_is_told_once() {
    let lab = Lab::new().await;
    let (server, _owner) = lab.at_work().await;
    lab.t3.run(1, "completed");
    let thread = lab.t3.thread();
    let background = |runs: bool| {
        lab.t3
            .state()
            .threads
            .get_mut(&thread)
            .expect("it")
            .background = runs;
    };
    background(true);
    let other = json!({ "instanceId": "codex", "model": "m" });
    lab.t3.set("modelSelection", other);
    let line = "Code does not let this program put it back now";
    server.says(line).await;
    let set = "thread.model-selection.set";
    lab.t3
        .until(|state| state.refused.iter().filter(|c| c["type"] == set).count() > 1)
        .await;
    background(false);
    server.says("was put back on its own").await;
    let said = clean(server.stop().await);
    assert_eq!(said.matches(line).count(), 1, "{said}");
    assert!(said.contains("stop what runs in the thread in T3 Code, or delete the thread"));
}

/// The launcher refuses every turn outside the bot's folder.
#[tokio::test]
async fn a_thread_in_another_folder_gets_nothing_until_it_is_back() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.t3.run(1, "completed");
    let elsewhere = "bot lia: its thread in T3 Code works in another folder";
    lab.t3.set("worktreePath", json!(lab.at("teo-project")));
    owner.write("lia", "two").await;
    server.says(elsewhere).await;
    owner.until_it("lia", BotActivity::Paused).await;
    assert_eq!(lab.t3.done("message.dispatch").len(), 1);
    lab.t3.set("worktreePath", Value::Null);
    lab.t3.until_asked(2).await;

    let root = |folder: &str| {
        lab.t3.state().projects[0]["workspaceRoot"] = json!(lab.at(folder));
    };
    root("teo-project");
    owner.write("lia", "three").await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(lab.t3.done("message.dispatch").len(), 2);
    root("lia-project");
    assert_eq!(lab.t3.until_asked(3).await, ["go", "two", "three"]);
    let said = clean(server.stop().await);
    assert_eq!(said.matches(elsewhere).count(), 2, "{said}");
}

/// The owner deleted the thread, or its project with it. What was open in it is cut, they are
/// told, and what they write next goes to another thread, the same one after a restart.
#[tokio::test]
async fn after_its_thread_is_deleted_a_bot_goes_on_in_another() {
    let mut cases = tokio::task::JoinSet::new();
    for project in [false, true] {
        for running in [true, false] {
            cases.spawn(delete(project, running, false));
        }
    }
    // A T3 Code that still shows it, and says when it was deleted.
    cases.spawn(delete(false, false, true));
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

/// `running`: whether this program sees it happen. `shown`: whether T3 Code still shows the thread.
async fn delete(project: bool, running: bool, shown: bool) {
    let what = format!("the project too: {project}, seen: {running}");
    let lab = Lab::new().await;
    lab.t3.state().shows_deleted = shown;
    let (mut server, mut owner) = lab.at_work().await;
    let first = lab.t3.thread();
    lab.t3.say(1, "m1", "Half of", true);
    owner
        .until_reads_just("lia", &[Said::growing("Half of")])
        .await;
    let gone = || {
        if project {
            lab.t3.state().projects[0]["deletedAt"] = json!("2026");
        }
        lab.t3.delete(&first);
    };
    let line = "bot lia: its thread in T3 Code was deleted, with what the bot remembered. What you \
                write goes on in another\n";
    if running {
        gone();
    } else {
        clean(server.kill().await);
        gone();
        server = lab.server().await;
        owner = Owner::open(server.addr()).await;
    }
    server.says(line).await;
    let why = if running {
        FailureReason::Stopped
    } else {
        FailureReason::ServiceRestarted
    };
    let cut = Said::cut("Half of", why);
    owner.until_reads_just("lia", &[cut]).await;
    owner.until_it("lia", BotActivity::Idle).await;

    owner.write("lia", "two").await;
    assert_eq!(lab.t3.until_asked(2).await, ["go", "two"], "{what}");
    let second = lab.t3.last_thread();
    assert_ne!(second, first, "{what}");
    let sent = |n: usize| lab.t3.done("message.dispatch")[n]["threadId"].clone();
    assert_eq!(sent(1), json!(second), "{what}");
    let projects = if project { 2 } else { 1 };
    assert_eq!(lab.t3.done("project.create").len(), projects, "{what}");
    owner.until_it("lia", BotActivity::Thinking).await;

    let said = clean(server.kill().await);
    assert_eq!(said.matches(line).count(), 1, "{what}: {said}");
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    owner.until_it("lia", BotActivity::Thinking).await;
    owner.write("lia", "three").await;
    lab.t3.until_asked(3).await;
    assert_eq!(sent(2), json!(second), "{what}");
    assert_eq!(lab.t3.done("thread.create").len(), 2, "{what}");
    let said = clean(server.stop().await);
    assert!(!said.contains(line), "{what}: {said}");
}

/// T3 Code took it and the answer was lost, and then its thread was deleted. T3 Code does not take it
/// again for another thread, and that must not stop what the owner writes next.
#[tokio::test]
async fn a_message_whose_thread_is_gone_is_told_and_the_next_one_goes() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.t3.run(1, "completed");
    lab.t3.hold("message.dispatch", true);
    owner.write("lia", "two").await;
    lab.t3.until(|state| state.holds).await;
    lab.t3.delete(&lab.t3.thread());
    let line = "bot lia: T3 Code took a message you wrote in the thread that was then deleted";
    server.says(line).await;
    owner.write("lia", "three").await;
    assert_eq!(lab.t3.until_asked(3).await, ["go", "two", "three"]);
    let last = &lab.t3.done("message.dispatch")[2];
    assert_eq!(last["threadId"], json!(lab.t3.last_thread()));
    let said = clean(server.stop().await);
    assert_eq!(said.matches(line).count(), 1, "{said}");
}

/// One record that cannot be read hides nothing of the others. Nothing goes to a bot whose turn
/// cannot be seen, and once the turn is over that record matters no more.
#[tokio::test]
async fn what_cannot_be_read_hides_nothing_else_and_nothing_is_sent_blind() {
    let lab = Lab::new().await;
    let (mut server, mut owner) = lab.at_work().await;
    let strange = json!({ "id": "m1", "runId": "run-1", "role": 7, "text": "4711" });
    lab.t3.tell("message.updated", strange);
    server
        .says("bot lia: this program cannot read all that T3 Code tells of it")
        .await;
    owner.until_it("lia", BotActivity::Paused).await;
    owner.write("lia", "two").await;
    lab.t3.say(1, "m2", "After it", true);
    owner
        .until_reads_just("lia", &[Said::growing("After it")])
        .await;
    // The same from the snapshot of a start.
    clean(server.kill().await);
    server = lab.server().await;
    owner = Owner::open(server.addr()).await;
    server
        .says("bot lia: this program cannot read all that T3 Code tells of it")
        .await;
    lab.t3.say(1, "m2", "After it, more", true);
    let read = [
        Said::cut("After it", FailureReason::ServiceRestarted),
        Said::growing("After it, more"),
    ];
    owner.until_reads_just("lia", &read).await;
    assert_eq!(lab.t3.done("message.dispatch").len(), 1);

    lab.t3.run(1, "completed");
    assert_eq!(lab.t3.until_asked(2).await, ["go", "two"]);
    let said = clean(server.stop().await);
    assert!(
        said.contains("could not read a part of what it said"),
        "{said}"
    );
    assert!(!said.contains("4711"), "{said}");
}

/// Nothing the owner read is edited: the text that changed ends as failed, and all of it comes again.
#[tokio::test]
async fn a_text_that_changes_where_it_was_read_is_told_again_whole() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.t3.say(1, "m1", "The cat sat", true);
    owner
        .until_reads_just("lia", &[Said::growing("The cat sat")])
        .await;
    lab.t3.say(1, "m1", "The dog sat down", true);
    let cut = Said::cut("The cat sat", FailureReason::Stopped);
    let again = [cut.clone(), Said::growing("The dog sat down")];
    owner.until_reads_just("lia", &again).await;

    // The same after a restart of this program: the text goes on where it was.
    clean(server.kill().await);
    lab.t3.say(1, "m1", "The dog sat down.", false);
    lab.t3.run(1, "completed");
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    let read = [
        cut,
        Said::cut("The dog sat down", FailureReason::ServiceRestarted),
        Said::whole("The dog sat down."),
    ];
    owner.until_reads_just("lia", &read).await;
    clean(server.stop().await);
}

/// The service lets a bot write four messages at once. A turn has many, and only its end says that
/// its last one is whole.
#[tokio::test]
async fn a_turn_of_many_messages_and_a_long_text_arrive_whole_and_in_order() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    let long = "é日🙂 ".repeat(MESSAGE_TEXT_MAX / 3);
    let mut told = String::new();
    for n in 0..7 {
        let words = if n == 3 {
            long.clone()
        } else {
            format!("part {n}. ")
        };
        lab.t3.say(1, &format!("m{n}"), &words, false);
        told += &words;
    }
    // All but the last are whole while the turn still runs.
    owner
        .until_reads("lia", |read| {
            let last = read.last().map(|said| said.state.clone());
            read.len() == 8 && last == Some(MessageState::Writing)
        })
        .await;
    lab.t3.run(1, "completed");
    let read = owner
        .until_reads("lia", |read| whole(read).len() == told.len())
        .await;
    assert!(whole(&read) == told, "another text is there");
    clean(server.stop().await);
}

#[tokio::test]
async fn a_turn_that_is_cut_ends_its_message_and_leaves_no_word_of_the_owner_on_the_terminal() {
    let lab = Lab::new().await;
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    let fail = |n: usize, message: &str| {
        let item = json!({
            "type": "error", "id": format!("why-{n}"), "threadId": lab.t3.thread(),
            "runId": format!("run-{n}"), "status": "failed",
            "failure": { "class": "provider_error", "message": message }
        });
        lab.t3.tell("turn-item.updated", item);
        lab.t3.run(n, "failed");
    };
    owner.write("lia", "the code of the door is 4711").await;
    lab.t3.until_asked(1).await;
    lab.t3.run(1, "running");
    lab.t3.say(1, "m1", "Half of", true);
    owner
        .until_reads_just("lia", &[Said::growing("Half of")])
        .await;
    // T3 Code says that the text no longer comes before it says why.
    lab.t3.say(1, "m1", "Half of", false);
    fail(1, "cannot read 'the code of the door is 4711'");
    let cut = [Said::cut("Half of", FailureReason::Stopped)];
    owner.until_reads_just("lia", &cut).await;
    owner.until_it("lia", BotActivity::Error).await;
    server
        .says("bot lia: its turn failed (provider_error). Its thread in T3 Code says why\n")
        .await;

    owner.write("lia", "again").await;
    lab.t3.until_asked(2).await;
    lab.t3.run(2, "running");
    owner.until_it("lia", BotActivity::Working).await;
    // Not a word of the owner's, but T3 Code can quote what they wrote before this message too.
    fail(2, "the door of 4711\nis away");
    owner.until_it("lia", BotActivity::Error).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let said = clean(server.stop().await);
    assert!(!said.contains("4711") && !said.contains("door"), "{said}");
    assert_eq!(said.matches("its turn failed").count(), 2, "{said}");
}

/// With no room for the bot's words, the bot does not go on working for nobody.
#[tokio::test]
async fn a_full_space_stops_the_turn() {
    let lab = Lab::new().await;
    lab.config(json!({ "storedBytes": 400_000 }));
    let (server, mut owner) = lab.at_work().await;
    lab.t3.say(1, "m1", &"x".repeat(1_000_000), true);
    lab.t3
        .until(|state| state.done.iter().any(|c| c["type"] == "run.interrupt"))
        .await;
    owner.until_it("lia", BotActivity::Idle).await;
    assert_eq!(interrupts(&lab), ["run-1"]);
    let said = clean(server.stop().await);
    assert!(said.contains("bot lia: the space is full"), "{said}");
}

// ---------- requests ----------

fn request(id: &str, kind: &str, feedback: bool) -> Value {
    json!({
        "id": id, "kind": kind, "status": "pending", "nodeId": "n",
        "responseCapability": {
            "type": "live", "providerSessionId": "p", "supportsFeedback": feedback
        },
        "createdAt": "2026-12-22T00:00:00.000Z", "resolvedAt": null
    })
}

/// Every kind of request is refused, and nothing is accepted or picked.
#[tokio::test]
async fn what_a_bot_asks_is_refused_and_no_option_is_picked() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    let approval = |id: &str, options: &[&str]| {
        let options: Vec<Value> = options
            .iter()
            .map(|decision| json!({ "decision": decision, "label": decision }))
            .collect();
        json!({
            "type": "approval_request", "id": format!("i-{id}"), "threadId": lab.t3.thread(),
            "requestId": id, "nodeId": "n", "requestKind": "command", "prompt": "rm x",
            "status": "waiting", "options": options
        })
    };
    let question = |id: &str, own_words: bool, several: bool| {
        json!({
            "type": "user_input_request", "id": format!("i-{id}"), "threadId": lab.t3.thread(),
            "requestId": id, "nodeId": "n", "status": "waiting",
            "questions": [{
                "id": "q", "header": "h", "question": "Erase it?",
                "allowCustomAnswer": own_words, "multiSelect": several,
                "options": [{ "label": "Yes", "description": "" }]
            }]
        })
    };
    let mut aside = request("r-aside", "user_input", false);
    aside["responseCapability"] = json!({ "type": "message" });
    let asked = [
        (
            request("r-note", "command", true),
            approval("r-note", &["accept", "decline"]),
        ),
        (
            request("r-form", "mcp-elicitation", false),
            approval("r-form", &["accept", "decline"]),
        ),
        (
            request("r-cancel", "command", true),
            approval("r-cancel", &["accept", "cancel"]),
        ),
        (
            request("r-words", "user_input", false),
            question("r-words", true, false),
        ),
        (aside, question("r-aside", true, false)),
        (
            request("r-pick", "user_input", false),
            question("r-pick", false, false),
        ),
        // None of several would be an answer too, and the owner never gave it.
        (
            request("r-none", "user_input", false),
            question("r-none", false, true),
        ),
    ];
    let mut answers = Vec::new();
    for (n, (record, item)) in asked.into_iter().enumerate() {
        if n == 6 {
            // The turn before was stopped.
            lab.t3.foreign(2, "running", &instance("lia"));
        }
        lab.t3.tell("runtime-request.updated", record);
        lab.t3.tell("turn-item.updated", item);
        let before = 2 + 1 + n;
        lab.t3.until(|state| state.done.len() > before).await;
        let answer = lab.t3.state().done[before].clone();
        answers.push(answer);
    }
    let told: Vec<_> = answers
        .iter()
        .map(|a| {
            (
                a["type"].as_str(),
                a["decision"].as_str(),
                a["feedback"].is_string(),
            )
        })
        .collect();
    let respond = Some("runtime-request.respond");
    assert_eq!(
        told,
        [
            (respond, Some("decline"), true),
            (respond, Some("decline"), false),
            (respond, Some("cancel"), false),
            (respond, None, false),
            (Some("thread.user-input.dismiss"), None, false),
            (Some("run.interrupt"), None, false),
            (Some("run.interrupt"), None, false),
        ]
    );
    let words = answers[3]["answers"]["q"].as_str().expect("own words");
    assert!(words.contains("take it as a no"), "{words}");
    owner.until_it("lia", BotActivity::Idle).await;
    let said = clean(server.stop().await);
    assert!(said.contains("bot lia: it asked its owner something (mcp-elicitation)"));
    assert!(
        !said.contains("rm x") && !said.contains("Erase it"),
        "{said}"
    );
}

/// A turn that waits for an answer nobody can give is stopped: one whose request cannot be read, or
/// that never says what it asks, and one whose refusal T3 Code could not hand to the bot.
#[tokio::test]
async fn a_turn_that_would_wait_for_ever_is_stopped() {
    let mut cases = tokio::task::JoinSet::new();
    for case in [
        "strange",
        "nameless",
        "silent",
        "unconfirmed",
        "must be answered",
    ] {
        cases.spawn(async move {
            let lab = Lab::new().await;
            let (server, mut owner) = lab.at_work().await;
            let line = match case {
                "strange" | "nameless" => {
                    let mut strange = json!({ "status": "pending", "kind": { "new": 1 } });
                    if case == "strange" {
                        strange["id"] = json!("r");
                    }
                    lab.t3.tell("runtime-request.updated", strange);
                    "it asked its owner something this program does not read"
                }
                "silent" => {
                    let silent = request("r", "command", true);
                    lab.t3.tell("runtime-request.updated", silent);
                    "it asked its owner something (command) that takes no refusal"
                }
                "unconfirmed" => {
                    let item = json!({
                        "type": "error", "threadId": lab.t3.thread(), "runId": "run-1",
                        "id": "turn-item:runtime-request-delivery-failure:r", "status": "failed",
                        "failure": { "class": "provider_error", "message": "4711" }
                    });
                    lab.t3.tell("turn-item.updated", item);
                    "T3 Code cannot say whether the bot learned that its request was refused"
                }
                _ => {
                    let why = "This question needs an answer. Answer it or stop the turn.";
                    let refuse = ("thread.user-input.dismiss".into(), vec![why.into()]);
                    lab.t3.state().refuse.extend([refuse]);
                    let mut asked = request("r", "user_input", false);
                    asked["responseCapability"] = json!({ "type": "message" });
                    lab.t3.tell("runtime-request.updated", asked);
                    lab.t3.tell("turn-item.updated", json!({
                        "type": "user_input_request", "id": "i", "threadId": lab.t3.thread(),
                        "requestId": "r", "nodeId": "n", "status": "waiting",
                        "questions": [{
                            "id": "q", "header": "h", "question": "?", "allowCustomAnswer": true,
                            "options": [{ "label": "Yes", "description": "" }]
                        }]
                    }));
                    "it asked its owner something (user_input) that takes no refusal"
                }
            };
            server.says(&format!("bot lia: {line}")).await;
            owner.until_it("lia", BotActivity::Idle).await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert_eq!(interrupts(&lab), ["run-1"], "{case}");
            // What the bot does next is not stopped for it.
            owner.write("lia", "more").await;
            lab.t3.until_asked(2).await;
            lab.t3.run(2, "running");
            owner.until_it("lia", BotActivity::Working).await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert_eq!(interrupts(&lab), ["run-1"], "{case}");
            let said = clean(server.stop().await);
            assert!(!said.contains("4711"), "{said}");
        });
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

/// T3 Code says that a request takes notes, and then takes none. The refusal goes without one.
#[tokio::test]
async fn a_refusal_whose_note_is_not_taken_goes_without_it() {
    let lab = Lab::new().await;
    let (server, _owner) = lab.at_work().await;
    let why = "Feedback requires a live approval that supports it and a decline decision.";
    let respond = "runtime-request.respond";
    lab.t3
        .state()
        .refuse
        .insert(respond.into(), vec![why.to_owned()]);
    lab.t3
        .tell("runtime-request.updated", request("r", "command", true));
    lab.t3.tell(
        "turn-item.updated",
        json!({
            "type": "approval_request", "id": "i", "threadId": lab.t3.thread(),
            "requestId": "r", "nodeId": "n", "requestKind": "command", "prompt": "rm x",
            "status": "waiting", "options": [{ "decision": "decline", "label": "No" }]
        }),
    );
    lab.t3
        .until(|state| state.done.iter().any(|c| c["type"] == respond))
        .await;
    let answer = &lab.t3.done(respond)[0];
    assert_eq!(answer["decision"], "decline");
    assert!(answer["feedback"].is_null(), "{answer}");
    assert_eq!(lab.t3.refused(respond), 1);
    clean(server.stop().await);
}

// ---------- T3 Code comes and goes ----------

#[tokio::test]
async fn t3_code_may_start_later_and_go_away_in_the_middle() {
    let mut lab = Lab::new().await;
    lab.t3.stop().await;
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    owner.until_it("lia", BotActivity::Paused).await;
    owner.write("lia", "early").await;
    server.says("bot lia: T3 Code cannot be reached").await;
    lab.t3.again().await;
    assert_eq!(lab.t3.until_asked(1).await, ["early"]);
    lab.t3.run(1, "running");
    lab.t3.say(1, "m1", "One, ", true);
    owner
        .until_reads_just("lia", &[Said::growing("One, ")])
        .await;

    lab.t3.stop().await;
    owner.until_it("lia", BotActivity::Paused).await;
    lab.t3.say(1, "m1", "One, two", false);
    lab.t3.run(1, "completed");
    owner.write("lia", "late").await;
    lab.t3.again().await;
    owner
        .until_reads_just("lia", &[Said::whole("One, two")])
        .await;
    assert_eq!(lab.t3.until_asked(2).await, ["early", "late"]);
    clean(server.stop().await);
}

/// The service goes on and only the engine starts again, as when it is made anew in the process: a text
/// goes on in the message it is in.
#[tokio::test]
async fn an_engine_made_anew_goes_on_in_the_same_message() {
    let lab = Lab::new().await;
    let inside = Inside::new(&lab).await;
    let mut owner = Owner::open(inside.central.addr()).await;
    owner.write("lia", "go").await;
    lab.t3.until_asked(1).await;
    lab.t3.run(1, "running");
    lab.t3.say(1, "m1", "One, ", true);
    owner
        .until_reads_just("lia", &[Said::growing("One, ")])
        .await;
    inside.engine_anew(&lab).await;
    lab.t3.say(1, "m1", "One, two", false);
    lab.t3.run(1, "completed");
    owner
        .until_reads_just("lia", &[Said::whole("One, two")])
        .await;
    inside.central.stop().await;
}

/// The service cut a message that was silent for ten minutes, as after a night of the machine
/// asleep. What was missing of it comes in another.
#[tokio::test]
async fn a_message_cut_for_its_silence_goes_on_in_another() {
    let lab = Lab::new().await;
    let inside = Inside::new(&lab).await;
    let mut owner = Owner::open(inside.central.addr()).await;
    owner.write("lia", "go").await;
    lab.t3.until_asked(1).await;
    lab.t3.run(1, "running");
    lab.t3.say(1, "m1", "One, ", true);
    owner
        .until_reads_just("lia", &[Said::growing("One, ")])
        .await;
    inside.passed.fetch_add(601, Ordering::SeqCst);
    let cut = Said::cut("One, ", FailureReason::Silent);
    owner
        .until_reads("lia", |read| read.first() == Some(&cut))
        .await;
    lab.t3.say(1, "m1", "One, two", false);
    lab.t3.run(1, "completed");
    owner
        .until_reads_just("lia", &[cut, Said::whole("One, two")])
        .await;
    inside.central.stop().await;
}

/// The central service in this process, whose clock and engine the test changes.
struct Inside {
    central: central::Central,
    engine: Swap,
    passed: Arc<AtomicU64>,
}

#[derive(Clone)]
struct Swap(Arc<tokio::sync::RwLock<Option<Connector>>>);

impl Engine for Swap {
    async fn deliver(&self, delivery: Delivery) -> Result<(), EngineError> {
        match &*self.0.read().await {
            Some(engine) => engine.deliver(delivery).await,
            None => Err(EngineError),
        }
    }
}

impl Inside {
    async fn new(lab: &Lab) -> Self {
        let passed = Arc::new(AtomicU64::new(0));
        let (started, more) = (std::time::Instant::now(), passed.clone());
        let steady = move || started.elapsed() + Duration::from_secs(more.load(Ordering::SeqCst));
        let clock = Clock::new(SystemTime::now, steady);
        let mut store = Store::open(&lab.at("central/store/central.db"), clock).expect("a store");
        store
            .seed(&Seed::empty(text("Casa"), text("torre")))
            .expect("seeded");
        let mut options = Options::new(([127, 0, 0, 1], 0).into());
        options.bots = Some(lab.setup().bots);
        options.timing = Timing {
            tick: Duration::from_millis(20),
            ..Timing::default()
        };
        let make = t3_adapter::central::engine(lab.setup())
            .await
            .expect("good files");
        let mut engine = None;
        let central = serve(store, options, |reports| {
            let made = Swap(Arc::new(tokio::sync::RwLock::new(Some(make(reports)))));
            engine.insert(made).clone()
        });
        let central = central.await.expect("it serves");
        Self {
            central,
            engine: engine.expect("made"),
            passed,
        }
    }

    async fn engine_anew(&self, lab: &Lab) {
        let mut engine = self.engine.0.write().await;
        *engine = None;
        let make = t3_adapter::central::engine(lab.setup())
            .await
            .expect("good files");
        *engine = Some(make(self.central.reports()));
    }
}

// ---------- kills ----------

/// The program is killed while T3 Code works on each command it sends, before the command took effect
/// and after. Started again, it has T3 Code do each thing once.
#[tokio::test]
async fn a_kill_at_any_command_doubles_and_loses_nothing() {
    let mut cases = tokio::task::JoinSet::new();
    for kind in [
        "project.create",
        "thread.create",
        "thread.runtime-mode.set",
        "message.dispatch",
        "runtime-request.respond",
        "run.interrupt",
    ] {
        for applied in [false, true] {
            cases.spawn(kill_at(kind, applied));
        }
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

async fn kill_at(kind: &'static str, applied: bool) {
    let what = format!("{kind}, applied: {applied}");
    let lab = Lab::new().await;
    let server;
    let mut asked = vec!["go"];
    if matches!(
        kind,
        "project.create" | "thread.create" | "message.dispatch"
    ) {
        lab.t3.hold(kind, applied);
        server = lab.server().await;
        let mut owner = Owner::open(server.addr()).await;
        owner.write("lia", "go").await;
    } else {
        let mut owner;
        (server, owner) = lab.at_work().await;
        lab.t3.hold(kind, applied);
        if kind == "thread.runtime-mode.set" {
            lab.t3.run(1, "completed");
            lab.t3.set("runtimeMode", json!("auto"));
            owner.write("lia", "more").await;
            asked.push("more");
        } else {
            // One that takes only its options is not answered: its turn is stopped.
            let own_words = kind == "runtime-request.respond";
            lab.t3
                .tell("runtime-request.updated", request("r", "user_input", false));
            let item = json!({
                "type": "user_input_request", "id": "i", "threadId": lab.t3.thread(),
                "requestId": "r", "nodeId": "n", "status": "waiting",
                "questions": [{
                    "id": "q", "header": "h", "question": "?", "allowCustomAnswer": own_words,
                    "options": [{ "label": "Yes", "description": "" }]
                }]
            });
            lab.t3.tell("turn-item.updated", item);
        }
    }
    lab.t3.until(|state| state.holds).await;
    clean(server.kill().await);
    let server = lab.server().await;
    assert_eq!(lab.t3.until_asked(asked.len()).await, asked, "{what}");
    lab.t3
        .until(|state| state.done.iter().any(|c| c["type"] == kind))
        .await;
    // Time to do something twice.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let done = lab.t3.done(kind);
    let once = if kind == "message.dispatch" {
        asked.len()
    } else {
        1
    };
    assert_eq!(done.len(), once, "{what}: {done:?}");
    assert_eq!(lab.t3.until_asked(1).await, asked, "{what}");
    assert_eq!(lab.t3.done("project.create").len(), 1, "{what}");
    lab.t3.thread();
    clean(server.stop().await);
}

/// The program is killed again and again while a bot writes, at a moment that moves on each time.
/// The owner reads every word once, but for the messages the kills cut.
#[tokio::test]
async fn kills_while_the_bot_writes_double_and_lose_no_word() {
    let lab = Lab::new().await;
    let (mut server, owner) = lab.at_work().await;
    drop(owner);
    let mut told = String::new();
    for n in 1..=12_u64 {
        let message = format!("m{}", n / 4);
        let mut text = String::new();
        for word in 0..(n % 4 + 1) {
            text = format!("{text}[{}.{word}]", n / 4);
        }
        let last_of_it = n % 4 == 3 || n == 12;
        lab.t3.say(1, &message, &text, !last_of_it);
        if last_of_it {
            told += &text;
        }
        tokio::time::sleep(Duration::from_millis(7 * n)).await;
        clean(server.kill().await);
        server = lab.server().await;
    }
    lab.t3.run(1, "completed");
    let mut owner = Owner::open(server.addr()).await;
    owner.until_it("lia", BotActivity::Idle).await;
    let read = owner.reads("lia").await;
    assert_eq!(whole(&read), told, "{read:#?}");
    let cut = |said: &Said| said.failure == Some(FailureReason::ServiceRestarted);
    let rest = read
        .iter()
        .filter(|said| said.state != MessageState::Complete);
    assert!(rest.clone().all(cut), "{read:#?}");
    clean(server.stop().await);
}

/// T3 Code takes a message and the answer is lost, with nobody killed. The bot hears it once.
#[tokio::test]
async fn a_lost_answer_doubles_nothing() {
    let lab = Lab::new().await;
    lab.t3.hold("message.dispatch", true);
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    owner.write("lia", "go").await;
    lab.t3.until(|state| state.holds).await;
    server.says("bot lia: T3 Code cannot be reached").await;
    // The next message goes only after the first was taken.
    owner.write("lia", "more").await;
    assert_eq!(lab.t3.until_asked(2).await, ["go", "more"]);
    clean(server.stop().await);
}

/// What the owner has of a text that goes on, without the messages that were cut.
fn not_cut(read: &[Said]) -> String {
    let there = read.iter().filter(|said| said.failure.is_none());
    there.map(|said| said.text.as_str()).collect()
}

/// The program is killed only after the owner read all there was, four times in one text, so that
/// each start goes on from words that are in four messages. A short text, and one that takes many.
#[tokio::test]
async fn a_text_cut_again_and_again_goes_on_from_all_the_owner_has() {
    let mut cases = tokio::task::JoinSet::new();
    for long in [3, MESSAGE_TEXT_MAX + 100] {
        cases.spawn(async move {
            let lab = Lab::new().await;
            let (mut server, mut owner) = lab.at_work().await;
            let mut text = String::new();
            for part in ["a", "é", "日", "🙂"] {
                text += &part.repeat(long);
                lab.t3.say(1, "m1", &text, true);
                owner.until_reads("lia", |read| not_cut(read) == text).await;
                clean(server.kill().await);
                server = lab.server().await;
                owner = Owner::open(server.addr()).await;
            }
            text += "end";
            lab.t3.say(1, "m1", &text, false);
            lab.t3.run(1, "completed");
            let read = owner.until_reads("lia", |read| whole(read) == text).await;
            let cut = |said: &&Said| said.failure == Some(FailureReason::ServiceRestarted);
            assert_eq!(read.iter().filter(cut).count(), 4, "{long}");
            clean(server.stop().await);
        });
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

/// The service lets a bot write four messages at once, and here six grow. Those after the fourth
/// wait for room, and come in their order.
#[tokio::test]
async fn messages_that_grow_together_wait_for_room_and_keep_their_order() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    for n in 1..=6 {
        lab.t3.say(1, &format!("m{n}"), &format!("[{n}"), true);
    }
    owner.until_reads("lia", |read| read.len() == 4).await;
    for n in 1..=6 {
        lab.t3.say(1, &format!("m{n}"), &format!("[{n}]"), false);
    }
    lab.t3.run(1, "completed");
    let said: Vec<_> = (1..=6).map(|n| Said::whole(&format!("[{n}]"))).collect();
    owner.until_reads_just("lia", &said).await;
    clean(server.stop().await);
}

// ---------- the files, and the token ----------

/// What the program refuses to start with, by name and without a token.
#[tokio::test]
async fn a_bad_file_stops_the_program_and_shows_no_token() {
    let lab = Lab::new().await;
    let good = lab.section();
    let with = |field: &str, value: Value| {
        let mut section = good.clone();
        section[field] = value;
        section
    };
    file(&lab.at("owner/open"), &format!("{TOKEN}\n"), 0o644);
    file(&lab.at("owner/two"), &format!("{TOKEN}\n{TOKEN}\n"), 0o600);
    file(&lab.at("lia-state/session"), &format!("{TOKEN}\n"), 0o600);
    for (section, why) in [
        (Value::Null, "no `engine` section"),
        (with("more", json!(1)), "unknown field `more`"),
        (with("session", json!(lab.at("owner/open"))), "session"),
        (
            with("session", json!(lab.at("owner/two"))),
            "one token on one line",
        ),
        (
            with("session", json!(lab.at("lia-state/session"))),
            "engine.session",
        ),
        (
            with("session", json!(lab.at("owner/node-session"))),
            "the node service's own session",
        ),
        (with("node", json!(lab.at("no.json"))), "no.json"),
    ] {
        lab.config(json!({ "engine": section }));
        let mut server = lab.server().await;
        assert!(!server.listens(), "it started with: {why}");
        let said = clean(server.ended().await);
        assert!(said.contains(why), "{why}: {said}");
    }
    let mut bots = Lab::bots();
    bots[1]["id"] = json!("nobody");
    lab.config(json!({ "bots": bots }));
    let mut server = lab.server().await;
    let said = clean(server.ended().await);
    assert!(said.contains("it has no bot nobody"), "{said}");
}

/// A session that may do more than the connector needs is not used, nor one that may do less.
#[tokio::test]
async fn a_session_with_other_rights_is_not_used() {
    let lab = Lab::new().await;
    for scopes in [
        &["orchestration:read"][..],
        &[
            "orchestration:read",
            "orchestration:operate",
            "settings:write",
        ],
        &[],
    ] {
        lab.t3.state().scopes = scopes.iter().map(|s| (*s).to_owned()).collect();
        let server = lab.server().await;
        let mut owner = Owner::open(server.addr()).await;
        owner.until_it("lia", BotActivity::Paused).await;
        owner.write("lia", "hello").await;
        // T3 Code says of a session it does not know that it may do nothing.
        server
            .says(if scopes.is_empty() {
                "bot lia: T3 Code does not take the session in the file that `engine.session` \
                 names: it ended, was taken back, or is of another T3 Code. Make another, put it in \
                 that file, and start this program again\n"
            } else {
                "bot lia: the session may do"
            })
            .await;
        assert!(lab.t3.state().done.is_empty());
        clean(server.stop().await);
    }
}
