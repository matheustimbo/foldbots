//! The owner talks to a confined bot: from a client of the central service's contract, through
//! `foldbots-server` and a real T3 Code, to a stand-in for Claude Code that `foldbots-node` confined,
//! and back. Both services are the programs the owner runs, over files of the kind the owner writes.
//!
//! T3 Code keeps its defaults, so `continueThreadsAfterServerUpdate` is on.

use std::fs;
use std::process::Stdio;

use broker::BotId;
use client_contract::{BotActivity, FailureReason, MessageState};
use serde_json::Value;
use sha2::Digest;
use t3_adapter::engine::instance_for;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command as Program};

use super::confined::{Bot, MODEL, private, tool, tool_at, write};
use super::owner::{self, Owner, Said, Server, soon, whole};
use super::turn::command;
use super::turn::stage::*;
use super::*;

#[path = "app.rs"]
mod app;
#[path = "requests.rs"]
mod requests;
#[path = "tasks.rs"]
mod tasks;

const BOT: &str = "green";
const SCRIPT: &str = include_str!("../support/scripted_claude.sh");

/// Another provider instance, not confined: the one T3 Code asks for titles, and what a client may
/// pick for a thread. It keeps every word it gets, and must get none of the owner's.
const OUTSIDE: &str = "outside";

/// What the terminal says of a turn on the other instance: that one ran, or that it never began.
const RAN_ELSEWHERE: &str = "a turn ran in its thread on another provider instance than its own";
const STOPPED_EARLY: &str = "was stopped before it began: that instance got nothing";

/// Any call, in T3 Code's own words.
macro_rules! raw {
    ($name:ident, $tag:literal) => {
        #[derive(serde::Serialize)]
        #[serde(transparent)]
        struct $name(Value);
        impl Rpc for $name {
            const TAG: &'static str = $tag;
            type Response = Value;
        }
    };
}
raw!(RawSettings, "server.updateSettings");
raw!(RawCommand, "orchestration.dispatchCommand");
raw!(RawProject, "projects.mutate");
raw!(RawThread, "orchestration.getThreadProjection");

#[path = "gate.rs"]
mod gate;
// Behind the macro, which it uses.
#[path = "threads.rs"]
mod threads;

fn outside() -> Value {
    json!({ "instanceId": OUTSIDE, "model": MODEL })
}

/// What makes a message one for the other instance.
fn on_outside() -> Value {
    json!({ "modelSelection": outside() })
}

/// A message of another client.
fn says_in(thread: &ThreadId, text: &str, more: Value) -> Value {
    let mut command = json!({
        "type": "message.dispatch", "threadId": thread, "messageId": MessageId::random(),
        "text": text, "attachments": [], "createdBy": "user", "creationSource": "web",
        "dispatchMode": { "type": "start_immediately" }
    });
    for (key, value) in more.as_object().expect("fields") {
        command[key] = value.clone();
    }
    command
}

/// Why T3 Code refused a command.
fn why(error: T3Error) -> String {
    let T3Error::Rejected { cause, .. } = error else {
        panic!("not refused: {error}")
    };
    cause[0]["error"]["detail"]
        .as_str()
        .expect("why")
        .to_owned()
}

/// The id the connector makes of these parts.
fn made_of(parts: &[&str]) -> String {
    let mut hash = sha2::Sha256::new();
    for part in parts {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part);
    }
    let digest = hash.finalize();
    let short: String = digest[..16].iter().map(|b| format!("{b:02x}")).collect();
    format!("foldbots-{short}")
}

fn recorder() -> String {
    let title = r#"
for arg; do
  case "$arg" in -p | --print)
    IFS= read -r -d '' asked
    printf 'a title: %s\n' "$asked" >>"$here/heard"
    exit 1 ;;
  esac
done

session=0"#;
    let script = SCRIPT.replacen("\nsession=0", title, 1);
    let user = "note '{\"user\":true}'";
    let heard = format!("{user}\n      printf 'a turn: %s\\n' \"$line\" >>\"$here/heard\"");
    let script = script.replacen(user, &heard, 1);
    assert!(script.contains("a title:") && script.contains("a turn:"));
    script
}

struct Talk {
    lab: Lab,
    bot: Bot,
    node: Option<Child>,
    /// The one session of T3 Code, which `foldbots-node` holds.
    token: String,
    /// The test itself gave the instance outside something to hear.
    outside_may_hear: bool,
}

impl Talk {
    /// T3 Code with the bot's project in it, and both services' files. Neither runs yet.
    async fn new(bin: &Binary) -> Self {
        let launcher = tool("FOLDBOTS_LAUNCH_BIN");
        let programs = [
            launcher.clone(),
            tool("FOLDBOTS_GITFILTER_BIN"),
            tool("FOLDBOTS_JAIL_ENTRY"),
            tool_at("/usr/bin/bwrap"),
            tool_at("/usr/bin/curl"),
            tool_at(env!("CARGO_BIN_EXE_foldbots-server")),
            tool_at(env!("CARGO_BIN_EXE_foldbots-node")),
        ];
        let lab = Lab::start_with_programs(bin, &programs).await;
        let of_node = [
            Scope::OrchestrationRead,
            Scope::OrchestrationOperate,
            Scope::ProvidersManage,
        ];
        let at = |path: &str| lab.dir().join(path);
        for folder in ["run", "owner", "stand-in", "central"] {
            private(&at(folder));
        }
        // Confined, it can write in its state alone, and must not see T3 Code's own folder.
        let home = "here=$HOME\nPATH=/usr/bin:/bin";
        let script = SCRIPT.replace("here=$(dirname \"$0\")", home);
        assert!(script.contains(home));
        let sees = format!(
            "[ ! -e '{}' ] || unexpected 'not confined'\n\nsession=0",
            lab.profile().display()
        );
        let script = script.replacen("\nsession=0", &format!("\n{sees}"), 1);
        assert!(script.contains("not confined"));
        write(&at("stand-in/provider"), &script, 0o755);
        let bot = Bot::new(&lab, &lab.client(&of_node).await, BOT, None).await;
        lab.allow_stand_in_instance(instance_for(&BotId::new(BOT)).as_str());

        private(&at("outside/home"));
        write(&at("outside/claude"), &recorder(), 0o755);
        lab.allow_stand_in_instance(OUTSIDE);
        // The owner, who may change every setting.
        let owners = [
            Scope::OrchestrationRead,
            Scope::SettingsWrite,
            Scope::ProvidersManage,
        ];
        let admin = lab.client(&owners).await;
        for change in [
            json!({ "patch": {}, "providerInstanceMutation": {
                "operation": "upsert", "instanceId": OUTSIDE,
                "instance": { "driver": "claudeAgent", "enabled": true, "config": {
                    "binaryPath": at("outside/claude"), "homePath": at("outside/home")
                } }
            } }),
            json!({ "patch": { "textGenerationModelSelection": outside() } }),
        ] {
            admin.call(RawSettings(change)).await.expect("settings");
        }

        write(&at("key"), "lab-key-not-a-credential\n", 0o600);
        let reach = json!({ "launch_budget": 0, "projects": { bot.project.as_str(): ["read"] } });
        let policy = json!({ "format": 1, "revision": 1, "bots": { BOT: reach } });
        write(&at("policy.json"), &policy.to_string(), 0o600);
        let node_token = lab.session_text(&of_node).await;
        write(&at("owner/node-session"), &node_token, 0o600);
        let node = json!({
            "format": 1,
            "run": at("run"),
            "launcher": launcher,
            "policy": at("policy.json"),
            // No model is called: nothing listens there.
            "upstream": {
                "origin": "http://127.0.0.1:9", "credential": at("key"), "kind": "x-api-key"
            },
            "bots": [bot.entry(&lab, &at("stand-in"))],
            "engine": {
                "endpoint": lab.endpoint().url().as_str(),
                "session": at("owner/node-session"),
                "base_dir": lab.profile(),
                "model": MODEL,
            },
        });
        write(&at("node.json"), &node.to_string(), 0o600);

        let central = json!({
            "store": at("central/store/central.db"),
            "listen": "127.0.0.1:0",
            "space": "Casa",
            "machine": "torre",
            "bots": [{
                "id": BOT, "name": "Verde", "role": "Lab",
                "look": {
                    "shape": "cat", "color": "grape", "eyes": "moon",
                    "mouth": "smile", "cheek": "spot", "temperament": "calm"
                }
            }],
            "engine": { "node": at("node.json") },
        });
        write(&at("central/central.json"), &central.to_string(), 0o600);
        private(&at("central/store"));
        owner::let_in(&at("central/store/central.db"));
        Self {
            lab,
            bot,
            node: None,
            token: node_token,
            outside_may_hear: false,
        }
    }

    /// Everything runs, and the owner is there.
    async fn start(bin: &Binary) -> (Self, Server, Owner) {
        let mut talk = Self::new(bin).await;
        talk.start_node().await;
        let server = talk.server().await;
        let owner = talk.owner(&server).await;
        (talk, server, owner)
    }

    async fn start_node(&mut self) {
        let mut node = Program::new(env!("CARGO_BIN_EXE_foldbots-node"))
            .arg(self.lab.dir().join("node.json"))
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .expect("the node starts");
        let mut lines = BufReader::new(node.stderr.take().expect("piped")).lines();
        soon(async {
            let mut said = Vec::new();
            loop {
                match lines.next_line().await.expect("read") {
                    Some(line) if line.ends_with(": ready") => break,
                    Some(line) => said.push(line),
                    None => panic!("the node ended: {said:#?}"),
                }
            }
        })
        .await;
        // Nothing may block on a pipe nobody reads.
        tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
        self.node = Some(node);
    }

    async fn kill_node(&mut self) {
        let mut node = self.node.take().expect("it runs");
        node.start_kill().expect("killed");
        node.wait().await.expect("ended");
    }

    async fn server(&self) -> Server {
        Server::start(&self.lab.dir().join("central/central.json")).await
    }

    /// The owner, once the bot is free.
    async fn owner(&self, server: &Server) -> Owner {
        let mut owner = Owner::open(server.addr()).await;
        owner.until_it(BOT, BotActivity::Idle).await;
        owner
    }

    /// The owner writes a message whose turn plays `steps`.
    async fn play(&self, owner: &mut Owner, name: &str, steps: &[String]) {
        let steps = steps.join("\n") + "\n";
        write(&self.bot.state(&format!("{name}.play")), &steps, 0o600);
        owner.write(BOT, &format!("lab-play:{name}")).await;
    }

    fn cue(&self, name: &str) {
        write(&self.bot.state(name), "", 0o600);
    }

    fn notes(&self, name: &str) -> String {
        fs::read_to_string(self.bot.state(name)).unwrap_or_default()
    }

    /// What the stand-in got in answer to what it asked, in order.
    fn answers(&self) -> Vec<Value> {
        let answers = self.answers_by_request().into_iter();
        answers.map(|(_, answer)| answer).collect()
    }

    /// The same, each with the request it answers, by the id it has in the play.
    fn answers_by_request(&self) -> Vec<(String, Value)> {
        let notes = self.notes("received.jsonl");
        let notes = notes
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a note"));
        notes
            .filter(|note| note["answer"].is_object())
            .map(|note| {
                let answer = &note["answer"]["response"];
                let id = answer["request_id"].as_str().expect("a request");
                let id = id.strip_prefix("ask-").expect("one of the play");
                (id.to_owned(), answer["response"].clone())
            })
            .collect()
    }

    /// Every word that reached the instance outside.
    fn outside_heard(&self) -> String {
        fs::read_to_string(self.lab.dir().join("outside/heard")).unwrap_or_default()
    }

    /// The bot's thread, by the id the connector makes for it.
    async fn thread(&self, owner: &mut Owner) -> ThreadId {
        let channel = owner.channel(BOT).await;
        ThreadId::new(made_of(&["thread", &channel, BOT]))
    }

    /// Another client of T3 Code sends this command.
    async fn other(&self, mut command: Value) -> Result<Value, T3Error> {
        command["commandId"] = json!(CommandId::random());
        self.lab.operator().await.call(RawCommand(command)).await
    }

    /// Another client writes in the thread.
    async fn other_says(&self, thread: &ThreadId, text: &str, more: Value) {
        self.other(says_in(thread, text, more))
            .await
            .expect("taken");
    }

    /// Another client ends one turn. The error is T3 Code's reason.
    /// Another client puts the thread in the mode that asks and has the bot begin a turn there, in an
    /// instant when the connector does not look: it stands still meanwhile, or it would put the mode
    /// back before the turn begins.
    async fn other_says_in_its_mode(
        &self,
        server: &Server,
        thread: &ThreadId,
        text: &str,
        more: Value,
    ) {
        let signal = |what: &str| {
            let mut kill = std::process::Command::new("/usr/bin/kill");
            let sent = kill.arg(what).arg(server.pid().to_string()).status();
            assert!(sent.expect("kill runs").success());
        };
        signal("-STOP");
        let mode = json!({
            "type": "thread.runtime-mode.set", "threadId": thread,
            "runtimeMode": "approval-required"
        });
        self.until_taken(mode).await;
        let begun = async || {
            let raw = self.raw_thread(thread).await;
            let runs = raw["runs"].as_array().expect("runs");
            let waits = ["preparing", "queued", "starting"];
            let begun = |run: &&Value| waits.iter().all(|waits| run["status"] != *waits);
            runs.iter().filter(begun).count()
        };
        let before = begun().await;
        self.other_says(thread, text, more).await;
        // It can be over by then, and leave something in the background.
        soon(async {
            while begun().await == before {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        signal("-CONT");
    }

    async fn interrupt(&self, thread: &ThreadId, run: &str) -> Result<Value, String> {
        let end = json!({ "type": "run.interrupt", "threadId": thread, "runId": run });
        self.other(end).await.map_err(why)
    }

    /// A thread of another client, on the bot's instance.
    async fn other_thread(&self) -> ThreadId {
        let thread = ThreadId::random();
        let made = json!({
            "type": "thread.create", "threadId": thread, "projectId": self.bot.project,
            "title": "Verde", "modelSelection": self.own(), "runtimeMode": "full-access",
            "interactionMode": "default", "branch": null, "worktreePath": null,
            "createdBy": "user", "creationSource": "web"
        });
        self.other(made).await.expect("made");
        thread
    }

    /// The thread's turn at `at` stands so. Gives back its id.
    async fn until_run(&self, thread: &ThreadId, at: usize, status: &str) -> String {
        let client = self.lab.operator().await;
        let since = std::time::Instant::now();
        loop {
            let fields = json!({ "threadId": thread, "fields": ["runs"] });
            let raw = client.call(RawThread(fields)).await.expect("the thread");
            let run = &raw["runs"][at];
            if run["status"] == status {
                println!("turn {at}: {status} after {:?}", since.elapsed());
                return run["id"].as_str().expect("an id").to_owned();
            }
            let late = since.elapsed() > Duration::from_secs(30);
            assert!(!late, "turn {at} is not {status}: {:#}", raw["runs"]);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Behind the thread's first turn waits a message that names no instance. Another client writes
    /// for the instance outside, which plays `steps`, and moves that before it. Gives back the ids of
    /// both turns: T3 Code changes their order in the list.
    async fn goes_elsewhere_first(&self, thread: &ThreadId, steps: &[String]) -> (Value, Value) {
        let play = self.lab.dir().join("outside/away.play");
        write(&play, &(steps.join("\n") + "\n"), 0o600);
        self.other_says(thread, "lab-play:away", on_outside()).await;
        let raw = self.raw_thread(thread).await;
        let [_, waits, away] = &raw["runs"].as_array().expect("runs")[..] else {
            panic!("not three turns: {raw:#}")
        };
        assert_eq!(waits["providerInstanceId"], self.own()["instanceId"]);
        let (waits, away) = (waits["id"].clone(), away["id"].clone());
        let first = json!({
            "type": "queued-run.reorder", "threadId": thread, "runId": away, "beforeRunId": waits
        });
        self.other(first).await.expect("moved");
        (waits, away)
    }

    /// The turn of this id, once it stands so.
    async fn until_turn(&self, thread: &ThreadId, id: &Value, status: &str) -> Value {
        soon(async {
            loop {
                let raw = self.raw_thread(thread).await;
                let mut runs = raw["runs"].as_array().expect("runs").iter();
                let run = runs.find(|run| run["id"] == *id).expect("the turn");
                if run["status"] == status {
                    return run.clone();
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
    }

    async fn selection(&self, thread: &ThreadId) -> Value {
        self.raw_thread(thread).await["thread"]["modelSelection"].clone()
    }

    /// The same, as soon as nothing runs in the thread.
    async fn until_taken(&self, command: Value) {
        soon(async {
            while self.other(command.clone()).await.is_err() {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        })
        .await;
    }

    /// What makes a message one for the bot's instance.
    fn on_own(&self) -> Value {
        json!({ "modelSelection": self.own() })
    }

    /// The bot's own instance, as T3 Code names it.
    fn own(&self) -> Value {
        json!({ "instanceId": instance_for(&BotId::new(BOT)), "model": MODEL })
    }

    /// How many turns of the thread name another instance than the bot's.
    fn not_the_bots(&self, raw: &Value) -> usize {
        let own = &self.own()["instanceId"];
        let runs = raw["runs"].as_array().expect("runs").iter();
        runs.filter(|run| run["providerInstanceId"] != *own).count()
    }

    async fn raw_thread(&self, thread: &ThreadId) -> Value {
        let fields = json!({ "threadId": thread, "fields": ["runs"] });
        let client = self.lab.operator().await;
        client.call(RawThread(fields)).await.expect("the thread")
    }

    /// How many sessions the provider began.
    fn sessions(&self) -> usize {
        let notes = self.notes("received.jsonl");
        let kept = notes.lines().filter(|note| note.contains("\"kept\":true"));
        kept.count()
    }

    /// What the program said, which never holds the session token.
    fn clean(&self, said: String) -> String {
        assert!(!said.contains(&self.token), "the session token was printed");
        said
    }

    /// The one thread that holds these words.
    async fn thread_of(&self, words: &str) -> ThreadId {
        let client = self.lab.operator().await;
        let search = SearchThreads {
            query: words.into(),
            project_ids: None,
        };
        let found = client.call(search).await.expect("a search");
        found.matches.first().expect("a match").thread_id.clone()
    }

    /// The messages of the owner that T3 Code holds, in the bot's one thread.
    async fn stored(&self, words: &str) -> usize {
        let client = self.lab.operator().await;
        let found = client
            .call(SearchThreads {
                query: words.into(),
                project_ids: Some(vec![self.bot.project.clone()]),
            })
            .await
            .expect("a search");
        let thread = &found.matches.first().expect("a match").thread_id;
        let stored = projection(&client, thread).await;
        let of_the_owner = stored.messages.iter().filter(|m| m.role == Role::User);
        of_the_owner.filter(|m| m.text == words).count()
    }

    async fn finish(self, server: Server) {
        self.clean(server.stop().await);
        self.ends().await;
    }

    async fn ends(mut self) {
        let unexpected = self.notes("unexpected.log");
        assert!(unexpected.is_empty(), "the stand-in saw {unexpected}");
        assert!(!self.notes("received.jsonl").is_empty(), "it never ran");
        let heard = self.outside_heard();
        let silent = self.outside_may_hear || heard.is_empty();
        assert!(silent, "another instance heard: {heard}");
        if let Some(mut node) = self.node.take() {
            let pid = rustix::process::Pid::from_raw(node.id().expect("it runs") as i32);
            rustix::process::kill_process(pid.expect("a pid"), rustix::process::Signal::TERM)
                .expect("told");
            soon(node.wait()).await.expect("ended");
        }
        self.lab.finish().await;
    }
}

/// The text of a turn in two parts, and its play: after the first it waits for the cue `rest`.
fn in_two(rest: &str) -> (String, String, Vec<String>) {
    let (first, all) = ("One.\n\n".to_owned(), "One.\n\nTwo. 🌍".to_owned());
    let mut steps = begins("m");
    steps.extend([grows(&first), on_cue(rest), grows("Two. 🌍")]);
    steps.extend(is_whole("m", &all));
    steps.push(ends(None));
    (first, all, steps)
}

fn growing_like(first: &str) -> impl Fn(&[Said]) -> bool {
    move |read: &[Said]| {
        read.last().is_some_and(|said| {
            said.state == MessageState::Writing && said.text.trim() == first.trim()
        })
    }
}

/// A message, its answer growing, what the bot does at each step, a tool, and a second message
/// while the first is answered.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn the_owner_talks_to_a_confined_bot() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start(&bin).await;
        let (first, all, mut steps) = in_two("two");
        steps.pop();
        steps.extend([uses("t", "Bash", &command("printf lab")), on_cue("used")]);
        steps.extend([gave("t"), says("m2", "Three."), ends(None)]);
        talk.play(&mut owner, "talk", &steps).await;
        owner.until_reads(BOT, growing_like(&first)).await;
        assert_eq!(owner.does(BOT).await, BotActivity::Writing);
        owner.write(BOT, "and you?").await;
        talk.cue("two");
        owner.until_it(BOT, BotActivity::Working).await;
        assert_eq!(whole(&owner.reads(BOT).await), "", "the turn is not over");
        talk.cue("used");
        let read = owner
            .until_reads(BOT, |read| whole(read).ends_with("Three."))
            .await;
        assert_eq!(read, [Said::whole(&all), Said::whole("Three.")]);
        // The second message's turn plays nothing and ends at once.
        soon(async {
            while talk
                .notes("received.jsonl")
                .matches("\"user\":true")
                .count()
                < 2
            {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        owner.until_it(BOT, BotActivity::Done).await;
        let did = owner.did(BOT);
        let steps = [
            BotActivity::Thinking,
            BotActivity::Writing,
            BotActivity::Working,
            BotActivity::Done,
        ];
        let mut left = did.iter();
        let in_order = steps
            .iter()
            .all(|step| left.any(|activity| activity == step));
        assert!(in_order, "{did:?}");
        assert_eq!(talk.stored("and you?").await, 1);
        talk.finish(server).await;
    })
    .await;
}

/// `foldbots-server` is killed while the bot writes, and stopped between two turns.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_conversation_goes_on_after_the_server_was_killed() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start(&bin).await;
        let (first, all, steps) = in_two("two");
        talk.play(&mut owner, "talk", &steps).await;
        let read = owner.until_reads(BOT, growing_like(&first)).await;
        let cut = Said::cut(&read[0].text, FailureReason::ServiceRestarted);
        talk.clean(server.kill().await);
        // The bot goes on meanwhile, and ends.
        talk.cue("two");
        tokio::time::sleep(Duration::from_secs(2)).await;
        let server = talk.server().await;
        let mut owner = talk.owner(&server).await;
        owner
            .until_reads_just(BOT, &[cut.clone(), Said::whole(&all)])
            .await;

        talk.clean(server.stop().await);
        let server = talk.server().await;
        let mut owner = talk.owner(&server).await;
        let answer = [says("n", "Still here."), ends(None)];
        talk.play(&mut owner, "again", &answer).await;
        let read = [cut, Said::whole(&all), Said::whole("Still here.")];
        owner.until_reads_just(BOT, &read).await;
        for message in ["lab-play:talk", "lab-play:again"] {
            assert_eq!(talk.stored(message).await, 1);
        }
        talk.finish(server).await;
    })
    .await;
}

/// T3 Code is killed while the bot writes and another message waits. The owner writes while it is
/// away. The cut turn goes on by itself, and T3 Code answers both messages, each once. Their order
/// is T3 Code's: a message that comes while the cut turn goes on is queued behind the one held.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_conversation_goes_on_after_t3_code_was_killed() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        let (first, _, steps) = in_two("never");
        talk.play(&mut owner, "talk", &steps).await;
        owner.until_reads(BOT, growing_like(&first)).await;
        let held = [says("h", "The one held."), ends(None)];
        talk.play(&mut owner, "held", &held).await;
        soon(async {
            while talk.stored("lab-play:talk").await + talk.stored("lab-play:held").await < 2 {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;

        let endpoint = talk.lab.endpoint();
        talk.lab.kill();
        owner.until_it(BOT, BotActivity::Paused).await;
        let next = [says("n", "The one of now."), ends(None)];
        talk.play(&mut owner, "next", &next).await;
        talk.lab.serve_again(&endpoint).await;
        let read = owner
            .until_reads(BOT, |read| {
                let read = whole(read);
                read.contains("The one held.") && read.contains("The one of now.")
            })
            .await;
        assert_eq!(read[0].state, MessageState::Failed);
        assert_eq!(read[0].text.trim(), first.trim());
        // What the stand-in says of a turn that plays nothing, as the one that goes on.
        let mut answers: Vec<_> = read[1..].iter().map(|said| said.text.as_str()).collect();
        println!("the answers after T3 Code was killed: {answers:?}");
        answers.sort_unstable();
        assert_eq!(answers, ["The one held.", "The one of now.", "ok"]);
        owner.until_it(BOT, BotActivity::Done).await;
        for message in ["lab-play:talk", "lab-play:held", "lab-play:next"] {
            assert_eq!(talk.stored(message).await, 1);
        }
        talk.finish(server).await;
    })
    .await;
}

/// The node service is killed while the bot writes, and starts again. The turn in the air goes on to
/// its end meanwhile, unseen in the app, which has all of it once the node service is back.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_conversation_goes_on_after_the_node_service_was_killed() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        let (first, all, steps) = in_two("two");
        talk.play(&mut owner, "talk", &steps).await;
        owner.until_reads(BOT, growing_like(&first)).await;
        talk.kill_node().await;
        // The way to T3 Code went with it.
        owner.until_it(BOT, BotActivity::Paused).await;
        talk.cue("two");
        talk.start_node().await;
        let read = owner
            .until_reads(BOT, |read| read[0].state != MessageState::Writing)
            .await;
        println!(
            "the turn whose node service was killed: {:?}",
            read[0].state
        );
        assert_eq!(read, [Said::whole(&all)]);
        let answer = [says("n", "Still here."), ends(None)];
        talk.play(&mut owner, "again", &answer).await;
        owner
            .until_reads(BOT, |read| whole(read).ends_with("Still here."))
            .await;
        talk.finish(server).await;
    })
    .await;
}

/// Before the node service runs and registered the bot, T3 Code gets nothing of what the owner writes.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_message_waits_for_a_bot_that_is_not_registered() {
    each_binary(|bin| async move {
        let mut talk = Talk::new(&bin).await;
        let server = talk.server().await;
        let mut owner = Owner::open(server.addr()).await;
        owner.until_it(BOT, BotActivity::Paused).await;
        let answer = [says("n", "Here."), ends(None)];
        talk.play(&mut owner, "wait", &answer).await;
        server.says("the node service does not answer").await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        let client = talk.lab.operator().await;
        let found = client
            .call(SearchThreads {
                query: "lab-play:wait".into(),
                project_ids: None,
            })
            .await
            .expect("a search");
        assert!(found.matches.is_empty(), "T3 Code got it");
        talk.start_node().await;
        owner.until_reads_just(BOT, &[Said::whole("Here.")]).await;
        assert_eq!(talk.stored("lab-play:wait").await, 1);
        talk.finish(server).await;
    })
    .await;
}

/// T3 Code ends a provider's session that stood idle for two minutes. The next message begins
/// another.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_message_after_a_long_pause_is_answered() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start(&bin).await;
        let answer = |text: &str| [says("n", text), ends(None)];
        talk.play(&mut owner, "before", &answer("Before.")).await;
        owner.until_reads_just(BOT, &[Said::whole("Before.")]).await;
        let sessions = talk.sessions();
        assert!(sessions > 0);
        drop(owner);
        // Longer than the two minutes, and what the engine takes to notice.
        tokio::time::sleep(Duration::from_secs(150)).await;
        let mut owner = Owner::open(server.addr()).await;
        talk.play(&mut owner, "after", &answer("After.")).await;
        let both = [Said::whole("Before."), Said::whole("After.")];
        owner.until_reads_just(BOT, &both).await;
        assert!(talk.sessions() > sessions, "the session never ended");
        owner.until_it(BOT, BotActivity::Done).await;
        talk.finish(server).await;
    })
    .await;
}

// ---------- no other instance ----------

/// T3 Code asks another instance for a title when a thread's first messages were its own commands.
/// The owner's first words are such commands here, and the bot gets them as words.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn what_the_owner_writes_reaches_no_instance_but_the_bots() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        let thread = talk.thread(&mut owner).await;
        let ok = Said::whole("ok");
        let mut read = Vec::new();
        for words in ["/compact", "/logout", "/goal eat", "the surprise party"] {
            owner.write(BOT, words).await;
            read.push(ok.clone());
            owner.until_reads_just(BOT, &read).await;
        }
        let endpoint = talk.lab.endpoint();
        talk.lab.kill();
        owner.until_it(BOT, BotActivity::Paused).await;
        talk.lab.serve_again(&endpoint).await;
        owner.write(BOT, "its cake").await;
        read.push(ok);
        owner.until_reads_just(BOT, &read).await;
        // A title is asked for after the turn began, and not waited for.
        tokio::time::sleep(Duration::from_secs(5)).await;
        let raw = talk.raw_thread(&thread).await;
        assert_eq!(raw["thread"]["titleRenamed"], true);
        assert_eq!(raw["thread"]["title"], "Verde");
        assert_eq!(talk.not_the_bots(&raw), 0, "{raw:#}");
        talk.finish(server).await;
    })
    .await;
}

/// The same for a thread that was there before the connector knew of titles, with a command in it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_thread_of_an_earlier_connector_gets_no_title_from_another_instance() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        let bots = talk.thread(&mut owner).await;
        let other = ThreadId::random();
        for (thread, words) in [(&bots, "the surprise party"), (&other, "of no secret")] {
            let made = json!({
                "type": "thread.create", "threadId": thread, "projectId": talk.bot.project,
                "title": "Verde", "modelSelection": talk.own(), "runtimeMode": "full-access",
                "interactionMode": "default", "branch": null, "worktreePath": null,
                "createdBy": "user", "creationSource": "web"
            });
            talk.other(made).await.expect("made");
            talk.other_says(thread, "/compact", json!({})).await;
            soon(async {
                while talk.raw_thread(thread).await["runs"][0]["completedAt"].is_null() {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await;
            if *thread == bots {
                owner.write(BOT, words).await;
                owner.until_reads_just(BOT, &[Said::whole("ok")]).await;
                tokio::time::sleep(Duration::from_secs(5)).await;
                assert_eq!(talk.outside_heard(), "");
            } else {
                // The recorder does hear what T3 Code asks of it.
                talk.other_says(thread, words, json!({})).await;
                soon(async {
                    while !talk.outside_heard().contains(words) {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                })
                .await;
            }
        }
        assert!(!talk.outside_heard().contains("surprise"));
        talk.outside_may_hear = true;
        talk.finish(server).await;
    })
    .await;
}

/// What T3 Code begins by itself, and what waited for another instance: a notice of a command in
/// the background, a turn that goes on after a restart, and a message that T3 Code held.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn what_begins_without_the_owner_runs_on_the_bots_instance() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        let thread = talk.thread(&mut owner).await;
        let set = json!({
            "type": "thread.model-selection.set", "threadId": thread, "modelSelection": outside()
        });
        talk.play(&mut owner, "bg", &in_the_background()).await;
        owner.until_reads_just(BOT, &[Said::whole("Begun.")]).await;
        let refused = talk.other(set.clone()).await;
        assert!(
            refused.is_err(),
            "it was put elsewhere with a command under way"
        );
        talk.cue("wake");
        let mut read = vec![Said::whole("Begun."), Said::whole("Woken.")];
        owner.until_reads_just(BOT, &read).await;
        owner.until_it(BOT, BotActivity::Done).await;

        // Once nothing runs, T3 Code lets anyone pick another instance.
        talk.until_taken(set).await;
        server.says("The thread was put back on its own").await;
        let raw = talk.raw_thread(&thread).await;
        assert_eq!(raw["thread"]["modelSelection"], talk.own());

        // A message for another instance waits behind a turn when everything is killed.
        let (first, _, steps) = in_two("never");
        talk.play(&mut owner, "talk", &steps).await;
        owner.until_reads(BOT, growing_like(&first)).await;
        talk.clean(server.kill().await);
        let elsewhere = json!({ "modelSelection": outside() });
        talk.other_says(&thread, "for another", elsewhere).await;
        let endpoint = talk.lab.endpoint();
        talk.lab.kill();
        talk.lab.serve_again(&endpoint).await;
        let server = talk.server().await;
        let mut owner = Owner::open(server.addr()).await;
        server
            .says("a message in its thread waited for another provider instance than its own")
            .await;
        owner.write(BOT, "and now?").await;
        // The cut turn goes on by itself, and then the message is answered.
        let cut = Said::cut(&first, FailureReason::ServiceRestarted);
        let like = |read: &[Said]| {
            read.len() == 5 && read[2].text.trim() == cut.text.trim() && read[2].state == cut.state
        };
        owner.until_reads(BOT, like).await;
        read.extend([Said::whole("ok"), Said::whole("ok")]);
        owner
            .until_reads(BOT, |now| whole(now) == whole(&read))
            .await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        let raw = talk.raw_thread(&thread).await;
        // Only the one that was taken back, before it began.
        assert_eq!(talk.not_the_bots(&raw), 1, "{raw:#}");
        assert_eq!(raw["thread"]["modelSelection"], talk.own());
        talk.finish(server).await;
    })
    .await;
}

/// A client that picks another instance for a message begins it there at once. That turn is stopped,
/// and the bot's thread goes on where it was. What T3 Code gave that instance before may be out.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_turn_someone_begins_on_another_instance_is_stopped() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        let thread = talk.thread(&mut owner).await;
        owner.write(BOT, "hello").await;
        let mut read = vec![Said::whole("ok")];
        owner.until_reads_just(BOT, &read).await;
        owner.until_it(BOT, BotActivity::Done).await;
        let (_, _, steps) = in_two("never");
        write(
            &talk.lab.dir().join("outside/away.play"),
            &(steps.join("\n") + "\n"),
            0o600,
        );
        let elsewhere = json!({ "modelSelection": outside() });
        talk.other_says(&thread, "lab-play:away", elsewhere).await;
        let began = soon(async {
            loop {
                let raw = talk.raw_thread(&thread).await;
                let back = raw["thread"]["modelSelection"] == talk.own();
                let status = raw["runs"][1]["status"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                if back && ["interrupted", "cancelled", "failed"].contains(&status.as_str()) {
                    println!("the turn on another instance: {status}");
                    break !raw["runs"][1]["startedAt"].is_null();
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        // Whether it began before it was stopped is T3 Code's to say, and what is told follows that.
        println!("it began: {began}");
        server
            .says(if began { RAN_ELSEWHERE } else { STOPPED_EARLY })
            .await;
        assert!(began || !talk.outside_heard().contains("lab-play:away"));
        owner.write(BOT, "and you?").await;
        read.push(Said::whole("ok"));
        owner
            .until_reads(BOT, |now| whole(now) == whole(&read))
            .await;
        talk.outside_may_hear = true;
        talk.finish(server).await;
    })
    .await;
}

/// A turn that waits for a folder to be made ready, as when a client asks for a worktree. It has no
/// `startedAt`, and is stopped before it gets one.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_turn_that_never_began_gave_its_instance_nothing() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start(&bin).await;
        let thread = talk.thread(&mut owner).await;
        owner.write(BOT, "hello").await;
        owner.until_reads_just(BOT, &[Said::whole("ok")]).await;
        owner.until_it(BOT, BotActivity::Done).await;
        let mut early = on_outside();
        early["dispatchMode"] = json!({ "type": "defer_start" });
        talk.other_says(&thread, "for another", early).await;
        server.says(STOPPED_EARLY).await;
        let raw = talk.raw_thread(&thread).await;
        assert_eq!(raw["runs"][1]["status"], "interrupted");
        assert_eq!(raw["runs"][1]["startedAt"], Value::Null);
        owner.write(BOT, "and you?").await;
        let both = [Said::whole("ok"), Said::whole("ok")];
        owner.until_reads_just(BOT, &both).await;
        assert!(!server.said().contains(RAN_ELSEWHERE), "{}", server.said());
        // It sees too that the other instance heard nothing at all.
        talk.finish(server).await;
    })
    .await;
}

/// What names no instance waits behind a turn elsewhere. Its record names the bot's own instance, and
/// it would begin on the one the thread is on. T3 Code takes its own notices from no client, and
/// marks what a client sends so with the same rule.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn what_names_no_instance_behind_a_turn_elsewhere_never_begins() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        let thread = talk.thread(&mut owner).await;
        let (first, all, steps) = in_two("now");
        talk.play(&mut owner, "talk", &steps).await;
        let read = owner.until_reads(BOT, growing_like(&first)).await;
        talk.clean(server.kill().await);
        talk.other_says(&thread, "for whoever", json!({})).await;
        let steps = [says("n", "Not the bot."), on_cue("never"), ends(None)];
        let (waits, away) = talk.goes_elsewhere_first(&thread, &steps).await;
        talk.cue("now");
        talk.until_turn(&thread, &away, "running").await;
        assert_eq!(talk.selection(&thread).await, outside());

        let server = talk.server().await;
        let mut owner = Owner::open(server.addr()).await;
        server
            .says("a message sent with no provider instance")
            .await;
        server.says(RAN_ELSEWHERE).await;
        let taken = talk.until_turn(&thread, &waits, "cancelled").await;
        assert_eq!(taken["startedAt"], Value::Null);
        talk.until_turn(&thread, &away, "interrupted").await;
        assert!(!talk.outside_heard().contains("for whoever"));
        owner.write(BOT, "and you?").await;
        let cut = Said::cut(&read[0].text, FailureReason::ServiceRestarted);
        let read = [cut, Said::whole(&all), Said::whole("ok")];
        owner.until_reads_just(BOT, &read).await;
        assert_eq!(talk.selection(&thread).await, talk.own());
        talk.outside_may_hear = true;
        talk.finish(server).await;
    })
    .await;
}

/// The same with `foldbots-server` off: T3 Code begins it on the other instance, against its record.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn what_names_no_instance_begins_where_the_thread_is() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        let thread = talk.thread(&mut owner).await;
        let (first, _, steps) = in_two("now");
        talk.play(&mut owner, "talk", &steps).await;
        owner.until_reads(BOT, growing_like(&first)).await;
        talk.clean(server.kill().await);
        talk.other_says(&thread, "for whoever", json!({})).await;
        let away = [says("n", "Not the bot."), ends(None)];
        let (waits, _) = talk.goes_elsewhere_first(&thread, &away).await;
        talk.cue("now");
        let ran = talk.until_turn(&thread, &waits, "completed").await;
        assert_eq!(ran["providerInstanceId"], OUTSIDE);
        assert!(talk.outside_heard().contains("for whoever"));

        let server = talk.server().await;
        server.says_times(RAN_ELSEWHERE, 2).await;
        talk.outside_may_hear = true;
        talk.finish(server).await;
    })
    .await;
}

/// Two turns run elsewhere to their end while `foldbots-server` is off, and the second leaves a
/// command in the background. Both are told at the start, what was left is stopped, and the owner
/// reads none of it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_turn_elsewhere_while_the_server_was_off_is_told() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        let thread = talk.thread(&mut owner).await;
        owner.write(BOT, "hello").await;
        owner.until_reads_just(BOT, &[Said::whole("ok")]).await;
        talk.clean(server.kill().await);
        let one = [says("n", "Not the bot."), ends(None)].join("\n") + "\n";
        let left = in_the_background().join("\n") + "\n";
        for (at, name, steps) in [(1, "one", one), (2, "left", left)] {
            let play = talk.lab.dir().join(format!("outside/{name}.play"));
            write(&play, &steps, 0o600);
            talk.other_says(&thread, &format!("lab-play:{name}"), on_outside())
                .await;
            talk.until_run(&thread, at, "completed").await;
        }

        let server = talk.server().await;
        let mut owner = Owner::open(server.addr()).await;
        let line = RAN_ELSEWHERE;
        server.says_times(line, 2).await;
        let said = server.said();
        assert_eq!(said.matches("It ended before").count(), 1, "{said}");
        let stopped = "This program stopped what still ran of it";
        assert_eq!(said.matches(stopped).count(), 1, "{said}");
        server.says("The thread was put back on its own").await;
        // What waited in the background there wakes nothing now.
        write(&talk.lab.dir().join("outside/wake"), "", 0o600);
        owner.write(BOT, "and you?").await;
        let both = [Said::whole("ok"), Said::whole("ok")];
        owner.until_reads_just(BOT, &both).await;
        assert_eq!(talk.selection(&thread).await, talk.own());
        let raw = talk.raw_thread(&thread).await;
        assert_eq!(talk.not_the_bots(&raw), 2, "{raw:#}");
        assert_eq!(raw["runs"].as_array().expect("runs").len(), 4);
        talk.clean(server.stop().await);

        // The app has what the bot said since, so all of it was told before.
        let server = talk.server().await;
        let mut owner = talk.owner(&server).await;
        owner.until_reads_just(BOT, &both).await;
        assert!(!server.said().contains(line), "{}", server.said());
        talk.outside_may_hear = true;
        talk.finish(server).await;
    })
    .await;
}

/// The owner's message waits in T3 Code behind a turn elsewhere and another that waits for the same
/// place. The first is stopped, the second never begins, and the message is answered without another.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_message_behind_a_turn_elsewhere_is_answered() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        let thread = talk.thread(&mut owner).await;
        owner.write(BOT, "hello").await;
        owner.until_reads_just(BOT, &[Said::whole("ok")]).await;
        talk.clean(server.kill().await);
        let (_, _, steps) = in_two("never");
        let play = talk.lab.dir().join("outside/away.play");
        write(&play, &(steps.join("\n") + "\n"), 0o600);
        talk.other_says(&thread, "lab-play:away", on_outside())
            .await;
        talk.until_run(&thread, 1, "running").await;
        talk.other_says(&thread, "for another", on_outside()).await;
        talk.other_says(&thread, "and you?", talk.on_own()).await;
        let server = talk.server().await;
        let mut owner = Owner::open(server.addr()).await;
        let both = [Said::whole("ok"), Said::whole("ok")];
        owner.until_reads_just(BOT, &both).await;
        let raw = talk.raw_thread(&thread).await;
        assert_eq!(raw["runs"][1]["status"], "interrupted");
        assert_eq!(raw["runs"][2]["status"], "cancelled");
        assert_eq!(raw["runs"][2]["startedAt"], Value::Null);
        assert!(!talk.outside_heard().contains("for another"));
        assert_eq!(raw["thread"]["modelSelection"], talk.own());
        assert!(!server.said().contains("T3 Code holds a message"));
        talk.outside_may_hear = true;
        talk.finish(server).await;
    })
    .await;
}

/// T3 Code took a message, the answer never came, and the thread was deleted. The lost answer is
/// played by another client, which sends the message first, as the connector will.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_message_t3_code_took_in_a_deleted_thread_stops_no_other() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start(&bin).await;
        let first = talk.thread(&mut owner).await;
        owner.write(BOT, "hello").await;
        owner.until_reads_just(BOT, &[Said::whole("ok")]).await;
        owner.until_it(BOT, BotActivity::Done).await;
        // The connector cannot send while the mode is another and a turn runs.
        let (one, _, steps) = in_two("never");
        write(
            &talk.bot.state("long.play"),
            &(steps.join("\n") + "\n"),
            0o600,
        );
        talk.other_says_in_its_mode(&server, &first, "lab-play:long", talk.on_own())
            .await;
        owner
            .until_reads(BOT, |read| read.len() == 2 && growing_like(&one)(read))
            .await;
        owner.write(BOT, "lost").await;
        server
            .says("does not let the mode of its thread be set")
            .await;
        let lost = owner.wrote(BOT, "lost").await;
        let mut command = says_in(&first, "lost", talk.on_own());
        command["messageId"] = json!(made_of(&["message", &lost]));
        command["commandId"] = json!(made_of(&["command", "Send", &lost]));
        let client = talk.lab.operator().await;
        client.call(RawCommand(command)).await.expect("taken");
        let gone = json!({ "type": "thread.delete", "threadId": first });
        talk.other(gone).await.expect("deleted");

        let line = "T3 Code took a message you wrote in the thread that was then deleted";
        server.says(line).await;
        owner.write(BOT, "and now?").await;
        owner
            .until_reads(BOT, |read| read.len() == 3 && read[2] == Said::whole("ok"))
            .await;
        assert_ne!(talk.thread_of("and now?").await, first);
        assert_eq!(server.said().matches(line).count(), 1);
        talk.finish(server).await;
    })
    .await;
}

/// T3 Code changes no mode while a turn runs or a command in the background, and says so each time.
/// What the owner writes waits for that, however long it takes.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_message_waits_out_a_mode_that_cannot_be_set() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start(&bin).await;
        let thread = talk.thread(&mut owner).await;
        owner.write(BOT, "hello").await;
        owner.until_reads_just(BOT, &[Said::whole("ok")]).await;
        owner.until_it(BOT, BotActivity::Done).await;
        let (_, all, long) = in_two("two");
        let mut told = "ok".to_owned();
        for (name, steps, wait_for, cue, rest) in [
            ("long", long, "One.", "two", all.as_str()),
            ("bg", in_the_background(), "Begun.", "wake", "Begun.Woken."),
        ] {
            write(
                &talk.bot.state(&format!("{name}.play")),
                &(steps.join("\n") + "\n"),
                0o600,
            );
            let play = format!("lab-play:{name}");
            talk.other_says_in_its_mode(&server, &thread, &play, json!({}))
                .await;
            owner
                .until_reads(BOT, |read| {
                    read.last().is_some_and(|said| said.text.trim() == wait_for)
                })
                .await;
            let after = format!("after {name}");
            owner.write(BOT, &after).await;
            // Tries at 0, 0.5, 1.5, 3.5 and 7.5 seconds.
            tokio::time::sleep(Duration::from_secs(9)).await;
            let raw = talk.raw_thread(&thread).await;
            assert_eq!(raw["thread"]["runtimeMode"], "approval-required");
            talk.cue(cue);
            told += rest;
            told += "ok";
            owner.until_reads(BOT, |read| whole(read) == told).await;
            owner.until_it(BOT, BotActivity::Done).await;
            assert_eq!(talk.stored(&after).await, 1);
            let raw = talk.raw_thread(&thread).await;
            assert_eq!(raw["thread"]["runtimeMode"], "full-access");
        }
        let said = server.said();
        let line = "T3 Code does not let the mode of its thread be set now. What you write waits";
        assert_eq!(said.matches(line).count(), 2, "{said}");
        // While the command runs in the background the thread is not in the mode of the file, whether
        // the owner writes or not. A turn is waited for in silence.
        let line =
            "your file has it act without asking you first, and T3 Code does not let the mode";
        assert_eq!(said.matches(line).count(), 1, "{said}");
        talk.finish(server).await;
    })
    .await;
}

/// What ends a turn, and what becomes of what waits behind it. The connector interrupts the one turn
/// it means, since stopping the thread also holds the owner's next message, whatever runs there.
/// No connector is here, and the T3 Code of `tests/central/t3.rs` answers like this one.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn an_interrupt_ends_one_turn_and_a_stop_holds_what_waits() {
    each_binary(|bin| async move {
        // Each with a bot of its own, which runs one thread at a time.
        tokio::join!(ends_a_turn(&bin, false), ends_a_turn(&bin, true));
    })
    .await;
}

/// `stops`: with `thread.stop`, and else with `run.interrupt`.
async fn ends_a_turn(bin: &Binary, stops: bool) {
    let mut talk = Talk::new(bin).await;
    talk.start_node().await;
    let (_, _, steps) = in_two("never");
    for at in [talk.lab.dir().join("outside"), talk.bot.state("")] {
        write(&at.join("long.play"), &(steps.join("\n") + "\n"), 0o600);
    }
    let thread = talk.other_thread().await;
    talk.other_says(&thread, "one", talk.on_own()).await;
    talk.until_run(&thread, 0, "completed").await;

    // A message moves the thread to the instance it names, when its turn begins.
    talk.other_says(&thread, "lab-play:long", on_outside())
        .await;
    let foreign = talk.until_run(&thread, 1, "running").await;
    assert_eq!(talk.selection(&thread).await, outside());
    talk.other_says(&thread, "waits", talk.on_own()).await;
    let waits = talk.until_run(&thread, 2, "queued").await;
    assert_eq!(talk.selection(&thread).await, outside());

    let why = talk.interrupt(&thread, &waits).await.expect_err("it waits");
    assert!(why.contains("is not interruptible."), "{why}");
    if stops {
        let stop = json!({ "type": "thread.stop", "threadId": thread });
        talk.other(stop).await.expect("stopped");
        talk.until_run(&thread, 1, "interrupted").await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        let raw = talk.raw_thread(&thread).await;
        assert_eq!(raw["runs"][2]["status"], "queued");
        assert_eq!(raw["runs"][2]["queueHeld"], true);
        talk.other_says(&thread, "and now?", talk.on_own()).await;
        talk.until_run(&thread, 3, "completed").await;
    } else {
        talk.interrupt(&thread, &foreign).await.expect("ended");
        talk.until_run(&thread, 1, "interrupted").await;
    }
    talk.until_run(&thread, 2, "completed").await;
    assert_eq!(talk.selection(&thread).await, talk.own());

    // The same while a turn of the bot's own runs and one for the other instance waits.
    let raw = talk.raw_thread(&thread).await;
    let next = raw["runs"].as_array().expect("runs").len();
    talk.other_says(&thread, "lab-play:long", talk.on_own())
        .await;
    talk.until_run(&thread, next, "running").await;
    talk.other_says(&thread, "for another", on_outside()).await;
    let waits = talk.until_run(&thread, next + 1, "queued").await;
    assert_eq!(talk.selection(&thread).await, talk.own());
    if stops {
        let stop = json!({ "type": "thread.stop", "threadId": thread });
        talk.other(stop).await.expect("stopped");
        talk.until_run(&thread, next, "interrupted").await;
        let raw = talk.raw_thread(&thread).await;
        assert_eq!(raw["runs"][next + 1]["queueHeld"], true);
    } else {
        for ended in [&foreign, &waits] {
            let why = talk.interrupt(&thread, ended).await.expect_err("over");
            assert!(why.contains("is not interruptible."), "{why}");
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        talk.until_run(&thread, next, "running").await;
    }
    let cancel = json!({
        "type": "queued-run.cancel", "threadId": thread, "runId": waits
    });
    talk.other(cancel).await.expect("taken back");
    let raw = talk.raw_thread(&thread).await;
    assert_eq!(raw["runs"][next + 1]["status"], "cancelled");
    assert_eq!(raw["runs"][next + 1]["startedAt"], Value::Null);
    assert!(!talk.outside_heard().contains("for another"));
    talk.lab.finish().await;
}

/// What a turn left in the background is of that turn, and ends with it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn an_interrupt_ends_what_a_turn_left_in_the_background() {
    each_binary(|bin| async move {
        let mut talk = Talk::new(&bin).await;
        talk.start_node().await;
        let thread = talk.other_thread().await;
        let steps = in_the_background().join("\n") + "\n";
        write(&talk.lab.dir().join("outside/bg.play"), &steps, 0o600);
        talk.other_says(&thread, "lab-play:bg", on_outside()).await;
        let foreign = talk.until_run(&thread, 0, "completed").await;
        let back = json!({
            "type": "thread.model-selection.set", "threadId": thread,
            "modelSelection": talk.own()
        });
        talk.other(back.clone()).await.expect_err("something runs");
        talk.interrupt(&thread, &foreign).await.expect("ended");
        talk.until_taken(back).await;
        let why = talk.interrupt(&thread, &foreign).await.expect_err("over");
        assert!(why.contains("is not interruptible."), "{why}");
        talk.lab.finish().await;
    })
    .await;
}

/// What a stop held goes on behind the next message, in its order and with no `queue.resume`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_message_after_a_stop_goes_before_what_the_stop_held() {
    each_binary(|bin| async move {
        let mut talk = Talk::new(&bin).await;
        talk.start_node().await;
        let (_, _, steps) = in_two("never");
        write(
            &talk.bot.state("long.play"),
            &(steps.join("\n") + "\n"),
            0o600,
        );
        let thread = talk.other_thread().await;
        talk.other_says(&thread, "lab-play:long", talk.on_own())
            .await;
        talk.until_run(&thread, 0, "running").await;
        for words in ["two", "three"] {
            talk.other_says(&thread, words, talk.on_own()).await;
        }
        let stop = json!({ "type": "thread.stop", "threadId": thread });
        talk.other(stop).await.expect("stopped");
        talk.until_run(&thread, 0, "interrupted").await;
        let mode = json!({
            "type": "thread.runtime-mode.set", "threadId": thread,
            "runtimeMode": "approval-required"
        });
        talk.other(mode).await.expect("nothing runs");
        let raw = talk.raw_thread(&thread).await;
        for held in [1, 2] {
            assert_eq!(raw["runs"][held]["status"], "queued");
            assert_eq!(raw["runs"][held]["queueHeld"], true);
        }
        talk.other_says(&thread, "again", talk.on_own()).await;
        for run in [1, 2, 3] {
            talk.until_run(&thread, run, "completed").await;
        }
        let raw = talk.raw_thread(&thread).await;
        // T3 Code lists them in the order they began, and the new one is the fourth it made.
        let runs = raw["runs"].as_array().expect("runs");
        let began: Vec<_> = runs.iter().map(|r| r["startedAt"].as_str()).collect();
        assert!(began.is_sorted() && began[0].is_some(), "{raw:#}");
        let made = |at: usize| runs[at]["id"].as_str().expect("an id").to_owned();
        assert!(
            made(1).ends_with(":4") && made(2).ends_with(":2"),
            "{raw:#}"
        );
        talk.lab.finish().await;
    })
    .await;
}

/// The reason of a stop stands at the turn that it ended, and at no other. The connector knows by it which turn
/// it stopped for its mode, and that of somebody else says otherwise. With no turn under way it stands at the last
/// one, unless somebody ended that. The T3 Code of `tests/central/t3.rs` does the same.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn the_reason_of_a_stop_stands_at_the_turn_it_ended() {
    each_binary(|bin| async move {
        let mut talk = Talk::new(&bin).await;
        talk.start_node().await;
        let (_, _, steps) = in_two("never");
        write(
            &talk.bot.state("long.play"),
            &(steps.join("\n") + "\n"),
            0o600,
        );
        let thread = talk.other_thread().await;
        let stops = async |reason: Value| {
            let mut stop = json!({ "type": "thread.stop", "threadId": thread });
            if !reason.is_null() {
                stop["reason"] = reason;
            }
            talk.other(stop).await.expect("taken");
        };
        // The reasons at the turns, in the order of the turns.
        let reasons = async || {
            let fields = json!({ "threadId": thread, "fields": ["runs", "turnItems"] });
            let client = talk.lab.operator().await;
            let raw = client.call(RawThread(fields)).await.expect("the thread");
            let items = raw["turnItems"].as_array().expect("items");
            let of = |run: &Value| {
                let asked = |item: &&Value| {
                    item["type"] == "run_interrupt_request" && item["runId"] == run["id"]
                };
                let mut found = items
                    .iter()
                    .filter(asked)
                    .map(|item| item["message"].clone());
                let first = found.next().unwrap_or(Value::Null);
                assert_eq!(found.next(), None, "{raw:#}");
                first
            };
            let runs = raw["runs"].as_array().expect("runs");
            runs.iter().map(of).collect::<Vec<_>>()
        };
        // One that runs.
        talk.other_says(&thread, "lab-play:long", talk.on_own())
            .await;
        talk.until_run(&thread, 0, "running").await;
        stops(json!("first")).await;
        talk.until_run(&thread, 0, "interrupted").await;
        assert_eq!(reasons().await, ["first"]);
        // One whose provider got nothing yet.
        let mut early = talk.on_own();
        early["dispatchMode"] = json!({ "type": "defer_start" });
        talk.other_says(&thread, "two", early.clone()).await;
        stops(json!("second")).await;
        talk.until_run(&thread, 1, "interrupted").await;
        let raw = talk.raw_thread(&thread).await;
        assert_eq!(raw["runs"][1]["startedAt"], Value::Null);
        assert_eq!(reasons().await, ["first", "second"]);
        // One that somebody stopped, and a stop that comes late.
        talk.other_says(&thread, "three", early).await;
        stops(Value::Null).await;
        talk.until_run(&thread, 2, "interrupted").await;
        stops(json!("late")).await;
        assert_eq!(reasons().await, ["first", "second", "Stopped by user"]);
        // One that was over by itself.
        talk.other_says(&thread, "four", talk.on_own()).await;
        talk.until_run(&thread, 3, "completed").await;
        stops(json!("fourth")).await;
        assert_eq!(
            reasons().await,
            ["first", "second", "Stopped by user", "fourth"]
        );
        talk.lab.finish().await;
    })
    .await;
}

/// The bot asks first, and T3 Code has a turn of it in the other mode that is about to begin. The message is
/// answered once, in the right mode.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_message_stopped_for_its_mode_is_answered_in_the_right_one() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start(&bin).await;
        let thread = talk.thread(&mut owner).await;
        owner.write(BOT, "hello").await;
        owner.until_reads_just(BOT, &[Said::whole("ok")]).await;
        owner.until_it(BOT, BotActivity::Done).await;
        talk.clean(server.kill().await);
        let mut early = talk.on_own();
        early["dispatchMode"] = json!({ "type": "defer_start" });
        talk.other_says(&thread, "two", early).await;
        let file = talk.lab.dir().join("central/central.json");
        let mut central: Value =
            serde_json::from_slice(&std::fs::read(&file).expect("read")).expect("JSON");
        central["engine"]["asksFirst"] = json!([BOT]);
        write(&file, &central.to_string(), 0o600);

        let server = talk.server().await;
        let mut owner = Owner::open(server.addr()).await;
        let both = [Said::whole("ok"), Said::whole("ok")];
        owner.until_reads_just(BOT, &both).await;
        owner.until_it(BOT, BotActivity::Done).await;
        assert_eq!(talk.stored("two").await, 2);
        let raw = talk.raw_thread(&thread).await;
        assert_eq!(raw["thread"]["runtimeMode"], "approval-required");
        let runs = raw["runs"].as_array().expect("runs");
        let stand: Vec<_> = runs.iter().map(|run| &run["status"]).collect();
        assert_eq!(stand, ["completed", "interrupted", "completed"]);
        assert_eq!(runs[1]["startedAt"], Value::Null);
        talk.finish(server).await;
    })
    .await;
}

/// A command's id is of the thread it was first used in, also after that thread was deleted.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_command_id_is_of_the_thread_it_was_used_in() {
    each_binary(|bin| async move {
        let mut talk = Talk::new(&bin).await;
        talk.start_node().await;
        let (first, next) = (talk.other_thread().await, talk.other_thread().await);
        let sent = |thread: &ThreadId| {
            let mut command = says_in(thread, "hello", talk.on_own());
            command["messageId"] = json!("the-message");
            command["commandId"] = json!("the-command");
            command
        };
        let client = talk.lab.operator().await;
        for _ in 0..2 {
            client.call(RawCommand(sent(&first))).await.expect("taken");
        }
        talk.until_run(&first, 0, "completed").await;
        for deleted in [false, true] {
            if deleted {
                let gone = json!({ "type": "thread.delete", "threadId": first });
                talk.other(gone).await.expect("deleted");
            }
            let refused = client.call(RawCommand(sent(&next))).await;
            assert_eq!(
                why(refused.expect_err("of another thread")),
                format!(
                    "Command the-command was already handled for thread {} and cannot be replayed \
                     for {}.",
                    first.as_str(),
                    next.as_str()
                )
            );
        }
        assert_eq!(talk.raw_thread(&next).await["runs"], json!([]));
        // So the connector asks whether T3 Code had a message of a thread that is gone.
        let asks = |id: &str| {
            let nowhere = json!({ "type": "thread.metadata.update", "threadId": "foldbots-none" });
            let mut command = nowhere;
            command["commandId"] = json!(id);
            command["title"] = json!("none");
            RawCommand(command)
        };
        let had = client.call(asks("the-command")).await;
        let handled = format!("was already handled for thread {}", first.as_str());
        assert!(why(had.expect_err("it had it")).contains(&handled));
        let had = client.call(asks("another-command")).await;
        assert!(!why(had.expect_err("no such thread")).contains("handled"));
        // The id is spent, and the message goes under another.
        let mut late = sent(&next);
        late["messageId"] = json!("another-message");
        late["commandId"] = json!("another-command");
        let refused = client.call(RawCommand(late.clone())).await;
        assert!(why(refused.expect_err("spent")).contains(" was previously rejected: "));
        late["commandId"] = json!("another-command.2");
        client.call(RawCommand(late)).await.expect("taken");
        talk.until_run(&next, 0, "completed").await;
        talk.lab.finish().await;
    })
    .await;
}

/// The owner deletes the bot's thread in T3 Code, and then its project with the next one.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_bot_whose_thread_was_deleted_goes_on_in_another() {
    each_binary(|bin| async move {
        let (talk, mut server, mut owner) = Talk::start(&bin).await;
        let mut thread = talk.thread(&mut owner).await;
        let mut read = Vec::new();
        let line = "its thread in T3 Code was deleted";
        for words in ["one", "two", "three"] {
            owner.write(BOT, words).await;
            read.push(Said::whole("ok"));
            owner.until_reads_just(BOT, &read).await;
            let now = talk.thread_of(words).await;
            assert_eq!(now == thread, words == "one", "{words}");
            thread = now;
            match words {
                "one" => {
                    let gone = json!({ "type": "thread.delete", "threadId": thread });
                    talk.other(gone).await.expect("deleted");
                }
                // Not seen: it is told at the next start.
                "two" => {
                    let said = talk.clean(server.kill().await);
                    assert_eq!(said.matches(line).count(), 1, "{said}");
                    let gone = json!({
                        "type": "project.delete", "commandId": CommandId::random(),
                        "projectId": talk.bot.project, "force": true
                    });
                    let client = talk.lab.operator().await;
                    client.call(RawProject(gone)).await.expect("deleted");
                    server = talk.server().await;
                    owner = Owner::open(server.addr()).await;
                }
                _ => {}
            }
            owner
                .until_it(
                    BOT,
                    if words == "three" {
                        BotActivity::Done
                    } else {
                        BotActivity::Idle
                    },
                )
                .await;
        }
        let said = server.said();
        assert_eq!(said.matches(line).count(), 1, "{said}");
        talk.finish(server).await;
    })
    .await;
}

/// A turn that leaves a command in the background, and the one T3 Code begins when it ended, at the
/// cue `wake`.
fn in_the_background() -> Vec<String> {
    let task = |kind: &str, more: Value| {
        let mut line = json!({
            "type": "system", "subtype": kind, "task_id": "task-1", "tool_use_id": "bg",
            "session_id": "@SESSION@", "uuid": "@UUID@"
        });
        for (key, value) in more.as_object().expect("fields") {
            line[key] = value.clone();
        }
        line.to_string()
    };
    let input = json!({ "command": "sleep 60", "run_in_background": true, "description": "d" });
    vec![
        uses("bg", "Bash", &input),
        task(
            "task_started",
            json!({ "description": "d", "task_type": "local_bash" }),
        ),
        gave("bg"),
        says("b", "Begun."),
        ends(None),
        on_cue("wake"),
        task(
            "task_notification",
            json!({ "status": "completed", "output_file": "", "summary": "it ended" }),
        ),
        says("w", "Woken."),
        ends(None),
    ]
}
