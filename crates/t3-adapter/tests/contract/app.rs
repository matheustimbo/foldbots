//! A bot made from the app, on a real T3 Code: the owner makes it over the contract, and it answers its
//! first message from its own jail, with no service started again. The bot of the files goes on beside it.

use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use client_contract::{
    Acts, BotId as Id, BotMade, Command, CommandRejection, MakeBot, PauseBot, RemoveBot,
    Resolution, ResumeBot, Strength,
};
use owner::client::{ACCEPTED, rejected};
use owner::making::{asks_for, fresh, made, until_reachable};
use tokio::io::AsyncWriteExt;

use super::*;

#[path = "channels.rs"]
mod channels;
#[path = "joined.rs"]
mod joined;

/// What `app.models` calls the fastest. The strongest is the model of every other bot of the lab.
const FAST: &str = "claude-sonnet-5-5";

/// A bot made from the app, and where it keeps its own.
struct Made {
    id: String,
    state: PathBuf,
}

impl Talk {
    /// The node service takes bots from the app too, in a made-up home of the lab. The stand-in tries the
    /// socket the app asks that service by, each time it starts, in every bot's jail.
    fn takes_bots(&self) {
        let at = |path: &str| self.lab.dir().join(path);
        for folder in ["home", "home/fb"] {
            private(&at(folder));
        }
        let provider = at("stand-in/provider");
        let script = fs::read_to_string(&provider).expect("the stand-in");
        let socket = self.asks_by();
        let tries = format!(
            "pwd -P >\"$here/cwd\"\n\
             [ ! -e '{0}' ] || unexpected 'the socket of the node service'\n\
             /usr/bin/curl -s -m 5 -o /dev/null --unix-socket '{0}' http://x/\n\
             printf '%s\\n' \"$?\" >>\"$here/curl\"\n\nsession=0",
            socket.display()
        );
        let script = script.replacen("\nsession=0", &format!("\n{tries}"), 1);
        assert!(script.contains("--unix-socket"));
        // What each turn was given, word for word.
        let user = "note '{\"user\":true}'";
        let heard = format!("{user}\n      printf '%s\\n' \"$line\" >>\"$here/heard\"");
        let script = script.replacen(user, &heard, 1);
        assert!(script.contains("$here/heard"));
        write(&provider, &script, 0o755);
        let file = at("node.json");
        let node = fs::read_to_string(&file).expect("the file");
        let mut node: Value = serde_json::from_str(&node).expect("json");
        let mut launch = node["bots"][0]["launch"].clone();
        let fields = launch.as_object_mut().expect("fields");
        for each in ["project", "private", "state", "env"] {
            fields.remove(each);
        }
        launch["home"] = json!(at("home"));
        node["app"] = json!({
            "home": at("home/fb"),
            "models": { "strongest": MODEL, "fastest": FAST },
            "bot": { "provider": "claude-code", "launch": launch },
        });
        write(&file, &node.to_string(), 0o600);
    }

    fn asks_by(&self) -> PathBuf {
        self.lab.dir().join("home/fb/node/bots.sock")
    }

    async fn makes(&self, owner: &mut Owner, make: MakeBot) -> Made {
        let reply = owner.client.ask(Command::MakeBot(make)).await;
        let BotMade { bot_id, folder, .. } = made(&reply);
        assert!(folder.0.starts_with("FoldBots/"), "{folder:?}");
        let id = bot_id.0.clone();
        self.lab
            .allow_stand_in_instance(instance_for(&BotId::new(&id)).as_str());
        let own = self.lab.dir().join("home/fb/bots").join(&id);
        Made {
            state: own.join("g1/state"),
            id,
        }
    }

    /// The owner writes to `bot` a message whose turn plays `steps`.
    async fn plays(&self, owner: &mut Owner, bot: &Made, steps: &[String]) {
        write(
            &bot.state.join("first.play"),
            &(steps.join("\n") + "\n"),
            0o600,
        );
        owner.write(&bot.id, "lab-play:first").await;
    }

    async fn about(&self, owner: &mut Owner, bot: &Made) -> Value {
        let channel = owner.channel(&bot.id).await;
        let thread = ThreadId::new(made_of(&["thread", &channel, &bot.id]));
        self.raw_thread(&thread).await["thread"].clone()
    }
}

impl Made {
    fn notes(&self, name: &str) -> String {
        fs::read_to_string(self.state.join(name)).unwrap_or_default()
    }

    /// It ran in its folder, saw nothing it should not, and could not call the node service: `curl` says 7
    /// when it does not connect.
    fn was_confined(&self, talk: &Talk, folder: &str) {
        assert_eq!(self.notes("unexpected.log"), "");
        let folder = talk.lab.dir().join("home/FoldBots").join(folder);
        assert_eq!(self.notes("cwd").trim_end(), folder.to_str().expect("text"));
        let tried = self.notes("curl");
        assert!(
            !tried.is_empty() && tried.lines().all(|said| said == "7"),
            "{tried}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_bot_made_from_the_app_answers_its_first_message() {
    each_binary(|bin| async move {
        let mut talk = Talk::new(&bin).await;
        talk.takes_bots();
        talk.start_node().await;
        let server = talk.server().await;
        let mut owner = talk.owner(&server).await;
        until_reachable(&mut owner).await;

        // The bot of the files is in the middle of a turn, and stays there.
        let (first, all, steps) = in_two("two");
        talk.play(&mut owner, "talk", &steps).await;
        owner.until_reads(BOT, growing_like(&first)).await;

        let make = asks_for(&mut owner.client, "Pipa", fresh("convites")).await;
        let pipa = talk.makes(&mut owner, make).await;
        let mut steps = begins("p");
        steps.push(grows("Oi!"));
        steps.extend(is_whole("p", "Oi!"));
        steps.push(ends(None));
        talk.plays(&mut owner, &pipa, &steps).await;
        let said = |read: &[Said]| read == [Said::whole("Oi!")];
        owner.until_reads(&pipa.id, said).await;
        pipa.was_confined(&talk, "convites");
        let about = talk.about(&mut owner, &pipa).await;
        assert_eq!(about["modelSelection"]["model"], FAST);
        assert_eq!(about["runtimeMode"], "full-access");

        // One that asks first: what it asks is the owner's to answer, and it goes on by the answer.
        let make = MakeBot {
            acts: Acts::AsksFirst,
            strength: Strength::Strongest,
            ..asks_for(&mut owner.client, "Teca", fresh("contas")).await
        };
        let teca = talk.makes(&mut owner, make).await;
        let mut steps = vec![uses("u", "Bash", &command("printf lab"))];
        steps.extend([
            asks("a", "Bash", &command("printf lab"), json!({})),
            waits(),
        ]);
        steps.extend([gave("u"), says("m", "Feito."), ends(None)]);
        talk.plays(&mut owner, &teca, &steps).await;
        let asked = owner.asked(&teca.id).await;
        assert!(format!("{asked:?}").contains("printf lab"), "{asked:?}");
        assert_eq!(owner.reads(&teca.id).await, []);
        owner.approves(&asked).await;
        let said = |read: &[Said]| read.last() == Some(&Said::whole("Feito."));
        owner.until_reads(&teca.id, said).await;
        teca.was_confined(&talk, "contas");
        let allowed = teca.notes("received.jsonl");
        assert!(allowed.contains("\"behavior\":\"allow\""), "{allowed}");
        let about = talk.about(&mut owner, &teca).await;
        assert_eq!(about["modelSelection"]["model"], MODEL);
        assert_eq!(about["runtimeMode"], "approval-required");

        // Nobody was started again, and the first turn ends as it began.
        talk.cue("two");
        let said = |read: &[Said]| read == [Said::whole(&all)];
        owner.until_reads(BOT, said).await;
        let node = talk.node.as_mut().expect("it runs");
        assert!(node.try_wait().expect("asked").is_none(), "the node ended");

        // With the central service on it, the socket is this user's alone, and it is there to be reached:
        // what kept the bots out was their jail.
        let socket = talk.asks_by();
        let mode = |path: &std::path::Path| {
            let found = fs::symlink_metadata(path).expect("it is there");
            found.permissions().mode() & 0o777
        };
        assert_eq!(mode(&socket), 0o600);
        assert_eq!(mode(socket.parent().expect("a folder")), 0o700);
        UnixStream::connect(&socket).expect("the host reaches it");
        let said = server.said();
        let home = talk.lab.dir().join("home");
        assert!(!said.contains(home.to_str().expect("text")), "{said}");
        talk.finish(server).await;
    })
    .await;
}

// ---------- paused, resumed and removed ----------

impl Talk {
    /// The runs of the thread: how each stands, and when it began.
    async fn runs(&self, thread: &ThreadId) -> Vec<Value> {
        let raw = self.raw_thread(thread).await;
        raw["runs"].as_array().expect("runs").clone()
    }

    /// The turn at `at` was cut. The node service takes the bot's instance away too, and T3 Code may end the turn
    /// for that before it is told to stop it.
    async fn until_stopped(&self, thread: &ThreadId, at: usize) {
        soon(async {
            loop {
                let run = self.runs(thread).await[at]["status"].clone();
                if run == "interrupted" || run == "failed" {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
    }

    /// The turn at `at` is over and those after it wait, held.
    async fn until_held(&self, thread: &ThreadId, at: usize) {
        self.until_stopped(thread, at).await;
        let since = std::time::Instant::now();
        loop {
            let runs = self.runs(thread).await;
            let waits = |run: &Value| run["status"] == "queued" && run["queueHeld"] == true;
            if runs[at + 1..].iter().all(waits) {
                return;
            }
            assert!(since.elapsed() < Duration::from_secs(30), "{runs:#?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

fn pause(bot: &str) -> Command {
    let bot_id = Id(bot.into());
    Command::PauseBot(PauseBot { bot_id })
}

fn resume(bot: &str) -> Command {
    let bot_id = Id(bot.into());
    Command::ResumeBot(ResumeBot { bot_id })
}

/// The bot stops in the middle of its turn. What it was sent before and since goes to it once it is resumed,
/// in the order it was written, and it answers from its own jail as before.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_paused_bot_stops_in_its_turn_and_a_removed_one_for_good() {
    each_binary(|bin| async move {
        let mut talk = Talk::new(&bin).await;
        talk.takes_bots();
        talk.start_node().await;
        let server = talk.server().await;
        let mut owner = talk.owner(&server).await;
        until_reachable(&mut owner).await;
        let make = asks_for(&mut owner.client, "Pipa", fresh("convites")).await;
        let pipa = talk.makes(&mut owner, make).await;
        let channel = owner.channel(&pipa.id).await;
        let thread = ThreadId::new(made_of(&["thread", &channel, &pipa.id]));

        let (first, _, steps) = in_two("never");
        talk.plays(&mut owner, &pipa, &steps).await;
        owner.until_reads(&pipa.id, growing_like(&first)).await;
        for words in ["second", "third"] {
            owner.write(&pipa.id, words).await;
        }
        talk.until_run(&thread, 2, "queued").await;
        assert_eq!(owner.client.ask(pause(&pipa.id)).await, ACCEPTED);
        talk.until_held(&thread, 0).await;
        owner.write(&pipa.id, "fourth").await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(talk.runs(&thread).await.len(), 3);
        assert_eq!(owner.does(&pipa.id).await, BotActivity::Paused);

        assert_eq!(owner.client.ask(resume(&pipa.id)).await, ACCEPTED);
        for at in 1..4 {
            talk.until_run(&thread, at, "completed").await;
        }
        let runs = talk.runs(&thread).await;
        let began: Vec<_> = runs
            .iter()
            .map(|run| run["startedAt"].to_string())
            .collect();
        assert!(began.is_sorted(), "{runs:#?}");
        owner.until_it(&pipa.id, BotActivity::Done).await;
        let said = server.said();
        assert!(!said.contains("its turn failed"), "{said}");

        // Removed in the middle of another turn.
        let mut steps = begins("r");
        steps.extend([grows("Again."), on_cue("never")]);
        talk.plays(&mut owner, &pipa, &steps).await;
        owner.until_reads(&pipa.id, growing_like("Again.")).await;
        pipa.was_confined(&talk, "convites");
        let remove = Command::RemoveBot(RemoveBot {
            bot_id: Id(pipa.id.clone()),
        });
        assert_eq!(owner.client.ask(remove).await, ACCEPTED);
        talk.until_stopped(&thread, 4).await;
        let page = owner.client.page(&channel, None).await;
        let last = page.messages.iter().last().expect("the conversation");
        assert_eq!(last.failure, Some(FailureReason::Stopped));

        // Its folder is the owner's. Whoever writes in its thread now gets no answer: nothing starts.
        assert!(talk.lab.dir().join("home/FoldBots/convites").is_dir());
        let own = json!({
            "instanceId": instance_for(&BotId::new(&pipa.id)), "model": FAST
        });
        let more = json!({ "modelSelection": own });
        talk.other(says_in(&thread, "are you there?", more))
            .await
            .ok();
        tokio::time::sleep(Duration::from_secs(5)).await;
        let runs = talk.runs(&thread).await;
        assert!(
            runs[5..].iter().all(|run| run["status"] != "completed"),
            "{runs:#?}"
        );
        assert_eq!(pipa.notes("received.jsonl"), "");
        let state = owner.client.state().await;
        assert!(state.bots.iter().all(|bot| bot.bot_id.0 != pipa.id));

        // The bot of the files is there as before.
        talk.play(&mut owner, "talk", &[ends(None)]).await;
        owner.until_it(BOT, BotActivity::Done).await;
        talk.finish(server).await;
    })
    .await;
}

/// A bot of the files, paused while it waits for the owner. Its card is gone, its turn is over, and nothing
/// was allowed.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_bot_paused_while_it_asks_is_never_answered() {
    each_binary(|bin| async move {
        let mut talk = Talk::new(&bin).await;
        talk.takes_bots();
        talk.start_node().await;
        let server = talk.server().await;
        let mut owner = talk.owner(&server).await;
        until_reachable(&mut owner).await;
        let steps = [
            uses("u", "Bash", &command("printf lab")),
            asks("a", "Bash", &command("printf lab"), json!({})),
            waits(),
            gave("u"),
            ends(None),
        ];
        talk.play(&mut owner, "asks", &steps).await;
        let asked = owner.asked(BOT).await;
        assert_eq!(owner.client.ask(pause(BOT)).await, ACCEPTED);
        let ended = owner.until_ended(BOT, &asked.request.request_id).await;
        assert_eq!(ended, Resolution::TaskCancelled);
        let channel = owner.channel(BOT).await;
        let thread = ThreadId::new(made_of(&["thread", &channel, BOT]));
        talk.until_run(&thread, 0, "interrupted").await;
        owner.write(BOT, "after").await;
        assert_eq!(owner.client.ask(resume(BOT)).await, ACCEPTED);
        talk.until_run(&thread, 1, "completed").await;
        assert!(
            !talk
                .notes("received.jsonl")
                .contains("\"behavior\":\"allow\"")
        );
        assert_eq!(owner.waiting(BOT).await, []);
        talk.finish(server).await;
    })
    .await;
}

/// T3 Code is killed while a tool waits for the owner, who refuses it with a note, pauses the bot and resumes
/// it. The request is over when T3 Code is back, so the note goes to the bot as a message.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn the_note_of_a_refusal_reaches_a_bot_whose_turn_was_cut() {
    each_binary(|bin| async move {
        let mut talk = Talk::new(&bin).await;
        talk.takes_bots();
        talk.start_node().await;
        let server = talk.server().await;
        let mut owner = talk.owner(&server).await;
        until_reachable(&mut owner).await;
        let steps = [
            uses("u", "Bash", &command("printf lab")),
            asks("a", "Bash", &command("printf lab"), json!({})),
            waits(),
            gave("u"),
            ends(None),
        ];
        talk.play(&mut owner, "asks", &steps).await;
        let asked = owner.asked(BOT).await;
        let endpoint = talk.lab.endpoint();
        talk.lab.kill();
        owner.until_it(BOT, BotActivity::Paused).await;
        let words = "Ask Lola first";
        owner.answers(&asked, owner::requests::note(words)).await;
        assert_eq!(owner.client.ask(pause(BOT)).await, ACCEPTED);
        talk.lab.serve_again(&endpoint).await;
        assert_eq!(owner.client.ask(resume(BOT)).await, ACCEPTED);
        let thread = talk.thread(&mut owner).await;
        talk.until_run(&thread, 1, "completed").await;
        owner.until_reads_just(BOT, &[Said::whole("ok")]).await;
        assert!(talk.notes("received.jsonl").contains("\"user\":true"));
        assert_eq!(talk.answers().len(), 0, "the bot was answered");
        let raw = talk.raw_thread(&thread).await;
        assert_eq!(raw["runs"].as_array().expect("runs").len(), 2, "{raw:#}");
        let client = talk.lab.operator().await;
        let stored = projection(&client, &thread).await;
        let last = stored.messages.iter().rfind(|m| m.role == Role::User);
        let last = &last.expect("a message").text;
        assert!(
            last.contains(words) && last.contains("Nothing was allowed"),
            "{last}"
        );
        assert!(!server.said().contains(words));
        talk.finish(server).await;
    })
    .await;
}

/// The socket of the node service, by a way that can lose what that service answers to a stop. The stop is
/// done all the same. While it loses, no word to take the stop back gets through: `asked_back` says that one
/// was on its way.
struct Lossy {
    loses: Arc<AtomicBool>,
    asked_back: Arc<AtomicBool>,
    task: tokio::task::JoinHandle<()>,
}

impl Lossy {
    fn on(socket: PathBuf) -> Self {
        let own = socket.with_extension("own");
        fs::rename(&socket, &own).expect("the socket moves");
        let listener = tokio::net::UnixListener::bind(&socket).expect("a socket");
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600)).expect("its mode");
        let loses = Arc::new(AtomicBool::new(true));
        let asked_back = Arc::new(AtomicBool::new(false));
        let (lost, back) = (loses.clone(), asked_back.clone());
        let task = tokio::spawn(async move {
            let mut open = tokio::task::JoinSet::new();
            while let Ok((asks, _)) = listener.accept().await {
                let to = tokio::net::UnixStream::connect(&own).await;
                let to = to.expect("the node");
                open.spawn(carries(asks, to, lost.clone(), back.clone()));
            }
        });
        Self {
            loses,
            asked_back,
            task,
        }
    }
}

async fn carries(
    asks: tokio::net::UnixStream,
    answers: tokio::net::UnixStream,
    loses: Arc<AtomicBool>,
    asked_back: Arc<AtomicBool>,
) {
    let (asks, answers) = (BufReader::new(asks), BufReader::new(answers));
    let (mut asks, mut answers) = (asks, answers);
    loop {
        let (mut question, mut answer) = (String::new(), String::new());
        if asks.read_line(&mut question).await.unwrap_or(0) == 0 {
            return;
        }
        if question.contains("\"ask\":\"takeBack\"") && loses.load(Ordering::SeqCst) {
            asked_back.store(true, Ordering::SeqCst);
            return;
        }
        if answers.write_all(question.as_bytes()).await.is_err()
            || answers.read_line(&mut answer).await.unwrap_or(0) == 0
            || (question.contains("\"ask\":\"stop\"") && loses.load(Ordering::SeqCst))
            || asks.write_all(answer.as_bytes()).await.is_err()
        {
            return;
        }
    }
}

/// How each turn of a thread stands, and whether T3 Code holds it.
type Stand = Vec<(Value, Value)>;

impl Talk {
    /// Looks at the thread, and keeps how it stands when that is another than the last.
    async fn stands(&self, thread: &ThreadId, since: std::time::Instant, seen: &mut Vec<Stand>) {
        let stand = |run: &Value| (run["status"].clone(), run["queueHeld"].clone());
        let stand: Stand = self.runs(thread).await.iter().map(stand).collect();
        if seen.last() != Some(&stand) {
            println!("{:?}: {stand:?}", since.elapsed());
            seen.push(stand);
        }
    }
}

/// The computer stops the bot in its turn, and its answer is lost, so the removal comes to nothing. The owner
/// is told that nothing changed: what waited behind that turn is answered, in order.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn what_waited_is_answered_after_a_removal_that_came_to_nothing() {
    each_binary(|bin| async move {
        let mut talk = Talk::new(&bin).await;
        talk.takes_bots();
        talk.start_node().await;
        let way = Lossy::on(talk.asks_by());
        let server = talk.server().await;
        let mut owner = talk.owner(&server).await;
        until_reachable(&mut owner).await;
        let make = asks_for(&mut owner.client, "Pipa", fresh("convites")).await;
        let pipa = talk.makes(&mut owner, make).await;
        let channel = owner.channel(&pipa.id).await;
        let thread = ThreadId::new(made_of(&["thread", &channel, &pipa.id]));
        let (first, _, steps) = in_two("never");
        talk.plays(&mut owner, &pipa, &steps).await;
        owner.until_reads(&pipa.id, growing_like(&first)).await;
        for words in ["second", "third"] {
            owner.write(&pipa.id, words).await;
        }
        talk.until_run(&thread, 2, "queued").await;

        let remove = Command::RemoveBot(RemoveBot {
            bot_id: Id(pipa.id.clone()),
        });
        let since = std::time::Instant::now();
        let mut seen = Vec::new();
        let mut asked = Box::pin(owner.client.ask(remove));
        let mut reply = None;
        // Until the service asks the computer to take the stop back, which gets through only below. So what T3
        // Code does here nobody asked it for, whoever is first: a look at it, or the answer to the owner.
        while reply.is_none() || !way.asked_back.load(Ordering::SeqCst) {
            tokio::select! {
                said = &mut asked, if reply.is_none() => reply = Some(said),
                () = tokio::time::sleep(Duration::from_millis(100)) => {
                    talk.stands(&thread, since, &mut seen).await;
                }
            }
            assert!(since.elapsed() < Duration::from_secs(60), "{seen:#?}");
        }
        drop(asked);
        assert_eq!(reply, Some(rejected(CommandRejection::ComputerUnreachable)));
        // What the service told T3 Code before or with that answer would have come by now.
        tokio::time::sleep(Duration::from_secs(1)).await;
        talk.stands(&thread, since, &mut seen).await;
        // It ended the turn and held what waited by itself, and from then on nothing let that go.
        let waits = (json!("queued"), json!(true));
        let held = vec![(json!("failed"), Value::Null), waits.clone(), waits];
        assert_eq!(seen.last(), Some(&held), "{seen:#?}");
        let times = seen.iter().filter(|stand| **stand == held).count();
        assert_eq!(times, 1, "{seen:#?}");
        way.loses.store(false, Ordering::SeqCst);
        for at in [1, 2] {
            talk.until_run(&thread, at, "completed").await;
        }
        let runs = talk.runs(&thread).await;
        assert_eq!(runs.len(), 3, "{runs:#?}");
        assert_eq!(runs[0]["status"], "failed", "{runs:#?}");
        assert!(
            runs[1]["startedAt"].as_str() < runs[2]["startedAt"].as_str(),
            "{runs:#?}"
        );
        owner.until_it(&pipa.id, BotActivity::Done).await;
        // The stand-in says "ok" to a turn that plays nothing: one for each message that waited.
        let read = owner.reads(&pipa.id).await;
        let read: Vec<_> = read
            .iter()
            .map(|said| (said.text.trim(), &said.state))
            .collect();
        let whole = &MessageState::Complete;
        let expected = [
            (first.trim(), &MessageState::Failed),
            ("ok", whole),
            ("ok", whole),
        ];
        assert_eq!(read, expected);
        talk.finish(server).await;
        way.task.abort();
    })
    .await;
}

/// What the connector's pause stands on, and the T3 Code of `tests/central/t3.rs` does like this one.
/// `queue.resume` lets go on what `thread.stop` holds, in order. Both are taken where there is nothing to
/// stop or to let go on, and `queue.resume` is refused in a thread that is archived.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn what_a_stop_held_goes_on_in_order_once_the_queue_is_resumed() {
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
        let does = |kind: &str| json!({ "type": kind, "threadId": thread });
        for kind in ["thread.stop", "queue.resume"] {
            talk.other(does(kind))
                .await
                .expect("taken with nothing there");
        }
        talk.other_says(&thread, "lab-play:long", talk.on_own())
            .await;
        talk.until_run(&thread, 0, "running").await;
        for words in ["one", "two"] {
            talk.other_says(&thread, words, talk.on_own()).await;
        }
        talk.until_run(&thread, 2, "queued").await;
        talk.other(does("thread.stop")).await.expect("stopped");
        talk.until_held(&thread, 0).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        talk.until_held(&thread, 0).await;
        // Once more changes nothing.
        talk.other(does("thread.stop")).await.expect("stopped");
        talk.until_held(&thread, 0).await;
        talk.other(does("queue.resume")).await.expect("resumed");
        for at in [1, 2] {
            talk.until_run(&thread, at, "completed").await;
        }
        let runs = talk.runs(&thread).await;
        assert!(
            runs[1]["startedAt"].as_str() < runs[2]["startedAt"].as_str(),
            "{runs:#?}"
        );
        talk.other(does("thread.archive")).await.expect("archived");
        talk.other(does("queue.resume"))
            .await
            .expect_err("archived");
        talk.lab.finish().await;
    })
    .await;
}
