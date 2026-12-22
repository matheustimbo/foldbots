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
use t3_adapter::engine::instance_for;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command as Program};

use super::confined::{Bot, MODEL, private, tool, tool_at, write};
use super::owner::{Owner, Said, Server, soon, whole};
use super::turn::stage::*;
use super::turn::{command, one_tool, questions};
use super::*;

const BOT: &str = "green";
const SCRIPT: &str = include_str!("../support/scripted_claude.sh");

struct Talk {
    lab: Lab,
    bot: Bot,
    node: Option<Child>,
    /// The token `foldbots-server` holds.
    token: String,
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
            tool_at(env!("CARGO_BIN_EXE_foldbots-server")),
            tool_at(env!("CARGO_BIN_EXE_foldbots-node")),
        ];
        let lab = Lab::start_with_programs(bin, &programs).await;
        let of_node = [
            Scope::OrchestrationRead,
            Scope::OrchestrationOperate,
            Scope::SettingsWrite,
            Scope::ProvidersManage,
        ];
        let of_server = [Scope::OrchestrationRead, Scope::OrchestrationOperate];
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

        write(&at("key"), "lab-key-not-a-credential\n", 0o600);
        let reach = json!({ "launch_budget": 0, "projects": { bot.project.as_str(): ["read"] } });
        let policy = json!({ "format": 1, "revision": 1, "bots": { BOT: reach } });
        write(&at("policy.json"), &policy.to_string(), 0o600);
        let cli = format!("#!/bin/sh\nexec '{}' \"$@\"\n", lab.bin.path.display());
        write(&at("owner/t3"), &cli, 0o700);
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
                "cli": at("owner/t3"),
                "base_dir": lab.profile(),
                "model": MODEL,
            },
        });
        write(&at("node.json"), &node.to_string(), 0o600);

        let token = lab.session_text(&of_server).await;
        write(&at("owner/central-session"), &token, 0o600);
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
            "engine": { "node": at("node.json"), "session": at("owner/central-session") },
        });
        write(&at("central/central.json"), &central.to_string(), 0o600);
        Self {
            lab,
            bot,
            node: None,
            token,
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
        let notes = self.notes("received.jsonl");
        let notes = notes
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a note"));
        notes
            .filter(|note| note["answer"].is_object())
            .map(|note| note["answer"]["response"]["response"].clone())
            .collect()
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

    async fn finish(mut self, server: Server) {
        self.clean(server.stop().await);
        let unexpected = self.notes("unexpected.log");
        assert!(unexpected.is_empty(), "the stand-in saw {unexpected}");
        assert!(!self.notes("received.jsonl").is_empty(), "it never ran");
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
/// its end or is told as cut, and the next message is answered.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_conversation_goes_on_after_the_node_service_was_killed() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        let (first, all, steps) = in_two("two");
        talk.play(&mut owner, "talk", &steps).await;
        owner.until_reads(BOT, growing_like(&first)).await;
        talk.kill_node().await;
        talk.cue("two");
        let read = owner
            .until_reads(BOT, |read| read[0].state != MessageState::Writing)
            .await;
        println!(
            "the turn whose node service was killed: {:?}",
            read[0].state
        );
        assert_eq!(read, [Said::whole(&all)]);
        talk.start_node().await;
        let answer = [says("n", "Still here."), ends(None)];
        talk.play(&mut owner, "again", &answer).await;
        owner
            .until_reads(BOT, |read| whole(read).ends_with("Still here."))
            .await;
        talk.finish(server).await;
    })
    .await;
}

/// Before the node service registered the bot, T3 Code gets nothing of what the owner writes.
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
        server.says("its provider instance is not registered").await;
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

/// What a bot in full access can still ask is refused, with word of it where one can be given, and
/// its turn goes on.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn every_request_of_a_bot_is_refused_and_it_goes_on() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start(&bin).await;
        let rule = json!({ "decision_reason": "a rule of the owner" });
        let mut steps = Vec::new();
        for one in [
            one_tool("tool", "Bash", &command("printf lab"), rule),
            one_tool("ask", "AskUserQuestion", &questions(), json!({})),
            vec![asks_as_app("app"), waits(), ends(None)],
        ] {
            steps.extend(one);
            steps.pop();
        }
        steps.extend([says("n", "I went on without."), ends(None)]);
        talk.play(&mut owner, "asks", &steps).await;
        owner
            .until_reads_just(BOT, &[Said::whole("I went on without.")])
            .await;
        owner.until_it(BOT, BotActivity::Done).await;
        let [tool, ask, app] = &talk.answers()[..] else {
            panic!("not three answers");
        };
        assert_eq!(tool["behavior"], "deny");
        let why = tool["message"].as_str().unwrap_or_default();
        assert!(why.contains("take it as a no"), "the bot was not told why");
        for question in ["Which color?", "Which sizes?"] {
            let answer = ask["updatedInput"]["answers"][question].as_str();
            assert!(answer.unwrap_or_default().contains("take it as a no"));
        }
        assert_eq!(app["action"], "decline");
        let said = server.said();
        assert_eq!(said.matches("it asked its owner something").count(), 3);
        talk.finish(server).await;
    })
    .await;
}
