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
use client_contract::{BotActivity, BotId, FailureReason, MessageState};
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
        for folder in ["run", "owner", "owner/base", "central"] {
            private(&lab.at(folder));
        }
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
    for case in ["missing", "off", "another program", "another driver"] {
        cases.spawn(async move {
            let lab = Lab::new().await;
            let id = instance("lia");
            let mut held = lab.registered("lia");
            match case {
                "off" => held["enabled"] = json!(false),
                "another program" => held["config"]["binaryPath"] = json!("/usr/bin/claude"),
                "another driver" => held["driver"] = json!("codex"),
                _ => {}
            }
            if case == "missing" {
                lab.t3.state().instances.remove(&id);
            } else {
                lab.t3.state().instances.insert(id, held);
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
    private(&lab.at("central/store"));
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
    assert!(said.contains(busy), "{said}");
    assert!(!said.contains("private sentence"), "{said}");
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
        .says("bot lia: its turn failed (provider_error)\n")
        .await;

    owner.write("lia", "again").await;
    lab.t3.until_asked(2).await;
    lab.t3.run(2, "running");
    owner.until_it("lia", BotActivity::Working).await;
    fail(2, "the provider\nis away");
    server
        .says("its turn failed (provider_error): the provider is away")
        .await;
    let said = clean(server.stop().await);
    assert!(!said.contains("4711"), "{said}");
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
        .until(|state| state.done.iter().any(|c| c["type"] == "thread.stop"))
        .await;
    owner.until_it("lia", BotActivity::Idle).await;
    assert_eq!(lab.t3.done("thread.stop").len(), 1);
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
    let question = |id: &str, own_words: bool| {
        json!({
            "type": "user_input_request", "id": format!("i-{id}"), "threadId": lab.t3.thread(),
            "requestId": id, "nodeId": "n", "status": "waiting",
            "questions": [{
                "id": "q", "header": "h", "question": "Erase it?",
                "allowCustomAnswer": own_words,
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
            question("r-words", true),
        ),
        (aside, question("r-aside", true)),
        (
            request("r-pick", "user_input", false),
            question("r-pick", false),
        ),
    ];
    let mut answers = Vec::new();
    for (n, (record, item)) in asked.into_iter().enumerate() {
        lab.t3.run(1, "running");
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
            (Some("thread.stop"), None, false),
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
        private(&lab.at("central/store"));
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
        "thread.stop",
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
        server.says("bot lia: the session may do").await;
        assert!(lab.t3.state().done.is_empty());
        clean(server.stop().await);
    }
}
