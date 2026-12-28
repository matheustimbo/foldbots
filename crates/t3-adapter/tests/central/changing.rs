//! A bot is edited, paused, resumed and removed while the two real services run over the stand-in T3 Code.
//! The contract suite pauses and removes one over the real T3 Code, in `contract/app.rs`.

use client_contract::{
    Command, EditBot, MakeBot, PauseBot, RemoveBot, Reply, Resolution, ResumeBot,
};
use owner::client::ACCEPTED;
use owner::making::{asks_for, fresh, made, until_reachable};
use owner::requests::{in_words, note};

use super::joined::{NodeRuns, Two};
use super::*;

const STOP: &str = "thread.stop";
const RESUME: &str = "queue.resume";
const SEND: &str = "message.dispatch";
pub const MODE: &str = "thread.runtime-mode.set";

pub(super) fn id(bot: &str) -> BotId {
    BotId(bot.into())
}

pub(super) fn pause(bot: &str) -> Command {
    Command::PauseBot(PauseBot { bot_id: id(bot) })
}

pub(super) fn resume(bot: &str) -> Command {
    Command::ResumeBot(ResumeBot { bot_id: id(bot) })
}

pub(super) fn remove(bot: &str) -> Command {
    Command::RemoveBot(RemoveBot { bot_id: id(bot) })
}

pub(super) fn edit(bot: &str, over: impl FnOnce(&mut EditBot)) -> Command {
    let mut edit = EditBot {
        bot_id: id(bot),
        name: None,
        job: None,
        look: None,
        folder: None,
        acts: None,
        publishes: None,
        strength: None,
    };
    over(&mut edit);
    Command::EditBot(edit)
}

pub fn asks_first(bot: &str) -> Command {
    let first = client_contract::Acts::AsksFirst;
    edit(bot, |edit| edit.acts = Some(first))
}

/// The two services, their owner, and one bot made from the app.
pub(super) struct With {
    pub two: Two,
    pub node: NodeRuns,
    pub server: Server,
    pub owner: Owner,
    pub pipa: String,
}

impl With {
    pub async fn pipa() -> Self {
        let two = Two::new().await;
        let node = two.node().await;
        let server = two.lab.server().await;
        let mut owner = Owner::open(server.addr()).await;
        until_reachable(&mut owner).await;
        let make: MakeBot = asks_for(&mut owner.client, "Pipa", fresh("Convites")).await;
        let reply = owner.client.ask(Command::MakeBot(make)).await;
        let pipa = made(&reply).bot_id.0.clone();
        Self {
            two,
            node,
            server,
            owner,
            pipa,
        }
    }

    pub fn t3(&self) -> &T3 {
        &self.two.lab.t3
    }

    pub async fn asks(&mut self, command: Command) {
        assert_eq!(self.owner.client.ask(command).await, ACCEPTED);
    }

    /// `bot` is at its first message, and two more wait behind it in T3 Code.
    pub async fn at_work(&mut self, bot: &str) {
        for words in ["one", "two", "three"] {
            self.owner.write(bot, words).await;
        }
        self.t3().until_asked(3).await;
        self.t3().run(1, "running");
        self.owner.until_it(bot, BotActivity::Working).await;
    }

    /// `bot` had its first message, and is done with it.
    async fn has_answered_one(&mut self, bot: &str) {
        self.owner.write(bot, "one").await;
        self.t3().until_asked(1).await;
        // A turn over before its thread is followed is no news, and the bot is never done.
        self.owner.until_it(bot, BotActivity::Thinking).await;
        self.t3().run(1, "completed");
        self.owner.until_it(bot, BotActivity::Done).await;
    }

    /// The mode the one thread is in.
    fn mode(&self) -> Value {
        let thread = self.t3().thread();
        self.t3().state().threads[&thread].about["runtimeMode"].clone()
    }

    /// The first turn is over, and what waits behind it is held.
    pub async fn until_still(&self) {
        let still = |run: &Value| match run["status"].as_str() {
            Some("queued") => run["queueHeld"] == true,
            status => {
                ["interrupted", "completed", "cancelled", "failed"].contains(&status.unwrap_or(""))
            }
        };
        let all = |state: &t3::State| state.threads.values().all(|t| t.runs.iter().all(still));
        self.t3().until(all).await;
    }

    /// The turn that runs ends well, and the next begins.
    pub fn next(&self, n: usize) {
        self.t3().run(n, "completed");
        self.t3().run(n + 1, "running");
    }

    pub fn status(&self, n: usize) -> Value {
        let thread = self.t3().thread();
        self.t3().state().threads[&thread].runs[n - 1]["status"].clone()
    }

    pub async fn end(self) {
        clean(self.server.stop().await);
        clean(self.node.kill().await);
    }
}

/// The promise of a pause, for a bot of the app and for one written by hand: it stops in its turn, and
/// what it was sent before and since goes to it after, in the order it was written.
async fn stops_and_goes_on(with: &mut With, bot: &str) {
    with.at_work(bot).await;
    with.asks(pause(bot)).await;
    assert_eq!(with.owner.does(bot).await, BotActivity::Paused);
    with.until_still().await;
    assert_eq!(with.status(1), "interrupted");

    with.owner.write(bot, "four").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(with.t3().done(SEND).len(), 3);
    assert_eq!(with.t3().done(RESUME), Vec::<Value>::new());
    assert_eq!(with.owner.does(bot).await, BotActivity::Paused);

    with.asks(resume(bot)).await;
    let all = with.t3().until_asked(4).await;
    assert_eq!(all, ["one", "two", "three", "four"]);
    let done = with.t3().state().done.clone();
    let at = |kind: &str, n: usize| {
        let mut of = done.iter().enumerate().filter(|(_, c)| c["type"] == kind);
        of.nth(n).expect("it was done").0
    };
    assert!(at(RESUME, 0) < at(SEND, 3), "{done:#?}");
    let thread = with.t3().thread();
    let held = with.t3().state().threads[&thread].runs.clone();
    assert!(held.iter().all(|run| run["queueHeld"] != true), "{held:#?}");
    with.t3().run(2, "running");
    with.owner.until_it(bot, BotActivity::Working).await;
    with.t3().say(2, "m2", "to two", false);
    with.next(2);
    with.next(3);
    with.t3().run(4, "completed");
    with.owner
        .until_reads_just(bot, &[Said::whole("to two")])
        .await;
    with.owner.until_it(bot, BotActivity::Done).await;
}

#[tokio::test]
async fn a_bot_paused_in_its_turn_stops_and_then_goes_on_in_order() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    stops_and_goes_on(&mut with, &pipa).await;
    with.two.until_has(&[(&pipa, "kept")]).await;
    let said = with.server.stop().await;
    assert!(!said.contains("T3 Code holds a message"), "{said}");
    assert!(!said.contains("is not registered"), "{said}");
}

#[tokio::test]
async fn a_bot_written_by_hand_is_paused_in_its_turn_too() {
    let mut with = With::pipa().await;
    stops_and_goes_on(&mut with, "lia").await;
    with.end().await;
}

/// What the owner allowed before they paused does not reach the bot after, and the card is gone.
#[tokio::test]
async fn what_a_paused_bot_asked_is_never_answered() {
    let mut with = With::pipa().await;
    with.at_work("lia").await;
    with.two.lab.raise_command("r1", "rm -r build");
    let asked = with.owner.asked("lia").await;
    with.asks(pause("lia")).await;
    let ended = with
        .owner
        .until_ended("lia", &asked.request.request_id)
        .await;
    assert_eq!(ended, Resolution::TaskCancelled);
    with.until_still().await;
    let once = owner::client::approve(&asked.approval_token);
    let late = owner::client::answer(&asked.request.request_id, once);
    let late = with.owner.client.ask(late).await;
    assert!(matches!(late, Reply::CommandRejected(_)), "{late:?}");
    with.asks(resume("lia")).await;
    with.t3()
        .until(|state| state.done.iter().any(|c| c["type"] == RESUME))
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        with.t3().done("runtime-request.respond"),
        Vec::<Value>::new()
    );
    with.end().await;
}

/// The owner answers while T3 Code is away, and pauses the bot. The turn that asked is over then, so T3 Code
/// takes no answer any more: the words the owner wrote go to the bot as a message, once, behind what waited.
#[tokio::test]
async fn the_words_of_an_answer_a_pause_cut_off_reach_the_bot() {
    for (noted, words) in [(false, "Green, like the door"), (true, "Ask Lola first")] {
        let mut with = With::pipa().await;
        with.at_work("lia").await;
        if noted {
            with.two.lab.raise_command("r", "rm -r build");
        } else {
            with.two.lab.raise_question("r");
        }
        let asked = with.owner.asked("lia").await;
        with.two.lab.t3.stop().await;
        with.owner.until_it("lia", BotActivity::Paused).await;
        if noted {
            with.owner.answers(&asked, note(words)).await;
        } else {
            with.owner.replies(&asked, vec![in_words(words)]).await;
        }
        with.asks(pause("lia")).await;
        with.two.lab.t3.again().await;
        with.until_still().await;
        with.asks(resume("lia")).await;
        with.owner.write("lia", "four").await;
        let all = with.t3().until_asked(5).await;
        assert_eq!(all[..3], ["one", "two", "three"]);
        assert!(all[3].contains(words), "{all:?}");
        assert_eq!(all[4], "four");
        with.t3().run(2, "running");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(with.t3().done(SEND).len(), 5);
        assert_eq!(
            with.t3().done("runtime-request.respond"),
            Vec::<Value>::new()
        );
        let said = clean(with.server.stop().await);
        assert!(!said.contains("nothing came of it"), "{said}");
        assert!(!said.contains(words), "{said}");
        clean(with.node.kill().await);
    }
}

/// T3 Code begins turns by itself, and other clients can write in the thread.
#[tokio::test]
async fn whatever_begins_in_the_thread_of_a_paused_bot_is_stopped() {
    let mut with = With::pipa().await;
    with.owner.write("lia", "one").await;
    with.t3().until_asked(1).await;
    // A turn over before its thread is followed is no news, and the bot is never done.
    with.owner.until_it("lia", BotActivity::Thinking).await;
    with.t3().run(1, "completed");
    with.owner.until_it("lia", BotActivity::Done).await;
    with.asks(pause("lia")).await;
    // What it left in the background ends too, so this comes with no turn under way.
    with.t3()
        .until(|state| state.done.iter().any(|c| c["type"] == STOP))
        .await;
    for n in [2, 3] {
        with.t3().foreign(n, "running", &instance("lia"));
        with.until_still().await;
        assert_eq!(with.status(n), "interrupted");
    }
    with.end().await;
}

/// The central service starts again with a bot paused, and T3 Code let something begin meanwhile.
#[tokio::test]
async fn a_paused_bot_is_still_paused_after_a_kill() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    for bot in [&*pipa, "lia"] {
        with.asks(pause(bot)).await;
        with.owner.write(bot, "wait").await;
    }
    with.server.kill().await;
    with.server = with.two.lab.server().await;
    with.owner = Owner::open(with.server.addr()).await;
    until_reachable(&mut with.owner).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(with.t3().done(SEND), Vec::<Value>::new());
    for bot in [&*pipa, "lia"] {
        assert_eq!(with.owner.does(bot).await, BotActivity::Paused);
        with.asks(resume(bot)).await;
    }
    with.t3().until_asked(2).await;
    with.end().await;
}

/// The promise of a removal: the bot stops in its turn, nothing goes to it again, and its conversation is
/// there to read.
#[tokio::test]
async fn a_bot_removed_in_its_turn_stops_for_good() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.at_work(&pipa).await;
    with.t3().say(1, "m1", "half of", true);
    let half = |read: &[Said]| read.len() == 1;
    with.owner.until_reads(&pipa, half).await;
    let channel = with.owner.channel(&pipa).await;
    with.asks(remove(&pipa)).await;
    with.until_still().await;
    assert_eq!(with.status(1), "interrupted");
    with.two.until_has(&[]).await;
    let state = with.owner.client.state().await;
    assert!(state.bots.iter().all(|bot| bot.bot_id.0 != pipa));
    let page = with.owner.client.page(&channel, None).await;
    let read: Vec<_> = page.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(read, ["one", "two", "three", "half of"]);

    // Whatever begins there after is not on an instance of anyone's: the node took it away.
    assert_eq!(with.t3().state().instances.get(&instance(&pipa)), None);
    assert_eq!(with.t3().done(RESUME), Vec::<Value>::new());
    with.two.talks(&mut with.owner, "lia", "you go on").await;
    with.end().await;
}

/// The bot's instance goes with a pause, and T3 Code may say of its turn that it failed for that before it is
/// told to stop. The owner knows why it ended: nothing says that something went wrong.
#[tokio::test]
async fn a_turn_that_fails_for_the_pause_is_no_failure() {
    let mut with = With::pipa().await;
    with.at_work("lia").await;
    with.t3().hold(STOP, false);
    with.asks(pause("lia")).await;
    with.t3().until(|state| state.holds).await;
    let class = json!({
        "type": "error", "id": "i-failed", "runId": "run-1", "threadId": with.t3().thread(),
        "status": "failed", "failure": { "class": "provider_error", "message": "gone" }
    });
    with.t3().tell("turn-item.updated", class);
    with.t3().run(1, "failed");
    with.until_still().await;
    with.asks(resume("lia")).await;
    with.t3()
        .until(|state| state.done.iter().any(|c| c["type"] == RESUME))
        .await;
    for n in [2, 3] {
        with.t3().run(n, "cancelled");
    }
    with.owner.until_it("lia", BotActivity::Idle).await;
    let said = with.server.stop().await;
    assert!(!said.contains("its turn failed"), "{said}");
}

/// T3 Code never answers the first stop, and did nothing of it. The bot stops all the same, paused and
/// removed.
#[tokio::test]
async fn a_stop_that_got_lost_is_asked_again() {
    let (mut one, mut other) = tokio::join!(With::pipa(), With::pipa());
    let paused = async {
        let pipa = one.pipa.clone();
        one.at_work(&pipa).await;
        one.t3().hold(STOP, false);
        one.asks(pause(&pipa)).await;
        one.until_still().await;
        one.end().await;
    };
    let removed = async {
        let pipa = other.pipa.clone();
        other.at_work(&pipa).await;
        other.t3().hold(STOP, false);
        other.asks(remove(&pipa)).await;
        other.until_still().await;
        other.end().await;
    };
    tokio::join!(paused, removed);
}

/// T3 Code is away as the owner pauses the bot. Its turn ends as soon as it is back.
#[tokio::test]
async fn a_bot_paused_while_t3_code_is_away_is_stopped_once_it_is_back() {
    let mut with = With::pipa().await;
    with.at_work("lia").await;
    with.two.lab.t3.stop().await;
    with.asks(pause("lia")).await;
    with.two.lab.t3.again().await;
    with.until_still().await;
    with.end().await;
}

/// T3 Code is slow with a message that goes to the bot as it was. It never gets there so: it goes to the bot
/// as the owner has it now, and nothing sets the thread back to how the bot was.
#[tokio::test]
async fn a_message_on_its_way_goes_to_the_bot_as_it_is_now() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.has_answered_one(&pipa).await;
    // Something else is put right first, and T3 Code is slow to answer that.
    with.t3().set("titleRenamed", json!(false));
    with.t3().hold("thread.metadata.update", true);
    with.owner.write(&pipa, "two").await;
    with.t3().until(|state| state.holds).await;
    with.asks(asks_first(&pipa)).await;
    // The thread asks first before the message goes on that was on its way to the bot as it was.
    with.t3()
        .until(|state| state.done.iter().any(|c| c["type"] == MODE))
        .await;
    with.t3().answers_held();
    with.t3().until_asked(2).await;
    assert_eq!(with.mode(), "approval-required");
    let set = with.t3().done(MODE);
    assert!(
        set.iter().all(|c| c["runtimeMode"] == "approval-required"),
        "{set:#?}"
    );
    with.end().await;
}

/// T3 Code had the message before the owner changed the bot, and begins its turn after, in the mode the bot
/// had. The turn is stopped, and the next one asks first.
#[tokio::test]
async fn a_turn_that_begins_as_the_bot_was_is_stopped() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.has_answered_one(&pipa).await;
    with.t3().hold(SEND, false);
    with.owner.write(&pipa, "two").await;
    with.t3().until(|state| state.holds).await;
    // The mode cannot be set before the turn is there.
    let thread = with.t3().thread();
    let background = |on: bool| {
        let mut state = with.two.lab.t3.state();
        state.threads.get_mut(&thread).expect("it").background = on;
    };
    background(true);
    let first = asks_first(&pipa);
    assert_eq!(with.owner.client.ask(first).await, ACCEPTED);
    with.two.lab.t3.does_held_in_time().await;
    with.two.lab.t3.run(2, "running");
    with.two.lab.t3.answers_held();
    with.two
        .lab
        .t3
        .until(|state| state.threads[&thread].runs[1]["status"] == "interrupted")
        .await;
    with.t3()
        .until(|state| state.threads[&thread].about["runtimeMode"] == "approval-required")
        .await;
    with.owner.write(&pipa, "three").await;
    assert_eq!(with.t3().until_asked(3).await, ["one", "two", "three"]);
    assert_eq!(with.mode(), "approval-required");
    let said = with.server.stop().await;
    assert!(
        said.contains("in a mode in which it acts without asking you"),
        "{said}"
    );
    clean(with.node.kill().await);
}

/// An edit is no pause: what the bot runs in the background goes on. Who followed the thread before the edit
/// may not take its own end for one, which it did now and then, so the bot is edited many times.
#[tokio::test]
async fn an_edit_stops_nothing_in_the_background() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.has_answered_one(&pipa).await;
    with.background(true);
    for n in 0..40 {
        let acts = if n % 2 == 0 {
            client_contract::Acts::AsksFirst
        } else {
            client_contract::Acts::Directly
        };
        let command = edit(&pipa, |edit| edit.acts = Some(acts));
        with.asks(command).await;
        // The one after it follows the thread by then.
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(with.t3().done(STOP), Vec::<Value>::new());
    with.background(false);
    with.end().await;
}

/// An edit of what the owner reads leaves the bot at its work.
#[tokio::test]
async fn a_bot_renamed_at_its_work_goes_on() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.at_work(&pipa).await;
    with.asks(edit(&pipa, |edit| edit.name = Some(text("Rabiola"))))
        .await;
    with.t3().say(1, "m1", "to one", false);
    with.next(1);
    with.owner
        .until_reads_just(&pipa, &[Said::whole("to one")])
        .await;
    assert_eq!(with.t3().done(STOP), Vec::<Value>::new());
    // It goes by its new name in the next thread it has.
    let thread = with.t3().thread();
    with.t3().delete(&thread);
    with.owner.write(&pipa, "again").await;
    with.t3().until(|state| state.threads.len() == 2).await;
    let made = with.t3().done("thread.create");
    assert_eq!(made[1]["title"], "Rabiola");
    with.end().await;
}

// ---------- a turn stopped for its mode ----------

/// Every command the thread took of these kinds, in order: a mode by its name, a message by its words.
fn steps(state: &t3::State) -> Vec<String> {
    let step = |c: &Value| {
        let what = match c["type"].as_str()? {
            MODE => &c["runtimeMode"],
            SEND => &c["text"],
            kind @ (STOP | RESUME) => return Some(kind.to_owned()),
            _ => return None,
        };
        Some(what.as_str()?.to_owned())
    };
    state.done.iter().filter_map(step).collect()
}

impl With {
    /// The message "two" lands in T3 Code after the owner has the bot ask first, and before T3 Code lets the
    /// mode be set. Its turn stands as `status`. With `behind`, "three" of another client waits behind it. T3
    /// Code never answers the next command of `hold`, which takes effect or not.
    pub async fn two_lands_late(
        &mut self,
        bot: &str,
        status: &str,
        behind: bool,
        hold: Option<(&str, bool)>,
    ) {
        self.has_answered_one(bot).await;
        self.t3().hold(SEND, false);
        self.owner.write(bot, "two").await;
        self.t3().until(|state| state.holds).await;
        self.background(true);
        self.asks(asks_first(bot)).await;
        self.t3().does_held_in_time().await;
        // T3 Code hears nothing between these.
        if behind {
            let own = json!({
                "type": SEND, "messageId": "three", "text": "three",
                "modelSelection": { "instanceId": instance(bot), "model": "model-fast" }
            });
            self.t3().other("c3", own).expect("taken");
        }
        self.t3().run(2, status);
        if let Some((kind, applied)) = hold {
            // The first that would set the mode waits behind the message, and is refused for its turn.
            let after = usize::from(kind == MODE);
            self.t3().hold_after(after, kind, applied);
        }
        self.t3().answers_held();
    }

    pub fn background(&self, on: bool) {
        let thread = self.t3().thread();
        let mut state = self.t3().state();
        state.threads.get_mut(&thread).expect("it").background = on;
    }

    async fn until_steps(&self, last: &[&str]) {
        self.t3()
            .until(|state| {
                steps(state).ends_with(&last.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>())
            })
            .await;
    }
}

/// T3 Code leaves the message without an answer for so long that the gate makes it void, for the mode that waits
/// behind it. The message goes again, once and in the right mode, and the first does nothing when T3 Code comes
/// to it.
#[tokio::test]
async fn a_message_made_void_for_the_mode_behind_it_goes_again() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.has_answered_one(&pipa).await;
    with.t3().hold(SEND, false);
    with.owner.write(&pipa, "two").await;
    with.t3().until(|state| state.holds).await;
    with.asks(asks_first(&pipa)).await;
    with.until_steps(&["one", "approval-required", "two"]).await;
    let why = with.t3().tries_held().expect_err("it is void");
    assert!(why.contains("was previously rejected"), "{why}");
    with.t3().run(2, "completed");
    with.owner.write(&pipa, "three").await;
    assert_eq!(with.t3().until_asked(3).await, ["one", "two", "three"]);
    with.end().await;
}

/// The provider got nothing of the message, so it goes again, once and in the right mode.
#[tokio::test]
async fn a_message_stopped_before_its_turn_began_goes_again() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.two_lands_late(&pipa, "starting", false, None).await;
    with.until_steps(&["two", STOP, "approval-required", "two"])
        .await;
    let sent = with.t3().done(SEND);
    assert_ne!(sent[1]["messageId"], sent[2]["messageId"]);
    with.owner.until_it(&pipa, BotActivity::Thinking).await;
    with.t3().run(3, "running");
    with.t3().say(3, "m3", "to two", false);
    with.t3().run(3, "completed");
    with.owner
        .until_reads_just(&pipa, &[Said::whole("to two")])
        .await;
    with.owner.until_it(&pipa, BotActivity::Done).await;
    with.owner.write(&pipa, "three").await;
    assert_eq!(
        with.t3().until_asked(4).await,
        ["one", "two", "two", "three"]
    );
    with.end().await;
}

/// What the owner writes meanwhile goes behind it.
#[tokio::test]
async fn a_new_message_waits_for_the_one_that_goes_again() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    // T3 Code is slow to say that it set the mode.
    with.two_lands_late(&pipa, "starting", false, Some((MODE, true)))
        .await;
    with.t3().until(|state| state.holds).await;
    with.owner.write(&pipa, "three").await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    with.t3().answers_held();
    let all = with.t3().until_asked(4).await;
    assert_eq!(all, ["one", "two", "two", "three"]);
    with.end().await;
}

/// The provider may have the message, so it never goes again, and the app says that the task was cut.
#[tokio::test]
async fn a_message_stopped_in_its_turn_is_told_as_cut_and_never_goes_again() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.two_lands_late(&pipa, "running", false, None).await;
    with.until_steps(&["two", STOP, "approval-required"]).await;
    with.owner.until_it(&pipa, BotActivity::Error).await;
    // Also after a start of the program.
    with.server.kill().await;
    with.server = with.two.lab.server().await;
    with.owner = Owner::open(with.server.addr()).await;
    with.owner.until_it(&pipa, BotActivity::Error).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(with.t3().done(SEND).len(), 2);
    with.end().await;
}

/// The owner resumes a bot with messages held in T3 Code, and has it ask first while that is on its way. No
/// message is lost, and none begins as the bot was.
#[tokio::test]
async fn what_waited_as_the_bot_was_resumed_and_edited_is_all_answered() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.at_work(&pipa).await;
    with.asks(pause(&pipa)).await;
    with.until_still().await;
    with.t3().hold(RESUME, false);
    with.asks(resume(&pipa)).await;
    with.t3().until(|state| state.holds).await;
    with.background(true);
    with.asks(asks_first(&pipa)).await;
    with.t3().does_held_in_time().await;
    with.until_steps(&[STOP, "approval-required", "two"]).await;
    // The second turn never began. The third waits, and goes on behind what went again.
    assert_eq!(with.status(2), "interrupted");
    assert_eq!(with.status(3), "queued");
    let thread = with.t3().thread();
    assert_ne!(
        with.t3().state().threads[&thread].runs[2]["queueHeld"],
        true
    );
    with.end().await;
}

/// The turn that was stopped had begun: what waited behind it goes on by itself.
#[tokio::test]
async fn what_waits_behind_a_turn_that_was_cut_goes_on() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.two_lands_late(&pipa, "running", true, None).await;
    with.until_steps(&[STOP, "approval-required", RESUME]).await;
    assert_eq!(with.status(2), "interrupted");
    assert_eq!(with.t3().done(SEND).len(), 3);
    let said = with.server.stop().await;
    assert!(!said.contains("T3 Code holds a message"), "{said}");
    clean(with.node.kill().await);
}

/// What waited begins after the message that went again, though T3 Code told of it before. When it is stopped
/// for its mode too, it is that turn which the app tells about.
#[tokio::test]
async fn what_waited_is_told_as_cut_after_a_message_that_went_again() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.two_lands_late(&pipa, "starting", true, None).await;
    with.until_steps(&["approval-required", "two"]).await;
    with.t3().run(4, "running");
    with.background(true);
    with.t3().run(4, "completed");
    // Somebody changes the mode in T3 Code just before the turn begins.
    with.t3().set("runtimeMode", json!("full-access"));
    with.t3().run(3, "running");
    with.until_steps(&[STOP, "approval-required"]).await;
    assert_eq!(with.status(3), "interrupted");
    with.owner.until_it(&pipa, BotActivity::Error).await;
    with.end().await;
}

/// Somebody stopped a turn before it began, in T3 Code's own app. That is theirs: nothing goes again.
#[tokio::test]
async fn a_turn_that_somebody_else_stopped_does_not_go_again() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.asks(asks_first(&pipa)).await;
    with.at_work(&pipa).await;
    with.t3().run(1, "completed");
    with.t3().run(2, "starting");
    with.t3()
        .other("theirs", json!({ "type": STOP }))
        .expect("taken");
    for _ in 0..2 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(with.t3().done(SEND).len(), 3);
        assert_eq!(with.t3().done(RESUME), Vec::<Value>::new());
        with.server.kill().await;
        with.server = with.two.lab.server().await;
    }
    with.end().await;
}

/// T3 Code took the stop and is slow to say so. What the owner writes meanwhile goes behind the message that
/// goes again.
#[tokio::test]
async fn a_new_message_waits_while_the_stop_is_not_answered() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.two_lands_late(&pipa, "starting", false, Some((STOP, true)))
        .await;
    with.t3().until(|state| state.holds).await;
    with.owner.write(&pipa, "three").await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    with.t3().answers_held();
    let all = with.t3().until_asked(4).await;
    assert_eq!(all, ["one", "two", "two", "three"]);
    with.end().await;
}

/// The turn is over by itself, or by somebody else, before the stop for it is there. The stop then ends the
/// next one, which had not begun: that message goes again.
#[tokio::test]
async fn a_stop_that_comes_late_loses_nothing_of_the_next_turn() {
    for by_somebody in [true, false] {
        let mut with = With::pipa().await;
        let pipa = with.pipa.clone();
        with.two_lands_late(&pipa, "running", true, Some((STOP, false)))
            .await;
        with.t3().until(|state| state.holds).await;
        if by_somebody {
            let end = json!({ "type": "run.interrupt", "runId": "run-2" });
            with.t3().other("theirs", end).expect("taken");
        } else {
            with.t3().run(2, "completed");
            with.t3().run(3, "starting");
        }
        assert_eq!(with.status(3), "starting");
        with.t3().does_held();
        with.t3().answers_held();
        with.until_steps(&[STOP, "approval-required", "three"])
            .await;
        assert_eq!(with.t3().done(SEND).len(), 4);
        with.end().await;
    }
}

/// The stop for a turn came once that was over, and ended none. What the owner stops later is theirs, and does
/// not go again.
#[tokio::test]
async fn what_the_owner_stops_after_a_stop_that_came_late_does_not_go_again() {
    for by_somebody in [true, false] {
        let mut with = With::pipa().await;
        let pipa = with.pipa.clone();
        with.two_lands_late(&pipa, "running", false, Some((STOP, false)))
            .await;
        with.t3().until(|state| state.holds).await;
        if by_somebody {
            let end = json!({ "type": "run.interrupt", "runId": "run-2" });
            with.t3().other("theirs", end).expect("taken");
        } else {
            with.t3().run(2, "completed");
        }
        with.t3().does_held();
        with.t3().answers_held();
        with.until_steps(&[STOP, "approval-required"]).await;
        with.owner.write(&pipa, "later").await;
        with.t3().until_asked(3).await;
        with.t3().run(3, "starting");
        with.t3()
            .other("theirs too", json!({ "type": STOP }))
            .expect("taken");
        for _ in 0..2 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            assert_eq!(with.t3().done(SEND).len(), 3);
            with.server.kill().await;
            with.server = with.two.lab.server().await;
        }
        with.end().await;
    }
}

/// T3 Code can take a stop and not reach the provider. The turn would go on in the wrong mode.
#[tokio::test]
async fn a_turn_that_goes_on_after_its_stop_is_stopped_again() {
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    with.t3().state().undo.insert(STOP.into(), 1);
    with.two_lands_late(&pipa, "running", false, None).await;
    with.until_steps(&["two", STOP, STOP, "approval-required"])
        .await;
    assert_eq!(with.status(2), "interrupted");
    with.end().await;
}

/// The program is killed at each command of the way back, before the command took effect.
#[tokio::test]
async fn a_kill_before_a_step_of_the_way_back_loses_and_doubles_nothing() {
    killed_at_each_step(false).await;
}

/// The same, once the command took effect and before T3 Code said so.
#[tokio::test]
async fn a_kill_after_a_step_of_the_way_back_loses_and_doubles_nothing() {
    killed_at_each_step(true).await;
}

async fn killed_at_each_step(applied: bool) {
    for kind in [STOP, MODE, SEND] {
        killed_on_the_way_back(kind, applied, false).await;
    }
    for kind in [STOP, MODE, RESUME] {
        killed_on_the_way_back(kind, applied, true).await;
    }
}

async fn killed_on_the_way_back(kind: &'static str, applied: bool, began: bool) {
    let what = format!("{kind}, applied: {applied}, began: {began}");
    let mut with = With::pipa().await;
    let pipa = with.pipa.clone();
    let status = if began { "running" } else { "starting" };
    with.two_lands_late(&pipa, status, true, Some((kind, applied)))
        .await;
    with.t3().until(|state| state.holds).await;
    with.server.kill().await;
    with.server = with.two.lab.server().await;
    let thread = with.t3().thread();
    let goes = |state: &t3::State| {
        let sent = steps(state).iter().filter(|step| *step == "two").count();
        let held = &state.threads[&thread].runs[2]["queueHeld"];
        *held == false && sent == if began { 1 } else { 2 }
    };
    with.t3().until(goes).await;
    // Time to do something twice.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let did = steps(&with.t3().state());
    let sent = did.iter().filter(|step| *step == "two").count();
    assert_eq!(sent, if began { 1 } else { 2 }, "{what}: {did:?}");
    let last = if began { RESUME } else { "two" };
    assert_eq!(
        did.last().map(String::as_str),
        Some(last),
        "{what}: {did:?}"
    );
    assert_eq!(did[did.len() - 2], "approval-required", "{what}: {did:?}");
    assert_eq!(
        did.iter().filter(|step| *step == STOP).count(),
        1,
        "{what}: {did:?}"
    );
    clean(with.server.stop().await);
    clean(with.node.kill().await);
}
