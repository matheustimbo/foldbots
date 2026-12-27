//! What the service hears of the turns it asked for, and what it asks of them: a new try, and that one ends.
//! The connector runs whole, and the test hears in the service's place.

use std::sync::Mutex;

use central::engine::{Body, GoOn, Refused, Report, Step, Turn, TurnEnd};
use client_contract::{ChannelId, MessageId};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use t3_adapter::central::Hears;

use super::changing::id;
use super::*;

const SEND: &str = "message.dispatch";
const INTERRUPT: &str = "run.interrupt";
const TAKE_BACK: &str = "queued-run.cancel";
const STOP: &str = "thread.stop";
const KEEP: &str = "thread.metadata.update";

/// What was told of the turns, and those it did not hear the end of.
#[derive(Debug, Default)]
pub struct Ear {
    heard: Mutex<Vec<Report>>,
    open: Mutex<Vec<Turn>>,
}

impl Hears for Ear {
    fn report<'a>(&'a self, _: &'a BotId, report: Report) -> BoxFuture<'a, Result<(), Refused>> {
        self.heard.lock().expect("a lock").push(report);
        std::future::ready(Ok(())).boxed()
    }

    fn open_turns<'a>(
        &'a self,
        bot: &'a BotId,
        _: &'a ChannelId,
    ) -> BoxFuture<'a, Result<Vec<Turn>, Refused>> {
        let open = self.open.lock().expect("a lock").clone();
        let open = if bot.0 == "lia" { open } else { Vec::new() };
        std::future::ready(Ok(open)).boxed()
    }
}

/// The two services over the stand-in T3 Code, and who hears of the turns.
struct With {
    lab: Lab,
    inside: Inside,
    owner: Owner,
    ear: Arc<Ear>,
}

impl With {
    async fn new() -> Self {
        let lab = Lab::new().await;
        let ear = Arc::new(Ear::default());
        let inside = Inside::heard(&lab, "node.json", Some(ear.clone())).await;
        let mut owner = Owner::open(inside.central.addr()).await;
        owner.until_it("lia", BotActivity::Idle).await;
        Self {
            lab,
            inside,
            owner,
            ear,
        }
    }

    /// The owner writes, and the turn it begins.
    async fn write(&mut self, words: &str) -> Turn {
        let sent = self.lab.t3.done(SEND).len();
        self.owner.write("lia", words).await;
        self.lab.t3.until_asked(sent + 1).await;
        let message = self.owner.wrote("lia", words).await;
        Turn::first(MessageId(message))
    }

    async fn deliver(&mut self, body: Body) -> Result<(), EngineError> {
        let bot = id("lia");
        let delivery = Delivery { id: 1, bot, body };
        owner::soon(self.inside.engine.deliver(delivery)).await
    }

    async fn stop(&mut self, turn: &Turn) {
        let channel = ch(&self.owner.channel("lia").await);
        let turn = turn.clone();
        let stop = Body::Stop { channel, turn };
        // The service hands it over until it is taken.
        owner::soon(async {
            while self.deliver(stop.clone()).await.is_err() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
    }

    /// What is told, once it is these and no more.
    async fn hears(&self, told: &[Report]) {
        let heard = || self.ear.heard.lock().expect("a lock").clone();
        let until = tokio::time::Instant::now() + Duration::from_secs(20);
        while heard().len() < told.len() && tokio::time::Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(heard(), told);
        self.ear.heard.lock().expect("a lock").clear();
    }

    /// T3 Code starts again, and does this meanwhile.
    async fn restart(&mut self, meanwhile: impl FnOnce(&T3)) {
        self.lab.t3.stop().await;
        self.owner.until_it("lia", BotActivity::Paused).await;
        meanwhile(&self.lab.t3);
        self.lab.t3.again().await;
    }

    async fn end(self) {
        self.inside.central.stop().await;
    }
}

fn began(turn: &Turn) -> Report {
    Report::Began { turn: turn.clone() }
}

fn ended(turn: &Turn, how: TurnEnd) -> Report {
    let turn = turn.clone();
    Report::Ended { turn, how }
}

/// The bot gives its steps in the first turn of this thread.
fn gives_steps(thread: &str) -> Value {
    json!({
        "type": "dynamic_tool", "id": "a", "threadId": thread, "runId": "run-1",
        "status": "completed", "toolName": "mcp__foldbots__task_steps",
        "input": { "title": "Links", "steps": [{ "text": "Read", "done": true }] }
    })
}

fn given(turn: &Turn) -> Report {
    Report::Steps {
        turn: turn.clone(),
        title: "Links".into(),
        steps: vec![central::engine::GivenStep {
            text: "Read".into(),
            done: true,
        }],
    }
}

#[tokio::test]
async fn a_turn_is_told_from_its_beginning_to_its_end_with_its_steps() {
    let mut with = With::new().await;
    let turn = with.write("go").await;
    let t3 = &with.lab.t3;
    t3.run(1, "running");
    with.hears(&[began(&turn)]).await;
    t3.tell("turn-item.updated", gives_steps(&t3.thread()));
    with.hears(&[given(&turn)]).await;
    with.lab.t3.say(1, "m1", "done", false);
    with.lab.t3.run(1, "completed");
    with.hears(&[ended(&turn, TurnEnd::Completed)]).await;
    // What the bot wrote is there by the time it is over.
    assert_eq!(with.owner.reads("lia").await, [Said::whole("done")]);
    with.end().await;
}

/// The service did not hear the end of a turn that was over while this program was off. It heard that of
/// another, which is not told again.
#[tokio::test]
async fn a_start_of_the_program_tells_what_ended_meanwhile() {
    let mut with = With::new().await;
    let first = with.write("one").await;
    with.lab.t3.run(1, "completed");
    with.hears(&[began(&first), ended(&first, TurnEnd::Completed)])
        .await;
    let second = with.write("two").await;
    with.lab.t3.run(2, "running");
    with.hears(&[began(&second)]).await;
    *with.inside.engine.0.write().await = None;
    with.lab.t3.run(2, "completed");
    *with.ear.open.lock().expect("a lock") = vec![second.clone()];
    with.inside
        .engine_heard(&with.lab, Some(with.ear.clone()))
        .await;
    with.hears(&[began(&second), ended(&second, TurnEnd::Completed)])
        .await;
    with.end().await;
}

/// T3 Code is started again in a turn, and goes on with it by itself; with a question open, whose answer goes
/// on with it; and before a turn began, which it holds. Each is one turn with one end.
#[tokio::test]
async fn a_restart_of_t3_code_leaves_each_turn_one_end() {
    let mut with = With::new().await;
    let turn = with.write("go").await;
    with.lab.t3.run(1, "running");
    with.hears(&[began(&turn)]).await;
    let own = instance("lia");
    with.restart(|t3| {
        t3.cut("cancelled");
        let next = json!({ "providerInstanceId": own, "restartContinuationOfRunId": "run-1" });
        t3.foreign_run(2, "running", next);
    })
    .await;
    with.owner.until_it("lia", BotActivity::Working).await;
    with.lab.t3.run(2, "completed");
    with.hears(&[ended(&turn, TurnEnd::Completed)]).await;

    let turn = with.write("and this").await;
    let waits = with.write("then that").await;
    let hold = json!({ "providerInstanceId": own, "queueHeld": true });
    with.lab.t3.run(3, "running");
    with.hears(&[began(&turn)]).await;
    with.restart(|t3| {
        t3.run(3, "completed");
        let thread = t3.thread();
        let mut run = t3.state().threads[&thread].runs[3].clone();
        run["queueHeld"] = hold["queueHeld"].clone();
        t3.tell("run.updated", run);
    })
    .await;
    with.hears(&[
        ended(&turn, TurnEnd::Completed),
        ended(&waits, TurnEnd::Held),
    ])
    .await;
    assert_eq!(with.deliver(Body::Resumed).await, Ok(()));
    with.lab.t3.run(4, "completed");
    with.hears(&[began(&waits), ended(&waits, TurnEnd::Completed)])
        .await;
    with.end().await;
}

#[tokio::test]
async fn the_answer_after_a_restart_goes_on_with_the_turn_that_asked() {
    let mut with = With::new().await;
    let turn = with.write("go").await;
    with.lab.t3.run(1, "running");
    with.lab.raise_question("q");
    let question = with.owner.asked("lia").await;
    with.restart(|t3| t3.cut("cancelled")).await;
    with.owner.until_it("lia", BotActivity::Asking).await;
    with.hears(&[began(&turn)]).await;
    let red = vec![owner::requests::picks(&["Red"])];
    with.owner.replies(&question, red).await;
    with.lab
        .t3
        .until(|state| {
            let mut threads = state.threads.values();
            threads.any(|thread| thread.runs.len() == 2)
        })
        .await;
    with.lab.t3.run(2, "completed");
    with.hears(&[ended(&turn, TurnEnd::Completed)]).await;
    with.end().await;
}

/// With the owner's setting for it, T3 Code goes on by itself once the limit is over. Until then the
/// service hears that it waits, and not that it is over, or the service would send a second try.
#[tokio::test]
async fn a_turn_that_t3_code_goes_on_with_after_the_limit_has_one_end() {
    let mut with = With::new().await;
    let turn = with.write("go").await;
    let t3 = &with.lab.t3;
    t3.run(1, "running");
    with.hears(&[began(&turn)]).await;
    t3.tell("turn-item.updated", gives_steps(&t3.thread()));
    with.hears(&[given(&turn)]).await;
    let resets = "2026-12-22T05:00:00.000Z";
    let plan = json!({ "runId": "run-1", "resetAt": resets, "autoResume": true });
    t3.set("limitRecovery", plan);
    let why = json!({
        "type": "error", "id": "why", "threadId": t3.thread(), "runId": "run-1",
        "status": "failed", "failure": { "class": "usage_limit", "message": "words" }
    });
    t3.tell("turn-item.updated", why);
    t3.run(1, "failed");
    let waits = ended(&turn, TurnEnd::LimitHeld);
    with.hears(std::slice::from_ref(&waits)).await;
    with.owner.until_it("lia", BotActivity::RateLimited).await;
    // After a start of this program it still waits, and nothing says that it went on.
    *with.inside.engine.0.write().await = None;
    *with.ear.open.lock().expect("a lock") = vec![turn.clone()];
    with.inside
        .engine_heard(&with.lab, Some(with.ear.clone()))
        .await;
    with.hears(&[given(&turn), waits]).await;
    let own = instance("lia");
    let next = json!({ "providerInstanceId": own, "usageLimitContinuationOfRunId": "run-1" });
    with.lab.t3.foreign_run(2, "running", next);
    with.hears(&[began(&turn), given(&turn)]).await;
    with.owner.until_it("lia", BotActivity::Working).await;
    with.lab.t3.run(2, "completed");
    with.hears(&[ended(&turn, TurnEnd::Completed)]).await;
    with.end().await;
}

/// A new try goes as a message of its own, once however often it is handed over, and never as the request.
#[tokio::test]
async fn a_new_try_goes_once_and_says_what_was_done() {
    let mut with = With::new().await;
    let first = with.write("tidy the notes").await;
    with.lab.t3.run(1, "running");
    with.lab.t3.run(1, "interrupted");
    with.hears(&[began(&first), ended(&first, TurnEnd::Stopped)])
        .await;
    let turn = Turn {
        message: first.message.clone(),
        attempt: 2,
    };
    let task = GoOn {
        channel: ch(&with.owner.channel("lia").await),
        turn: turn.clone(),
        request: "tidy the notes".into(),
        steps: vec![Step {
            text: "Read".into(),
            done: true,
        }],
    };
    for _ in 0..2 {
        assert_eq!(with.deliver(Body::GoOn(task.clone())).await, Ok(()));
    }
    let asked = with.lab.t3.until_asked(2).await;
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked[1].contains("> done: Read\n"), "{}", asked[1]);
    assert!(asked[1].ends_with("What your owner asked:\n\ntidy the notes"));
    with.lab.t3.run(2, "running");
    with.lab.t3.run(2, "completed");
    with.hears(&[began(&turn), ended(&turn, TurnEnd::Completed)])
        .await;
    with.end().await;
}

/// The turn under way is interrupted, and one that waits is taken back, each alone.
#[tokio::test]
async fn a_stop_ends_its_own_turn_and_no_other() {
    let mut with = With::new().await;
    let runs = with.write("one").await;
    with.lab.t3.run(1, "running");
    with.hears(&[began(&runs)]).await;
    let waits = with.write("two").await;
    let stays = with.write("three").await;
    with.stop(&waits).await;
    with.hears(&[ended(&waits, TurnEnd::Stopped)]).await;
    let taken = with.lab.t3.done(TAKE_BACK);
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0]["runId"], "run-2");
    assert_eq!(with.lab.t3.done(INTERRUPT).len(), 0);
    with.stop(&runs).await;
    let ended_it = with.lab.t3.done(INTERRUPT);
    assert_eq!(ended_it.len(), 1);
    assert_eq!(ended_it[0]["runId"], "run-1");
    with.hears(&[ended(&runs, TurnEnd::Stopped)]).await;
    with.lab.t3.run(3, "completed");
    with.hears(&[began(&stays), ended(&stays, TurnEnd::Completed)])
        .await;
    // To one that is over, and to one that never was, it changes nothing.
    with.stop(&stays).await;
    with.stop(&Turn::first(MessageId("never".into()))).await;
    let ends = with.lab.t3.done(TAKE_BACK).len() + with.lab.t3.done(INTERRUPT).len();
    assert_eq!(ends, 2);
    with.end().await;
}

/// The owner stopped a turn that a restart had cut, before T3 Code went on with it.
#[tokio::test]
async fn a_stopped_turn_does_not_go_on_after_a_restart() {
    let mut with = With::new().await;
    let turn = with.write("go").await;
    with.lab.t3.run(1, "running");
    with.hears(&[began(&turn)]).await;
    with.restart(|t3| t3.cut("cancelled")).await;
    with.owner.until_it("lia", BotActivity::Idle).await;
    with.stop(&turn).await;
    with.hears(&[ended(&turn, TurnEnd::Stopped)]).await;
    let turn = with.write("again").await;
    with.lab.t3.run(2, "running");
    with.hears(&[began(&turn)]).await;
    with.lab.t3.hold(INTERRUPT, false);
    let channel = ch(&with.owner.channel("lia").await);
    let stop = Body::Stop {
        channel,
        turn: turn.clone(),
    };
    let engine = with.inside.engine.clone();
    let bot = id("lia");
    let delivery = Delivery {
        id: 2,
        bot,
        body: stop,
    };
    let asked = tokio::spawn(async move { engine.deliver(delivery).await });
    with.lab.t3.until(|state| state.is_held()).await;
    let own = instance("lia");
    with.restart(|t3| {
        t3.cut("cancelled");
        let next = json!({ "providerInstanceId": own, "restartContinuationOfRunId": "run-2" });
        t3.foreign_run(3, "running", next);
    })
    .await;
    asked.await.expect("no panic").ok();
    let of_three = |state: &t3::State| {
        let mut done = state.done.iter();
        done.any(|c| c["type"] == INTERRUPT && c["runId"] == "run-3")
    };
    with.lab.t3.until(of_three).await;
    with.hears(&[ended(&turn, TurnEnd::Stopped)]).await;
    with.end().await;
}

#[tokio::test]
async fn a_turn_in_a_deleted_thread_is_cut() {
    let mut with = With::new().await;
    let turn = with.write("go").await;
    with.lab.t3.run(1, "running");
    with.hears(&[began(&turn)]).await;
    let thread = with.lab.t3.thread();
    with.lab.t3.delete(&thread);
    with.hears(&[ended(&turn, TurnEnd::Cut)]).await;
    with.end().await;
}

/// What T3 Code says of the first turn when it meets the usage limit.
fn meets_the_limit(t3: &T3) {
    let why = json!({
        "type": "error", "id": "why", "threadId": t3.thread(), "runId": "run-1", "status": "failed",
        "failure": { "class": "usage_limit", "message": "words", "resetAt": RESETS }
    });
    t3.tell("turn-item.updated", why);
    t3.run(1, "failed");
}

const RESETS: &str = "2026-12-22T05:00:00.000Z";

/// T3 Code is to go on with the first turn once the limit is over.
fn plans_to_go_on(t3: &T3) {
    let plan = json!({ "runId": "run-1", "resetAt": RESETS, "autoResume": true });
    t3.set("limitRecovery", plan);
}

/// The owner stops a turn that waits for the usage limit. T3 Code would go on with it by itself, now or once it
/// planned to, so it is told not to before the turn is said to be stopped.
#[tokio::test]
async fn a_turn_stopped_at_the_limit_is_not_gone_on_with() {
    for planned in [true, false] {
        let mut with = With::new().await;
        let turn = with.write("go").await;
        with.lab.t3.run(1, "running");
        with.hears(&[began(&turn)]).await;
        if planned {
            plans_to_go_on(&with.lab.t3);
        }
        meets_the_limit(&with.lab.t3);
        if planned {
            with.hears(&[ended(&turn, TurnEnd::LimitHeld)]).await;
        } else {
            with.owner.until_it("lia", BotActivity::Error).await;
        }
        let channel = ch(&with.owner.channel("lia").await);
        let refusals = vec!["not now".to_owned()];
        with.lab.t3.state().refuse.insert(KEEP.into(), refusals);
        let stop = Body::Stop {
            channel,
            turn: turn.clone(),
        };
        // Where T3 Code has no plan yet and takes none, it makes none either.
        assert_eq!(with.deliver(stop).await.is_err(), planned);
        if planned {
            with.hears(&[]).await;
            tokio::time::sleep(Duration::from_secs(3)).await;
            with.stop(&turn).await;
            let told = with.lab.t3.done(KEEP);
            let plan = json!({ "runId": "run-1", "resetAt": RESETS, "autoResume": false });
            assert_eq!(told.len(), 1, "{told:?}");
            assert_eq!(told[0]["limitRecovery"], plan);
        } else {
            assert_eq!(with.lab.t3.refused(KEEP), 1);
        }
        with.hears(&[ended(&turn, TurnEnd::Stopped)]).await;
        with.end().await;
    }
}

/// The owner stops a turn that a restart of T3 Code cut, before T3 Code goes on with it by itself.
#[tokio::test]
async fn a_turn_stopped_after_a_restart_is_not_gone_on_with() {
    let mut with = With::new().await;
    let turn = with.write("go").await;
    with.lab.t3.run(1, "running");
    with.hears(&[began(&turn)]).await;
    with.restart(|t3| t3.cut("cancelled")).await;
    with.owner.until_it("lia", BotActivity::Idle).await;
    assert_eq!(with.lab.t3.done(STOP).len(), 0);
    with.stop(&turn).await;
    assert_eq!(with.lab.t3.done(STOP).len(), 1);
    with.hears(&[ended(&turn, TurnEnd::Stopped)]).await;
    with.end().await;
}

/// A bot leaves a channel where nothing runs, and T3 Code is to go on there by itself.
#[tokio::test]
async fn a_bot_that_left_is_not_gone_on_with() {
    for limit in [true, false] {
        let mut with = With::new().await;
        let turn = with.write("go").await;
        with.lab.t3.run(1, "running");
        with.hears(&[began(&turn)]).await;
        if limit {
            plans_to_go_on(&with.lab.t3);
            meets_the_limit(&with.lab.t3);
            with.hears(&[ended(&turn, TurnEnd::LimitHeld)]).await;
        } else {
            with.restart(|t3| t3.cut("cancelled")).await;
            with.owner.until_it("lia", BotActivity::Idle).await;
        }
        let channel = ch(&with.owner.channel("lia").await);
        assert_eq!(with.deliver(Body::Left { channel }).await, Ok(()));
        assert_eq!(with.lab.t3.done(STOP).len(), 1);
        with.end().await;
    }
}

/// A new try is on its way when the connection goes, and T3 Code never gets it. While it may still get it, its
/// stop is not taken. Then it is.
#[tokio::test]
async fn a_stop_is_taken_of_a_try_that_never_arrived_and_of_no_other() {
    let mut with = With::new().await;
    let first = with.write("go").await;
    with.lab.t3.run(1, "completed");
    with.hears(&[began(&first), ended(&first, TurnEnd::Completed)])
        .await;
    let turn = Turn {
        message: first.message.clone(),
        attempt: 2,
    };
    let channel = ch(&with.owner.channel("lia").await);
    let task = GoOn {
        channel: channel.clone(),
        turn: turn.clone(),
        request: "go".into(),
        steps: vec![],
    };
    with.lab.t3.hold(SEND, false);
    let engine = with.inside.engine.clone();
    let (bot, body) = (id("lia"), Body::GoOn(task));
    let sending = tokio::spawn(async move { engine.deliver(Delivery { id: 9, bot, body }).await });
    with.lab.t3.until(|state| state.is_held()).await;
    let stop = Body::Stop {
        channel,
        turn: turn.clone(),
    };
    assert!(with.deliver(stop).await.is_err());
    with.restart(|_| {}).await;
    assert!(sending.await.expect("no panic").is_err());
    with.stop(&turn).await;
    // It comes after all, and ends.
    with.lab.t3.does_held();
    let taken_back = |state: &t3::State| state.done.iter().any(|c| c["type"] == TAKE_BACK);
    with.lab.t3.until(taken_back).await;
    with.end().await;
}

/// The thread is deleted while there is no connection to T3 Code. What it had is cut, what it did not get yet is
/// left to come, and a stop is taken.
#[tokio::test]
async fn a_thread_deleted_while_away_cuts_the_turns_it_had() {
    let mut with = With::new().await;
    let turn = with.write("go").await;
    with.lab.t3.run(1, "running");
    with.hears(&[began(&turn)]).await;
    let waits = Turn::first(MessageId("not handed over".into()));
    *with.ear.open.lock().expect("a lock") = vec![turn.clone(), waits];
    let thread = with.lab.t3.thread();
    with.restart(|t3| t3.delete(&thread)).await;
    with.hears(&[ended(&turn, TurnEnd::Cut)]).await;
    // The next look says it no second time.
    tokio::time::sleep(Duration::from_secs(6)).await;
    with.hears(&[]).await;
    with.stop(&turn).await;
    // After a start of this program too.
    *with.inside.engine.0.write().await = None;
    with.inside
        .engine_heard(&with.lab, Some(with.ear.clone()))
        .await;
    with.hears(&[ended(&turn, TurnEnd::Cut)]).await;
    with.end().await;
}
