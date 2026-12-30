//! The two real services joined, over the stand-in T3 Code: `foldbots-server` asks `foldbots-node` for
//! bots at the node's own socket, and the connector runs them. Nothing here confines: the tools of the
//! bots are `/usr/bin/true`. The contract suite has the same path with a real T3 Code and a real jail.
//!
//! [`Between`] stands on the way from one service to the other, so that a test stops either at a step it
//! names and not by chance. It adds nothing and hides nothing: a line goes on as it came.

use std::collections::BTreeSet;
use std::process::Stdio;
use std::sync::Mutex;

use central::engine::AppBot;
use client_contract::{
    Ability, Acts, Command, CommandEnvelope, CommandRejection, ComputerState, FolderPath,
    FolderProblem, List, MakeBot, MakeSpace, Publishes, ReadFolders, RemoveSpace, Reply, SpaceMade,
    Strength,
};
use owner::client::{envelope, open};
use owner::making::{asks_for, fresh, made, there, until_reachable};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::watch;

use super::*;

const FAST: &str = "model-fast";
const STRONG: &str = "model-strong";

// ---------- what stands between the two ----------

/// Where a question is stopped.
#[derive(Clone, Copy, Debug, PartialEq)]
enum When {
    /// The node did not hear it.
    Before,
    /// The node did it, and the central service did not hear so.
    After,
}

#[derive(Default)]
struct Way {
    hold: Option<(&'static str, When)>,
    /// Every question that came, in order, with what the node answered.
    asked: Vec<(Value, Option<Value>)>,
}

struct Between {
    way: Arc<Mutex<Way>>,
    /// The question that is stopped.
    held: watch::Sender<Option<Value>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Between {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Between {
    /// Takes the central service's lines at `seen`, and hands them on to the node at `real`.
    fn new(seen: &Path, real: PathBuf) -> Self {
        let listener = UnixListener::bind(seen).expect("bound");
        let (way, held) = (
            Arc::new(Mutex::new(Way::default())),
            watch::Sender::new(None),
        );
        let (shared, tell) = (way.clone(), held.clone());
        let task = tokio::spawn(async move {
            let mut open = tokio::task::JoinSet::new();
            while let Ok((stream, _)) = listener.accept().await {
                open.spawn(hand_on(stream, real.clone(), shared.clone(), tell.clone()));
            }
        });
        Self { way, held, task }
    }

    fn way(&self) -> std::sync::MutexGuard<'_, Way> {
        self.way.lock().expect("not poisoned")
    }

    /// Stops the next question of this kind. It goes on only when one of the two ends goes.
    fn hold(&self, kind: &'static str, when: When) {
        self.held.send_replace(None);
        self.way().hold = Some((kind, when));
    }

    async fn held(&self) -> Value {
        let mut held = self.held.subscribe();
        let question = owner::soon(held.wait_for(Option::is_some)).await;
        question.expect("it stands").clone().expect("a question")
    }

    fn asked(&self) -> Vec<Value> {
        let way = self.way();
        way.asked.iter().map(|(asked, _)| asked.clone()).collect()
    }

    fn kinds(&self) -> Vec<String> {
        let kind = |asked: Value| asked["ask"].as_str().expect("a kind").to_owned();
        self.asked().into_iter().map(kind).collect()
    }
}

async fn hand_on(
    from: UnixStream,
    real: PathBuf,
    way: Arc<Mutex<Way>>,
    held: watch::Sender<Option<Value>>,
) {
    let Ok(to) = UnixStream::connect(real).await else {
        return;
    };
    let (from, mut back) = from.into_split();
    let (answers, mut on) = to.into_split();
    let (mut from, mut answers) = (BufReader::new(from), BufReader::new(answers));
    loop {
        let mut question = Vec::new();
        tokio::select! {
            read = from.read_until(b'\n', &mut question) => if !matches!(read, Ok(1..)) { return },
            // The node says nothing by itself: it went.
            _ = answers.fill_buf() => return,
        }
        let asked: Value = serde_json::from_slice(&question).expect("json");
        let (at, stops) = {
            let mut way = way.lock().expect("not poisoned");
            way.asked.push((asked.clone(), None));
            let stops = way.hold.take_if(|hold| asked["ask"] == hold.0);
            (way.asked.len() - 1, stops.map(|hold| hold.1))
        };
        let mut answer = Vec::new();
        if stops != Some(When::Before) {
            if on.write_all(&question).await.is_err() {
                return;
            }
            if !matches!(answers.read_until(b'\n', &mut answer).await, Ok(1..)) {
                return;
            }
            let said = serde_json::from_slice(&answer).expect("json");
            way.lock().expect("not poisoned").asked[at].1 = Some(said);
        }
        if stops.is_some() {
            held.send_replace(Some(asked));
            let mut more = [0];
            tokio::select! {
                _ = from.read(&mut more) => {}
                _ = answers.fill_buf() => {}
            }
            return;
        }
        if back.write_all(&answer).await.is_err() {
            return;
        }
    }
}

// ---------- the two services ----------

/// A running `foldbots-node`, and what it said.
pub struct NodeRuns {
    child: tokio::process::Child,
    said: Arc<Mutex<String>>,
}

impl NodeRuns {
    pub async fn kill(mut self) -> String {
        self.child.kill().await.expect("killed");
        self.said.lock().expect("not poisoned").clone()
    }
}

/// The two services' files, for the bots of [`Lab`] and any made from the app, in a made-up home.
pub struct Two {
    pub lab: Lab,
    between: Between,
}

impl Two {
    pub async fn new() -> Self {
        let mut lab = Lab::new().await;
        // The node registers its bots by itself, and has its own gate.
        lab.gate = None;
        lab.t3.state().instances.clear();
        for folder in [
            "home",
            "home/fb",
            "home/seen",
            "home/seen/node",
            "home/Projetos",
            "home/Projetos/site",
        ] {
            private(&lab.at(folder));
        }
        let policy = json!({ "format": 1, "revision": 1, "bots": {
            "lia": { "launch_budget": 0, "projects": {} },
            "teo": { "launch_budget": 0, "projects": {} }
        }});
        super::file(&lab.at("policy.json"), &policy.to_string(), 0o644);
        let mut file: Value =
            serde_json::from_slice(&std::fs::read(lab.at("node.json")).expect("read"))
                .expect("json");
        // The central service reads a copy whose socket is the one of `Between`.
        for (name, own) in [("node.json", "home/fb"), ("seen.json", "home/seen")] {
            file["app"] = json!({
                "home": lab.at(own),
                "models": { "strongest": STRONG, "fastest": FAST },
                "bot": { "provider": "claude-code", "launch": {
                    "home": lab.at("home"), "provider": "/usr/bin/true",
                    "tools": {
                        "bwrap": "/usr/bin/true", "gitfilter": "/usr/bin/true",
                        "entry": "/usr/bin/true", "git": "/usr/bin/git",
                        "fusermount": "/usr/bin/true"
                    }
                }}
            });
            super::file(&lab.at(name), &file.to_string(), 0o600);
        }
        let between = Between::new(
            &lab.at("home/seen/node/bots.sock"),
            lab.at("home/fb/node/bots.sock"),
        );
        let two = Self { lab, between };
        two.central(json!({}));
        two
    }

    /// Writes the central service's file, with `over` over what every test has there.
    fn central(&self, over: Value) {
        let at = |path| self.lab.at(path);
        let mut all = json!({
            "engine": { "node": at("seen.json") }
        });
        for (field, value) in over.as_object().expect("fields") {
            all[field] = value.clone();
        }
        self.lab.config(all);
    }

    /// Starts the node service, and waits until it answers.
    pub async fn node(&self) -> NodeRuns {
        let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_foldbots-node"))
            .arg(self.lab.at("node.json"))
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .expect("it starts");
        let said = Arc::new(Mutex::new(String::new()));
        let (heard, mut err) = (said.clone(), child.stderr.take().expect("piped"));
        tokio::spawn(async move {
            let mut some = vec![0; 4096];
            while let Ok(read @ 1..) = err.read(&mut some).await {
                let text = String::from_utf8_lossy(&some[..read]);
                heard.lock().expect("not poisoned").push_str(&text);
            }
        });
        let ready = async {
            while self.tries(json!({ "ask": "list" })).await.is_none() {
                let ended = child.try_wait().expect("asked");
                assert!(
                    ended.is_none(),
                    "the node ended: {}",
                    said.lock().expect("not poisoned")
                );
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        owner::soon(ready).await;
        NodeRuns { child, said }
    }

    /// Asks the node itself, on no way of the central service's.
    async fn tries(&self, question: Value) -> Option<Value> {
        let socket = self.lab.at("home/fb/node/bots.sock");
        let mut line = BufReader::new(UnixStream::connect(socket).await.ok()?);
        let question = format!("{question}\n");
        line.get_mut().write_all(question.as_bytes()).await.ok()?;
        let mut answer = String::new();
        line.read_line(&mut answer).await.ok()?;
        serde_json::from_str(&answer).ok()
    }

    async fn asks(&self, question: Value) -> Value {
        owner::soon(self.tries(question)).await.expect("an answer")
    }

    /// Has the node itself do `what` to `bot`.
    async fn does(&self, what: &str, bot: &str) -> Value {
        let mut question = json!({ "ask": what, "bot": bot, "generation": 1 });
        if what == "make" {
            question["folder"] = json!({ "kind": "fresh", "name": "convites" });
            question["publishes"] = json!("asksToSend");
        }
        if what == "change" {
            question["publishes"] = json!("asksAlways");
        }
        self.asks(question).await
    }

    /// The bots from the app that the node has, with the state of each.
    async fn has(&self) -> Vec<(String, String)> {
        let answer = self.asks(json!({ "ask": "list" })).await;
        let bots = answer["bots"].as_array().expect("a list").iter();
        let word = |value: &Value| value.as_str().unwrap_or("unreadable").to_owned();
        bots.map(|bot| (word(&bot["bot"]), word(&bot["recorded"]["state"])))
            .collect()
    }

    pub async fn until_has(&self, bots: &[(&str, &str)]) {
        let within = tokio::time::Instant::now() + owner::HANG;
        loop {
            let has = self.has().await;
            let same =
                |(has, is): (&(String, String), &(&str, &str))| has.0 == is.0 && has.1 == is.1;
            if has.len() == bots.len() && has.iter().zip(bots).all(same) {
                return;
            }
            let late = tokio::time::Instant::now() > within;
            assert!(
                !late,
                "the node has {has:?}, not {bots:?}: {:?}",
                self.between.kinds()
            );
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }

    /// Waits until the central service wrote that each wish is over. It holds its store alone, so a copy is read.
    async fn no_wish_is_left(&self) {
        let copy = tempfile::tempdir().expect("a folder");
        let left = || -> Option<i64> {
            for name in ["central.db", "central.db-wal"] {
                let store = self.lab.at("central/store").join(name);
                std::fs::copy(store, copy.path().join(name)).ok()?;
            }
            // The index of the log is made again from the log.
            std::fs::remove_file(copy.path().join("central.db-shm")).ok();
            let store = rusqlite::Connection::open(copy.path().join("central.db")).ok()?;
            let count = "SELECT count(*) FROM wishes";
            store.query_row(count, [], |r| r.get(0)).ok()
        };
        owner::soon(async {
            while left() != Some(0) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
    }

    /// The names in the folder of the home where new folders go.
    fn folders(&self) -> BTreeSet<String> {
        let entries = std::fs::read_dir(self.lab.at("home/FoldBots"));
        let names = entries.into_iter().flatten();
        names
            .map(|entry| {
                entry
                    .expect("read")
                    .file_name()
                    .into_string()
                    .expect("a name")
            })
            .collect()
    }

    /// The owner writes to `bot`, and it answers through T3 Code.
    pub async fn talks(&self, owner: &mut Owner, bot: &str, words: &str) {
        owner.write(bot, words).await;
        let text = format!("to {words}");
        self.lab.t3.answers(&instance(bot), words, &text).await;
        let like = |read: &[Said]| read.last() == Some(&Said::whole(&text));
        owner.until_reads(bot, like).await;
    }
}

/// A line of the central service's terminal about `bot`.
fn told_of(bot: &str, what: &str) -> String {
    format!("foldbots-central: bot {bot:?}: {what}")
}

// ---------- a bot is made and works ----------

#[tokio::test]
async fn a_bot_made_from_the_app_answers_its_first_message_beside_those_of_the_files() {
    let two = Two::new().await;
    let node = two.node().await;
    let server = two.lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    two.talks(&mut owner, "lia", "before").await;
    until_reachable(&mut owner).await;
    let abilities = owner.client.state().await.abilities;
    let all = vec![
        Ability::MakeBots,
        Ability::ExistingFolders,
        Ability::EditBots,
        Ability::PauseBots,
        Ability::RemoveBots,
        Ability::AsksFirst,
        Ability::ChangeFolder,
        Ability::Channels,
        Ability::Spaces,
        Ability::Tasks,
        Ability::Attachments,
    ];
    assert_eq!(abilities, Some(owner::list(all)));

    let make = asks_for(&mut owner.client, "Pipa", fresh("Convites da festa")).await;
    let reply = owner.client.ask(Command::MakeBot(make)).await;
    let pipa = made(&reply);
    assert_eq!(pipa.folder.0, "FoldBots/convites-da-festa");
    let pipa = pipa.bot_id.0.as_str();
    two.talks(&mut owner, pipa, "first").await;

    // What the connector says of it is what the node made: nothing else tells the two apart.
    let threads = two.lab.t3.threads_on(&instance(pipa));
    let [(_, thread)] = &threads[..] else {
        panic!("not one thread: {threads:?}");
    };
    let own = json!({ "instanceId": instance(pipa), "model": FAST });
    assert_eq!(thread["modelSelection"], own);
    assert_eq!(thread["runtimeMode"], "full-access");
    assert_eq!(thread["title"], "Pipa");
    let record = two.lab.at(&format!("home/fb/node/bots/{pipa}.json"));
    let record: Value =
        serde_json::from_slice(&std::fs::read(record).expect("read")).expect("json");
    let projects = two.lab.t3.done("project.create");
    let project = projects
        .iter()
        .find(|p| p["projectId"] == thread["projectId"]);
    let project = project.expect("a project of its own");
    assert_eq!(project["workspaceRoot"], record["now"]["folder"]);
    let mut own = two.lab.registered(pipa);
    own["displayName"] = json!("FoldBots, só para o bot: Pipa");
    assert_eq!(two.lab.t3.state().instances[&instance(pipa)], own);

    // The node was told what is forbidden before anything else, and nothing was asked but this.
    assert_eq!(two.between.kinds(), ["forbid", "list", "make", "keep"]);
    two.until_has(&[(pipa, "kept")]).await;
    two.talks(&mut owner, "lia", "after").await;
    assert_eq!(two.lab.t3.threads_on(&instance("lia")).len(), 1);
    assert_eq!(owner.does("teo").await, BotActivity::Idle);
    clean(server.stop().await);
    clean(node.kill().await);
}

/// Neither the node nor T3 Code hears of a space. The bot works all the same, and stays in it.
#[tokio::test]
async fn a_bot_made_in_another_space_works_there_and_still_does_after_a_restart() {
    let two = Two::new().await;
    let _node = two.node().await;
    let server = two.lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    until_reachable(&mut owner).await;
    let name = owner::text("Trabalho");
    let made_space = Command::MakeSpace(MakeSpace { name });
    let Reply::SpaceMade(SpaceMade { space_id }) = owner.client.ask(made_space).await else {
        panic!("no space");
    };
    let make = MakeBot {
        space_id: space_id.clone(),
        ..asks_for(&mut owner.client, "Pipa", fresh("convites")).await
    };
    let reply = owner.client.ask(Command::MakeBot(make)).await;
    let pipa = made(&reply).bot_id.0.as_str();
    two.talks(&mut owner, pipa, "first").await;
    two.until_has(&[(pipa, "kept")]).await;
    clean(server.stop().await);

    let server = two.lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    until_reachable(&mut owner).await;
    two.talks(&mut owner, pipa, "second").await;
    let state = owner.client.state().await;
    let its = |bot: &str| {
        let bot = state.bots.iter().find(|b| b.bot_id.0 == bot);
        bot.expect("there").space_id.clone().expect("a space")
    };
    assert_eq!(its(pipa), space_id);
    assert_eq!(
        its("lia"),
        state.spaces.as_ref().expect("a list")[0].space_id
    );
    let remove = Command::RemoveSpace(RemoveSpace { space_id });
    let refused = owner.client.ask(remove).await;
    assert!(
        matches!(&refused, Reply::CommandRejected(r) if r.reason == CommandRejection::SpaceNotEmpty),
        "{refused:?}"
    );
    clean(server.stop().await);
}

/// The choices of the owner that the node has nothing to do with, for a bot in a folder that exists.
#[tokio::test]
async fn a_bot_that_asks_first_and_is_the_strongest_is_run_so() {
    let two = Two::new().await;
    let _node = two.node().await;
    let server = two.lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    until_reachable(&mut owner).await;
    let make = MakeBot {
        acts: Acts::AsksFirst,
        strength: Strength::Strongest,
        ..asks_for(&mut owner.client, "Pipa", there("Projetos/site")).await
    };
    let reply = owner.client.ask(Command::MakeBot(make)).await;
    let pipa = made(&reply).bot_id.0.as_str();
    two.talks(&mut owner, pipa, "first").await;
    let (_, thread) = &two.lab.t3.threads_on(&instance(pipa))[0];
    assert_eq!(thread["modelSelection"]["model"], STRONG);
    assert_eq!(thread["runtimeMode"], "approval-required");
    let project = &two.lab.t3.done("project.create")[0];
    assert_eq!(
        project["workspaceRoot"],
        json!(two.lab.at("home/Projetos/site"))
    );
    clean(server.stop().await);
}

/// T3 Code fails for a moment while the node starts the bot, so the node cannot say either that T3 Code has
/// nothing of it. The bot is made once T3 Code answers again, and the owner hears of nothing else.
#[tokio::test]
async fn a_bot_is_made_after_all_when_t3_code_failed_for_a_moment() {
    let two = Two::new().await;
    let _node = two.node().await;
    let server = two.lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    until_reachable(&mut owner).await;
    let make = asks_for(&mut owner.client, "Pipa", fresh("convites")).await;
    let command = envelope(Command::MakeBot(make));
    two.lab.t3.state().no_settings = true;
    owner.client.send(&command).await;
    let first = owner::soon(async {
        loop {
            let answered =
                two.between.way().asked.iter().find_map(|(asked, said)| {
                    (asked["ask"] == "make").then(|| said.clone()).flatten()
                });
            if let Some(answer) = answered {
                return answer;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    assert_eq!(first["why"]["no"], "unfinished", "{first}");
    two.lab.t3.state().no_settings = false;
    let reply = owner.client.reply_to(&command.command_id).await;
    let pipa = made(&reply).bot_id.0.as_str();
    two.until_has(&[(pipa, "kept")]).await;
    assert_eq!(two.folders(), BTreeSet::from(["convites".to_owned()]));
    two.talks(&mut owner, pipa, "first").await;
    clean(server.stop().await);
}

// ---------- kills ----------

#[derive(Clone, Copy, Debug)]
enum Killed {
    Node,
    Central,
    /// Both, and the one named comes back first.
    BothNodeFirst,
    BothCentralFirst,
}

/// Each service is killed at each of the four steps of making a bot, alone and with the other. One bot is
/// there at the end, in one folder, and the command has one answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_kill_of_either_service_at_any_step_leaves_one_bot_and_one_answer() {
    let room = Arc::new(tokio::sync::Semaphore::new(4));
    let mut cases = tokio::task::JoinSet::new();
    for at in [
        ("make", When::Before),
        ("make", When::After),
        ("keep", When::Before),
        ("keep", When::After),
    ] {
        for killed in [
            Killed::Node,
            Killed::Central,
            Killed::BothNodeFirst,
            Killed::BothCentralFirst,
        ] {
            let room = room.clone();
            cases.spawn(async move {
                let _room = room.acquire().await.expect("open");
                let what = format!("{at:?} {killed:?}");
                let case = tokio::spawn(killed_at(at, killed));
                case.await.unwrap_or_else(|e| panic!("{what}: {e}"));
            });
        }
    }
    let mut ran = 0;
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
        ran += 1;
    }
    assert_eq!(ran, 16);
}

async fn killed_at((kind, when): (&'static str, When), killed: Killed) {
    let two = Two::new().await;
    let mut node = two.node().await;
    let mut server = two.lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    until_reachable(&mut owner).await;
    let make = asks_for(&mut owner.client, "Pipa", fresh("convites")).await;
    let command = envelope(Command::MakeBot(make));
    two.between.hold(kind, when);
    owner.client.send(&command).await;
    let question = two.between.held().await;
    let pipa = question["bot"].as_str().expect("a bot").to_owned();
    // The third step is behind it: the owner was told.
    let mut told = None;
    if kind == "keep" {
        told = Some(owner.client.reply_to(&command.command_id).await);
    }
    match killed {
        Killed::Node => {
            node.kill().await;
            node = two.node().await;
        }
        Killed::Central => {
            server.kill().await;
            server = two.lab.server().await;
        }
        Killed::BothNodeFirst => {
            node.kill().await;
            server.kill().await;
            node = two.node().await;
            server = two.lab.server().await;
        }
        Killed::BothCentralFirst => {
            server.kill().await;
            node.kill().await;
            server = two.lab.server().await;
            node = two.node().await;
        }
    }
    let same = matches!(killed, Killed::Node);
    if !same {
        owner = Owner::open(server.addr()).await;
    }
    if told.is_none() && same {
        told = Some(owner.client.reply_to(&command.command_id).await);
    }
    for _ in 0..2 {
        let again = owner.client.ask_with(&command).await;
        assert_eq!(made(&again).bot_id.0, pipa);
        assert_eq!(told.get_or_insert(again.clone()), &again);
    }
    two.until_has(&[(&pipa, "kept")]).await;
    assert_eq!(two.folders(), BTreeSet::from(["convites".to_owned()]));
    let state = owner.client.state().await;
    let bots: Vec<_> = state.bots.iter().map(|bot| bot.bot_id.0.as_str()).collect();
    assert_eq!(bots, ["lia", "teo", &pipa]);
    two.talks(&mut owner, &pipa, "first").await;
    two.talks(&mut owner, "lia", "and you").await;
    clean(server.stop().await);
    clean(node.kill().await);
}

/// The node forgets what is forbidden when it stops, and is told again before it makes any bot.
#[tokio::test]
async fn a_node_started_again_is_told_what_is_forbidden_before_it_makes_a_bot() {
    let two = Two::new().await;
    let node = two.node().await;
    let server = two.lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    until_reachable(&mut owner).await;
    node.kill().await;
    owner::soon(async {
        while owner.client.state().await.computer != Some(ComputerState::Unreachable) {
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await;
    let make = asks_for(&mut owner.client, "Pipa", fresh("convites")).await;
    let command = envelope(Command::MakeBot(make));
    owner.client.send(&command).await;
    let before = two.between.asked().len();
    let _node = two.node().await;
    made(&owner.client.reply_to(&command.command_id).await);
    let asked = two.between.asked().split_off(before);
    let forbid = asked.iter().find(|asked| asked["ask"] == "forbid");
    assert_eq!(asked[0], *forbid.expect("it was told"));
    let mut own: Vec<PathBuf> = [
        "central/store",
        "central/store/central.db",
        "central/central.json",
    ]
    .map(|own| two.lab.at(own))
    .into();
    let program = Path::new(env!("CARGO_BIN_EXE_foldbots-server"));
    let program = program.canonicalize().expect("a program");
    own.push(program.parent().expect("its folder").to_owned());
    own.sort();
    let mut told: Vec<PathBuf> =
        serde_json::from_value(asked[0]["places"].clone()).expect("places");
    told.sort();
    assert_eq!(told, own);
    // Nothing is asked twice of what was answered: one `forbid` is done for each start of the node. One more
    // may have no answer, because the socket of a node that was killed still takes a connection for a moment.
    let done = |way: &Way| {
        let done = way.asked.iter().filter(|(asked, said)| {
            asked["ask"] == "forbid" && said.as_ref().is_some_and(|said| said["answer"] == "done")
        });
        done.count()
    };
    assert_eq!(done(&two.between.way()), 2);
    clean(server.stop().await);
}

// ---------- what is the central service's own ----------

impl Two {
    /// Two folders of the owner's that a bot could have: the one the test puts something of the central
    /// service's in, and one beside it.
    fn folder_of_its_own(&self) -> PathBuf {
        for folder in ["home/Projetos/dela", "home/Projetos/dela/in"] {
            private(&self.lab.at(folder));
        }
        self.lab.at("home/Projetos/dela")
    }

    /// `server` lets no bot into `Projetos/dela`, and lets one into the folder beside it.
    async fn keeps_bots_out(&self, server: Server) {
        let mut owner = Owner::open(server.addr()).await;
        until_reachable(&mut owner).await;
        let make = asks_for(&mut owner.client, "Pipa", there("Projetos/dela")).await;
        match owner.client.ask(Command::MakeBot(make)).await {
            Reply::CommandRejected(no) => {
                assert_eq!(no.reason, CommandRejection::FolderRefused);
                assert_eq!(no.folder_problem, Some(FolderProblem::NotAllowed));
            }
            other => panic!("a bot is there: {other:?}"),
        }
        let make = asks_for(&mut owner.client, "Teca", there("Projetos/site")).await;
        made(&owner.client.ask(Command::MakeBot(make)).await);
        clean(server.stop().await);
    }
}

/// A bot beside the link could have it lead to a store of its own by the next start, and with it choose
/// which devices are in.
#[tokio::test]
async fn no_bot_gets_the_folder_of_a_link_on_the_way_to_the_store() {
    let two = Two::new().await;
    let link = two.folder_of_its_own().join("dados");
    std::os::unix::fs::symlink(two.lab.at("central/store"), &link).expect("linked");
    two.central(json!({ "store": link.join("central.db") }));
    let _node = two.node().await;
    two.keeps_bots_out(two.lab.server().await).await;
}

#[tokio::test]
async fn no_bot_gets_the_folder_of_a_link_on_the_way_to_the_configuration() {
    let two = Two::new().await;
    let link = two.folder_of_its_own().join("conf");
    std::os::unix::fs::symlink(two.lab.at("central"), &link).expect("linked");
    let _node = two.node().await;
    let server = Server::start(&link.join("central.json")).await;
    two.keeps_bots_out(server).await;
}

#[tokio::test]
async fn no_bot_gets_the_folder_of_the_page() {
    let two = Two::new().await;
    let web = two.folder_of_its_own().join("in");
    super::file(&web.join("index.html"), "<p>", 0o644);
    two.central(json!({ "web": web }));
    let _node = two.node().await;
    two.keeps_bots_out(two.lab.server().await).await;
}

/// Who writes there asks the updater for another version in the owner's place.
#[tokio::test]
async fn no_bot_gets_the_folder_of_the_update_files() {
    let two = Two::new().await;
    let folder = two.folder_of_its_own().join("in");
    two.central(json!({ "update": { "folder": folder } }));
    let _node = two.node().await;
    two.keeps_bots_out(two.lab.server().await).await;
}

#[tokio::test]
async fn no_bot_gets_the_folder_of_the_central_services_program() {
    let two = Two::new().await;
    let program = two.folder_of_its_own().join("in/foldbots-server");
    std::fs::copy(env!("CARGO_BIN_EXE_foldbots-server"), &program).expect("copied");
    let _node = two.node().await;
    let config = two.lab.at("central/central.json");
    two.keeps_bots_out(Server::start_as(&program, &config).await)
        .await;
}

// ---------- the meeting ----------

/// What the test does to the node's bot behind the central service's back.
type Behind = &'static [&'static str];

/// The rows of the table for a bot of the space. Its making is behind it.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_of_the_space_is_kept_whatever_the_node_has_it_as() {
    let rows: [(Behind, &[&str], Option<&str>); 4] = [
        (&[], &[], None),
        (&["change"], &["keep"], None),
        (&["stop"], &["takeBack"], None),
        (
            &["stop", "forget"],
            &[],
            Some("the computer does not have it"),
        ),
    ];
    let mut cases = tokio::task::JoinSet::new();
    for (behind, asked, line) in rows {
        cases.spawn(async move {
            let two = Two::new().await;
            let _node = two.node().await;
            let server = two.lab.server().await;
            let mut owner = Owner::open(server.addr()).await;
            until_reachable(&mut owner).await;
            let make = asks_for(&mut owner.client, "Pipa", fresh("convites")).await;
            let reply = owner.client.ask(Command::MakeBot(make)).await;
            let pipa = made(&reply).bot_id.0.clone();
            two.until_has(&[(&pipa, "kept")]).await;
            server.kill().await;
            for what in behind {
                let answer = two.does(what, &pipa).await;
                assert_ne!(answer["answer"], "no", "{what}: {answer}");
            }
            let before = two.between.asked().len();
            let server = two.lab.server().await;
            let mut owner = Owner::open(server.addr()).await;
            until_reachable(&mut owner).await;
            match line {
                None => two.until_has(&[(&pipa, "kept")]).await,
                Some(line) => server.says(&told_of(&pipa, line)).await,
            }
            if line.is_none() {
                two.talks(&mut owner, &pipa, "first").await;
            }
            let kinds = two.between.kinds().split_off(before);
            assert_eq!(kinds, [&["forbid", "list"], asked].concat(), "{behind:?}");
            assert_eq!(owner.client.state().await.bots.len(), 3);
            clean(server.stop().await);
        });
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

/// The rows for what the node has and the space does not: only what was never kept is undone.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_the_space_does_not_have_is_undone_or_stopped_and_never_deleted() {
    let rows: [(Behind, &[&str], Option<&str>); 4] = [
        (&["make"], &["takeBack"], None),
        (&["make", "keep"], &["stop"], Some("leaving")),
        (&["make", "keep", "stop"], &["stop"], Some("leaving")),
        (
            &["make", "keep", "change"],
            &["keep", "stop"],
            Some("leaving"),
        ),
    ];
    let mut cases = tokio::task::JoinSet::new();
    for (behind, asked, left) in rows {
        cases.spawn(async move {
            let two = Two::new().await;
            let _node = two.node().await;
            two.asks(json!({ "ask": "forbid", "places": [] })).await;
            for what in behind {
                let answer = two.does(what, "stray").await;
                assert_ne!(answer["answer"], "no", "{what}: {answer}");
            }
            let server = two.lab.server().await;
            match left {
                None => two.until_has(&[]).await,
                Some(state) => {
                    let line = "the computer has it and the space does not";
                    server.says(&told_of("stray", line)).await;
                    two.until_has(&[("stray", state)]).await;
                }
            }
            assert_eq!(two.folders().contains("convites"), left.is_some());
            let kinds = two.between.kinds();
            assert_eq!(kinds, [&["forbid", "list"], asked].concat(), "{behind:?}");
            clean(server.stop().await);
        });
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

/// The node says that it did not finish, which is no refusal: it is asked again until the bot is gone, with
/// no other meeting.
#[tokio::test]
async fn what_the_node_could_not_undo_yet_is_asked_again_until_it_is_gone() {
    let two = Two::new().await;
    let _node = two.node().await;
    two.asks(json!({ "ask": "forbid", "places": [] })).await;
    assert_eq!(two.does("make", "stray").await["answer"], "placed");
    // The launcher holds this for as long as a session of the bot runs.
    let own = two.lab.at("home/fb/bots/stray/g1/private");
    let session = std::fs::File::create(launch::settings::Private::at(&own).lock()).expect("made");
    session.lock().expect("held");
    let server = two.lab.server().await;
    let asked = || {
        let kinds = two.between.kinds();
        kinds.iter().filter(|kind| *kind == "takeBack").count()
    };
    owner::soon(async {
        while asked() < 2 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    two.until_has(&[("stray", "undoing")]).await;
    assert!(
        two.folders().contains("convites"),
        "it has its folder until it is gone"
    );
    drop(session);
    two.until_has(&[]).await;
    assert_eq!(two.folders(), BTreeSet::new());
    let said = clean(server.stop().await);
    assert!(!said.contains("refuses"), "{said}");
}

// ---------- the wish ----------

/// The rows for a wish with no result, when the node has the bot in a way the wish did not ask for. The
/// command is refused for good, and the bot of the node is stopped or undone, never taken for this one.
#[tokio::test(flavor = "multi_thread")]
async fn a_wish_whose_bot_the_node_has_otherwise_ends_and_invents_nothing() {
    let rows: [(Behind, CommandRejection, &str); 3] = [
        (
            &["make", "keep"],
            CommandRejection::FolderRefused,
            "leaving",
        ),
        (
            &["make", "keep", "change"],
            CommandRejection::ComputerUnreachable,
            "leaving",
        ),
        (
            &["make", "keep", "stop"],
            CommandRejection::ComputerUnreachable,
            "leaving",
        ),
    ];
    let mut cases = tokio::task::JoinSet::new();
    for (behind, reason, left) in rows {
        cases.spawn(async move {
            let two = Two::new().await;
            let _node = two.node().await;
            let server = two.lab.server().await;
            let mut owner = Owner::open(server.addr()).await;
            until_reachable(&mut owner).await;
            // Asked for with another rule than the one the node's bot has.
            let make = MakeBot {
                publishes: Publishes::AsksAlways,
                ..asks_for(&mut owner.client, "Pipa", fresh("convites")).await
            };
            let command = envelope(Command::MakeBot(make));
            two.between.hold("make", When::Before);
            owner.client.send(&command).await;
            let pipa = two.between.held().await["bot"]
                .as_str()
                .expect("a bot")
                .to_owned();
            server.kill().await;
            for what in behind {
                let answer = two.does(what, &pipa).await;
                assert_ne!(answer["answer"], "no", "{what}: {answer}");
            }
            let server = two.lab.server().await;
            let mut owner = Owner::open(server.addr()).await;
            for _ in 0..2 {
                match owner.client.ask_with(&command).await {
                    Reply::CommandRejected(no) => assert_eq!(no.reason, reason, "{behind:?}"),
                    other => panic!("{behind:?}: {other:?}"),
                }
            }
            server
                .says(&told_of(
                    &pipa,
                    "the computer has it and the space does not",
                ))
                .await;
            two.until_has(&[(&pipa, left)]).await;
            assert!(two.folders().contains("convites"));
            assert_eq!(owner.client.state().await.bots.len(), 2);
            clean(server.stop().await);
        });
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

/// The rows for a wish that was turned off, here by the owner who removed the device that asked. The
/// service that starts again undoes what was never kept, stops what was, and asks for the bot no more.
#[tokio::test(flavor = "multi_thread")]
async fn a_wish_that_is_off_is_undone_by_the_next_service_and_never_asked_again() {
    let rows: [(When, Behind, Option<&str>); 5] = [
        (When::Before, &[], None),
        (When::After, &[], None),
        (When::After, &["keep"], Some("leaving")),
        (When::After, &["keep", "change"], Some("leaving")),
        (When::After, &["keep", "stop"], Some("leaving")),
    ];
    let mut cases = tokio::task::JoinSet::new();
    for (when, behind, left) in rows {
        cases.spawn(async move {
            let two = Two::new().await;
            let _node = two.node().await;
            let server = two.lab.server().await;
            let mut owner = Owner::open(server.addr()).await;
            until_reachable(&mut owner).await;
            let control = two.lab.at("central/store/control.sock");
            let phone = device::let_in(server.addr(), &control, "phone").await;
            let mut client = phone.client(server.addr()).await;
            let make = asks_for(&mut client, "Pipa", fresh("convites")).await;
            two.between.hold("make", when);
            client.send(&envelope(Command::MakeBot(make))).await;
            let pipa = two.between.held().await["bot"]
                .as_str()
                .expect("a bot")
                .to_owned();
            device::order(&control, json!({ "order": "remove", "clientId": phone.id })).await;
            server.kill().await;
            for what in behind {
                let answer = two.does(what, &pipa).await;
                assert_ne!(answer["answer"], "no", "{what}: {answer}");
            }
            let before = two.between.asked().len();
            let server = two.lab.server().await;
            match left {
                None => {
                    owner::soon(async {
                        while !two.between.kinds()[before..].contains(&"takeBack".into()) {
                            tokio::time::sleep(Duration::from_millis(20)).await;
                        }
                    })
                    .await;
                    two.until_has(&[]).await;
                }
                Some(state) => {
                    server
                        .says(&told_of(
                            &pipa,
                            "the computer has it and the space does not",
                        ))
                        .await;
                    two.until_has(&[(&pipa, state)]).await;
                }
            }
            assert_eq!(two.folders().contains("convites"), left.is_some());
            // The node did its part a moment before the central service wrote so.
            two.no_wish_is_left().await;
            let mut owner = Owner::open(server.addr()).await;
            assert_eq!(owner.client.state().await.bots.len(), 2);
            clean(server.stop().await);
            // The wish is forgotten, so the next one has nothing to ask of it but by the node's list.
            let next = two.between.asked().len();
            let server = two.lab.server().await;
            let mut owner = Owner::open(server.addr()).await;
            until_reachable(&mut owner).await;
            tokio::time::sleep(Duration::from_millis(300)).await;
            let kinds = two.between.kinds();
            assert!(!kinds[before..].contains(&"make".into()), "{kinds:?}");
            let then: &[&str] = if left.is_some() { &["stop"] } else { &[] };
            assert_eq!(
                kinds[next..],
                [&["forbid", "list"], then].concat(),
                "{behind:?}"
            );
            clean(server.stop().await);
        });
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

// ---------- what no client hears ----------

/// One connection of the owner's, read as it came: a field the contract does not know shows here too.
struct Raw {
    socket: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    all: String,
}

impl Raw {
    async fn ask(&mut self, command: &CommandEnvelope) -> Value {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let text = serde_json::to_string(command).expect("json");
        self.socket.send(Message::text(text)).await.expect("sent");
        loop {
            let frame = owner::soon(self.socket.next())
                .await
                .expect("open")
                .expect("read");
            let Message::Text(text) = frame else { continue };
            self.all.push_str(&text);
            self.all.push('\n');
            let frame: Value = serde_json::from_str(&text).expect("json");
            if frame["commandId"] == json!(command.command_id) {
                return frame["reply"].clone();
            }
        }
    }
}

/// Everything the owner can ask of folders and bots, with every frame searched for the home's real path.
#[tokio::test]
async fn no_frame_holds_a_folders_real_path_or_a_word_of_the_node() {
    let two = Two::new().await;
    for folder in ["home/Projetos/site", "home/Projetos/site/in", "home/open"] {
        std::fs::create_dir_all(two.lab.at(folder)).expect("a folder");
    }
    std::fs::set_permissions(two.lab.at("home/open"), PermissionsExt::from_mode(0o777))
        .expect("chmod");
    let node = two.node().await;
    let server = two.lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    until_reachable(&mut owner).await;
    let make = asks_for(&mut owner.client, "Pipa", there("Projetos/site")).await;
    let socket = open(server.addr(), "owner").await.expect("it connects");
    let mut raw = Raw {
        socket,
        all: String::new(),
    };
    let hello = client_contract::Hello {
        contract_version: client_contract::CONTRACT_VERSION,
    };
    raw.ask(&envelope(Command::Hello(hello))).await;
    let replied = raw.ask(&envelope(Command::MakeBot(make.clone()))).await;
    assert_eq!(replied["folder"], "Projetos/site", "{replied}");
    let pipa = replied["botId"].as_str().expect("a bot").to_owned();

    // A folder the list has as free can be refused when it is asked for: with its name, and no path.
    let named = |name: &str, folder| MakeBot {
        name: text(name),
        folder,
        ..make.clone()
    };
    for (name, folder, problem) in [
        ("A", there("Projetos/site/in"), "takenByBot"),
        ("B", there("open"), "othersCanWrite"),
        ("C", there("nowhere"), "missing"),
        ("D", there("fb"), "notAllowed"),
        ("E", there(".config"), "notAllowed"),
    ] {
        let said = raw
            .ask(&envelope(Command::MakeBot(named(name, folder))))
            .await;
        assert_eq!(said["reason"], "folderRefused", "{name}: {said}");
        assert_eq!(said["folderProblem"], problem, "{name}: {said}");
    }
    for path in [
        None,
        Some("Projetos"),
        Some("Projetos/site"),
        Some("fb"),
        Some("nowhere"),
    ] {
        let path = path.map(|path| FolderPath(path.into()));
        raw.ask(&envelope(Command::ReadFolders(ReadFolders {
            path,
            after: None,
        })))
        .await;
    }
    raw.ask(&envelope(Command::ReadState)).await;
    two.talks(&mut owner, &pipa, "first").await;
    raw.ask(&envelope(Command::ReadState)).await;

    let home = two.lab.at("home");
    let home = home.to_str().expect("text");
    assert!(
        raw.all.contains("Projetos/site") && raw.all.len() > 2000,
        "{}",
        raw.all
    );
    for never in [
        home,
        home.trim_start_matches('/'),
        "home/",
        "/g1/",
        "\"no\"",
    ] {
        assert!(
            !raw.all.contains(never),
            "{never} is in a frame:\n{}",
            raw.all
        );
    }
    // Nor does this service's terminal: only the node's own names the owner's folders.
    let said = clean(server.stop().await);
    assert!(!said.contains(home), "{said}");
    clean(node.kill().await);
}

/// The owner's terminal hears of a bot whose record does not read. No client does.
#[tokio::test]
async fn a_record_the_node_cannot_read_is_told_on_the_terminal_alone() {
    let two = Two::new().await;
    for folder in ["home/fb/node", "home/fb/node/bots"] {
        private(&two.lab.at(folder));
    }
    file(&two.lab.at("home/fb/node/bots/broken.json"), "{", 0o600);
    let _node = two.node().await;
    let server = two.lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    until_reachable(&mut owner).await;
    server
        .says(&told_of(
            "broken",
            "the node service answers `unreadable` to `list`",
        ))
        .await;
    let state = owner.client.state().await;
    assert_eq!(state.bots.len(), 2);
    assert!(!format!("{:?}", owner.client.frames).contains("broken"));
    // The space goes on, and nothing is asked of that bot.
    let make = asks_for(&mut owner.client, "Pipa", fresh("convites")).await;
    made(&owner.client.ask(Command::MakeBot(make)).await);
    assert!(
        two.between
            .asked()
            .iter()
            .all(|asked| asked["bot"] != "broken")
    );
    clean(server.stop().await);
}

/// Today's files: nothing is offered of the computer, nothing is said of it, and the bots work as they did.
#[tokio::test]
async fn a_node_without_the_section_leaves_everything_as_it_is_today() {
    let mut two = Two::new().await;
    for name in ["node.json", "seen.json"] {
        let path = two.lab.at(name);
        let mut file: Value =
            serde_json::from_slice(&std::fs::read(&path).expect("read")).expect("json");
        file.as_object_mut().expect("fields").remove("app");
        super::file(&path, &file.to_string(), 0o600);
    }
    two.lab.opens_the_gate().await;
    let server = two.lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    let state = owner.client.state().await;
    let abilities = state.abilities.map(List::into_vec).unwrap_or_default();
    assert_eq!(abilities, [Ability::Tasks, Ability::Attachments]);
    assert_eq!(state.computer, None);
    let make = asks_for(&mut owner.client, "Pipa", fresh("convites")).await;
    match owner.client.ask(Command::MakeBot(make)).await {
        Reply::CommandRejected(no) => assert_eq!(no.reason, CommandRejection::NotOffered),
        other => panic!("{other:?}"),
    }
    two.talks(&mut owner, "lia", "as today").await;
    assert_eq!(two.between.asked(), Vec::<Value>::new());
    clean(server.stop().await);
}

// ---------- the connector is told ----------

/// What the service says of a bot, for one that the files name too: the connector goes by the last word.
pub fn told(over: impl FnOnce(&mut AppBot)) -> AppBot {
    let mut told = AppBot {
        bot: BotId("lia".into()),
        name: "Lia".into(),
        channels: vec![],
        folder: FolderPath("Projetos".into()),
        generation: 1,
        strength: Strength::Fastest,
        acts: Acts::Directly,
        paused: false,
    };
    over(&mut told);
    told
}

/// A bot told of anew goes on in what was said last, with one that follows it. The same word twice is
/// nothing, one that is paused gets nothing, and the other bot hears none of it.
#[tokio::test]
async fn a_bot_goes_on_by_the_last_word_of_it() {
    let mut two = Two::new().await;
    two.lab.opens_the_gate().await;
    // Where the service says that the bot works.
    let folder = two.lab.at("home/Projetos");
    two.lab.registers("lia", &folder).await;
    let inside = Inside::over(&two.lab, "seen.json").await;
    let mut owner = Owner::open(inside.central.addr()).await;
    let channel = vec![ch(&owner.channel("lia").await)];
    let on = |over: fn(&mut AppBot)| {
        let channels = channel.clone();
        told(|bot| {
            bot.channels = channels;
            over(bot);
        })
    };
    inside.engine.runs(on(|_| {}));
    two.talks(&mut owner, "lia", "one").await;
    let thread = |t3: &T3| {
        let threads = t3.threads_on(&instance("lia"));
        assert_eq!(threads.len(), 1, "{threads:?}");
        threads[0].1.clone()
    };
    assert_eq!(thread(&two.lab.t3)["modelSelection"]["model"], FAST);
    assert_eq!(thread(&two.lab.t3)["runtimeMode"], "full-access");

    // Again, and then with another mode. Each answer is there once: one follows the thread.
    inside.engine.runs(on(|_| {}));
    inside.engine.runs(on(|bot| bot.acts = Acts::AsksFirst));
    two.talks(&mut owner, "lia", "two").await;
    assert_eq!(thread(&two.lab.t3)["runtimeMode"], "approval-required");
    let read = owner.reads("lia").await;
    assert_eq!(read, [Said::whole("to one"), Said::whole("to two")]);

    inside.engine.runs(on(|bot| bot.paused = true));
    owner.until_it("lia", BotActivity::Paused).await;
    owner.write("lia", "three").await;
    two.talks(&mut owner, "teo", "you go on").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let sent = two.lab.t3.done("message.dispatch");
    assert!(sent.iter().all(|sent| sent["text"] != "three"), "{sent:?}");

    // Back again, what waited goes.
    inside.engine.runs(on(|_| {}));
    two.lab
        .t3
        .answers(&instance("lia"), "three", "to three")
        .await;
    let last = |read: &[Said]| read.last() == Some(&Said::whole("to three"));
    owner.until_reads("lia", last).await;
    inside.central.stop().await;
}
