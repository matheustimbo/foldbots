//! What the service hears of the turns it asked for, and what it asks of them: a new try, and that one ends.
//! The connector runs whole, and the test hears in the service's place.

use std::sync::Mutex;

use central::engine::{Body, GoOn, Moved, Refused, Report, Seat, Step, Turn, TurnEnd};
use client_contract::{ChannelId, FolderPath, MessageId};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use t3_adapter::central::Hears;

use super::changing::id;
use super::joined::{Two, told};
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
        self.heard.lock().expect("a lock").push(timeless(report));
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

/// The same without when the bot came to it, which is T3 Code's to say.
fn timeless(mut report: Report) -> Report {
    if let Report::Began { at, .. } | Report::Steps { at, .. } | Report::Ended { at, .. } =
        &mut report
    {
        *at = None;
    }
    report
}

impl Ear {
    /// What is told, once it is these and no more.
    async fn hears(&self, told: &[Report]) {
        let heard = || self.heard.lock().expect("a lock").clone();
        let until = tokio::time::Instant::now() + Duration::from_secs(20);
        while heard().len() < told.len() && tokio::time::Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(heard(), told);
        self.heard.lock().expect("a lock").clear();
    }

    /// These are the turns whose end was not heard.
    fn waits_for(&self, turns: &[&Turn]) {
        *self.open.lock().expect("a lock") = turns.iter().copied().cloned().collect();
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
        self.ear.hears(told).await;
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
    Report::Began {
        turn: turn.clone(),
        at: None,
    }
}

fn ended(turn: &Turn, how: TurnEnd) -> Report {
    let turn = turn.clone();
    Report::Ended {
        turn,
        at: None,
        how,
    }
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
        at: None,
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
    // Once more, for the service to know since when the bot is at it.
    with.hears(&[began(&turn)]).await;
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
    let sent = with.lab.t3.done(SEND).pop().expect("the answer");
    assert_eq!(sent["text"], "Which color?\nRed");
    with.lab.t3.run(2, "completed");
    with.hears(&[began(&turn), ended(&turn, TurnEnd::Completed)])
        .await;
    with.end().await;
}

/// The turn that an answer begins goes on with the one that asked, also when that one still runs, and for a
/// program that starts only after the answer went. Of a long thread T3 Code no longer says who asked.
#[tokio::test]
async fn a_turn_an_answer_began_is_the_one_that_asked() {
    for case in ["runs", "starts", "starts in a long thread"] {
        let mut with = With::new().await;
        let turn = with.write("go").await;
        with.lab.t3.run(1, "running");
        with.lab.raise_question("q");
        let question = with.owner.asked("lia").await;
        with.restart(|t3| {
            t3.cut("cancelled");
            if case == "runs" {
                t3.run(1, "running");
            }
        })
        .await;
        with.hears(&[began(&turn)]).await;
        let red = vec![owner::requests::picks(&["Red"])];
        with.owner.replies(&question, red).await;
        let aside = "thread.user-input.dismiss";
        with.lab
            .t3
            .until(|state| state.done.iter().any(|c| c["type"] == aside))
            .await;
        if case == "runs" {
            with.lab.t3.run(1, "completed");
            with.hears(&[]).await;
            with.lab.t3.run(2, "running");
            // Once more, for the service to know since when the bot is at it.
            with.hears(&[began(&turn)]).await;
        } else {
            with.lab.t3.run(2, "running");
            *with.inside.engine.0.write().await = None;
            if case != "starts" {
                let thread = with.lab.t3.thread();
                let mut state = with.lab.t3.state();
                state.threads.get_mut(&thread).expect("it").items.clear();
            }
            with.ear.waits_for(&[&turn]);
            with.inside
                .engine_heard(&with.lab, Some(with.ear.clone()))
                .await;
            with.hears(&[began(&turn)]).await;
        }
        with.lab.t3.run(2, "completed");
        with.hears(&[ended(&turn, TurnEnd::Completed)]).await;
        with.end().await;
    }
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
    with.hears(&[began(&turn), ended(&turn, TurnEnd::Stopped)])
        .await;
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

// ---------- the bot goes to another folder ----------

const ARCHIVE: &str = "thread.archive";

fn now() -> i64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    i64::try_from(since.expect("after 1970").as_millis()).expect("this age")
}

/// A bot of the app that goes to another folder, and who hears of its turns.
struct Goes {
    two: Two,
    inside: Inside,
    owner: Owner,
    ear: Arc<Ear>,
    channel: ChannelId,
}

impl Goes {
    async fn new() -> Self {
        let mut two = Two::new().await;
        two.lab.opens_the_gate().await;
        let folder = two.lab.at("home/Projetos");
        two.lab.registers("lia", &folder).await;
        let ear = Arc::new(Ear::default());
        let inside = Inside::heard(&two.lab, "seen.json", Some(ear.clone())).await;
        let mut owner = Owner::open(inside.central.addr()).await;
        let channel = ch(&owner.channel("lia").await);
        let channels = vec![channel.clone()];
        inside.engine.runs(told(|bot| bot.channels = channels));
        owner.until_it("lia", BotActivity::Idle).await;
        Self {
            two,
            inside,
            owner,
            ear,
            channel,
        }
    }

    fn t3(&self) -> &T3 {
        &self.two.lab.t3
    }

    async fn write(&mut self, words: &str) -> Turn {
        let sent = self.t3().done(SEND).len();
        self.owner.write("lia", words).await;
        self.t3().until_asked(sent + 1).await;
        let message = self.owner.wrote("lia", words).await;
        Turn::first(MessageId(message))
    }

    /// The first turn runs, and the second waits behind it.
    async fn two_turns(&mut self) -> (Turn, Turn) {
        let one = self.write("one").await;
        self.t3().run(1, "running");
        self.ear.hears(&[began(&one)]).await;
        let two = self.write("two").await;
        self.ear.waits_for(&[&one, &two]);
        (one, two)
    }

    /// From here on it is in the other folder, where the node registered it. What it left is still to be seen to.
    async fn goes(&self) {
        let folder = self.two.lab.at("home/Projetos/site");
        self.two.lab.registers("lia", &folder).await;
        let channels = vec![self.channel.clone()];
        self.inside.engine.runs(told(|bot| {
            bot.channels = channels;
            bot.generation = 2;
            bot.folder = FolderPath("Projetos/site".into());
        }));
    }

    async fn deliver(&self, body: Body) -> Result<(), EngineError> {
        let bot = id("lia");
        let delivery = Delivery { id: 1, bot, body };
        owner::soon(self.inside.engine.deliver(delivery)).await
    }

    /// Its seat goes with it.
    async fn moved(&self, since: i64) -> Result<(), EngineError> {
        let channel = self.channel.clone();
        self.went(
            vec![Seat {
                channel,
                name: None,
            }],
            vec![],
            since,
        )
        .await
    }

    async fn went(
        &self,
        channels: Vec<Seat>,
        left: Vec<ChannelId>,
        since: i64,
    ) -> Result<(), EngineError> {
        let moved = Moved {
            generation: 1,
            folder: FolderPath("Projetos".into()),
            channels,
            left,
            since,
        };
        self.deliver(Body::Moved(moved)).await
    }

    async fn stop(&self, turn: &Turn) -> Result<(), EngineError> {
        let (channel, turn) = (self.channel.clone(), turn.clone());
        self.deliver(Body::Stop { channel, turn }).await
    }

    /// Its threads, in the order they were made.
    fn threads(&self) -> Vec<String> {
        let made = self.t3().done("thread.create");
        let ids = made.iter().map(|made| made["threadId"].as_str());
        ids.map(|id| id.expect("an id").to_owned()).collect()
    }

    /// What the owner asked in the `n`th of its threads, from 0.
    fn asked(&self, n: usize) -> Vec<String> {
        let thread = &self.threads()[n];
        let state = self.t3().state();
        let asked = state.threads[thread].messages.iter();
        let asked = asked.filter(|m| m["role"] == "user");
        asked
            .map(|m| m["text"].as_str().expect("words").to_owned())
            .collect()
    }

    /// The `run`th turn in the `n`th of its threads stands so now.
    fn run_in(&self, n: usize, run: usize, status: &str) {
        let thread = &self.threads()[n];
        let mut run = self.t3().state().threads[thread].runs[run - 1].clone();
        run["status"] = json!(status);
        self.t3().tell_in(thread, "run.updated", run);
    }

    fn refuses(&self, kind: &str) {
        let refusals = vec!["not now".to_owned()];
        self.t3().state().refuse.insert(kind.into(), refusals);
    }

    async fn end(self) {
        self.inside.central.stop().await;
    }
}

/// What the bot had not answered goes on in the other folder, and each is the turn it was, with one end.
#[tokio::test]
async fn a_turn_that_goes_along_has_its_one_end_there() {
    let mut with = Goes::new().await;
    let (one, two) = with.two_turns().await;
    let since = now();
    with.goes().await;
    // T3 Code does not stop the thread at first, nor put it away the next time: each step can come again.
    with.refuses(STOP);
    assert!(with.moved(since).await.is_err());
    with.refuses(ARCHIVE);
    assert!(with.moved(since).await.is_err());
    assert_eq!(with.moved(since).await, Ok(()));
    assert_eq!(with.asked(1), ["one", "two"]);
    with.ear.hears(&[]).await;
    for (n, turn) in [(1, &one), (2, &two)] {
        with.run_in(1, n, "completed");
        let told = [began(turn), ended(turn, TurnEnd::Completed)];
        with.ear.hears(&told).await;
    }
    with.end().await;
}

/// Nothing follows the old thread once the bot went. What ended there since, and does not go along, has its end
/// all the same.
#[tokio::test]
async fn a_turn_that_ended_where_the_bot_was_is_told_once() {
    for (status, how) in [
        ("completed", TurnEnd::Completed),
        ("failed", TurnEnd::Failed),
        ("interrupted", TurnEnd::Stopped),
    ] {
        let mut with = Goes::new().await;
        let turn = with.write("go").await;
        with.t3().run(1, "running");
        with.ear.hears(&[began(&turn)]).await;
        with.ear.waits_for(&[&turn]);
        with.goes().await;
        let thread = with.t3().thread();
        with.t3().tell("turn-item.updated", gives_steps(&thread));
        with.t3().run(1, status);
        tokio::time::sleep(Duration::from_millis(5)).await;
        assert_eq!(with.moved(now()).await, Ok(()));
        let all = [began(&turn), given(&turn), ended(&turn, how)];
        with.ear.hears(&all).await;
        assert_eq!(with.threads().len(), 1);
        // It is handed over again when the word of that is lost.
        assert_eq!(with.moved(now()).await, Ok(()));
        with.ear.hears(&[]).await;
        with.end().await;
    }
}

/// T3 Code goes on by itself with a turn, whose message is then its own and goes nowhere: it is cut, and so the
/// service can have the bot go on with it. At the usage limit T3 Code would go on where the bot is no more.
#[tokio::test]
async fn a_turn_that_only_t3_code_goes_on_with_ends_with_the_move() {
    for limit in [true, false] {
        let mut with = Goes::new().await;
        let turn = with.write("go").await;
        with.t3().run(1, "running");
        with.ear.hears(&[began(&turn)]).await;
        with.ear.waits_for(&[&turn]);
        with.goes().await;
        if limit {
            plans_to_go_on(with.t3());
            meets_the_limit(with.t3());
        } else {
            with.t3().cut("cancelled");
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
        let since = now();
        if !limit {
            let own = instance("lia");
            let next = json!({ "providerInstanceId": own, "restartContinuationOfRunId": "run-1" });
            with.t3().foreign_run(2, "running", next);
        }
        assert_eq!(with.moved(since).await, Ok(()));
        if limit {
            with.ear.hears(&[ended(&turn, TurnEnd::Limit)]).await;
        } else {
            let all = [began(&turn), ended(&turn, TurnEnd::Cut)];
            with.ear.hears(&all).await;
        }
        assert_eq!(with.threads().len(), 1);
        with.end().await;
    }
}

/// In a channel that it left as it went, what was open is over.
#[tokio::test]
async fn a_turn_in_a_channel_it_left_with_the_move_is_stopped() {
    let mut with = Goes::new().await;
    let (one, two) = with.two_turns().await;
    let since = now();
    with.goes().await;
    let left = vec![with.channel.clone()];
    assert_eq!(with.went(vec![], left, since).await, Ok(()));
    let all = [
        began(&one),
        ended(&one, TurnEnd::Stopped),
        ended(&two, TurnEnd::Stopped),
    ];
    with.ear.hears(&all).await;
    assert_eq!(with.threads().len(), 1);
    with.end().await;
}

/// The old thread was deleted. What it had is cut, and what is still to be handed over is left to come.
#[tokio::test]
async fn a_turn_in_an_old_thread_that_was_deleted_is_cut() {
    let mut with = Goes::new().await;
    let turn = with.write("go").await;
    let waits = Turn::first(MessageId("not handed over".into()));
    with.ear.waits_for(&[&turn, &waits]);
    with.goes().await;
    let thread = with.t3().thread();
    with.t3().delete(&thread);
    assert_eq!(with.moved(now()).await, Ok(()));
    with.ear.hears(&[ended(&turn, TurnEnd::Cut)]).await;
    with.end().await;
}

/// A stop passes the word of the move while that cannot be taken. It is not lost: its turn does not go along,
/// and the other does, whose stop then ends it where the bot is.
#[tokio::test]
async fn a_stop_that_waits_for_the_move_ends_its_turn() {
    let mut with = Goes::new().await;
    let (one, two) = with.two_turns().await;
    let since = now();
    with.goes().await;
    with.refuses(STOP);
    assert!(with.moved(since).await.is_err());
    assert!(with.stop(&two).await.is_err());
    assert_eq!(with.moved(since).await, Ok(()));
    with.ear.hears(&[ended(&two, TurnEnd::Stopped)]).await;
    assert_eq!(with.asked(1), ["one"]);
    with.ear.waits_for(&[&one]);
    assert_eq!(with.stop(&two).await, Ok(()));
    with.run_in(1, 1, "running");
    with.ear.hears(&[began(&one)]).await;
    assert_eq!(with.stop(&one).await, Ok(()));
    let ends = with.t3().done(INTERRUPT);
    assert_eq!(ends.len(), 1, "{ends:?}");
    assert_eq!(ends[0]["threadId"], with.threads()[1].as_str());
    with.ear.hears(&[ended(&one, TurnEnd::Stopped)]).await;
    with.end().await;
}

/// The bot's thread is stopped for the move just as a turn begins, and that is told as its end before the word of the
/// move comes. The message goes along all the same, and begins the same turn there. The service then has that stopped
/// before the new try: the bot does not do the two beside each other.
#[tokio::test]
async fn a_turn_whose_end_was_told_before_the_move_is_stopped_there_before_its_new_try() {
    // The service still has the turn open, or made the new try already.
    for is_open in [true, false] {
        let mut with = Goes::new().await;
        let since = now();
        let first = with.write("tidy the notes").await;
        with.t3().run(1, "running");
        with.t3().run(1, "interrupted");
        let told = [began(&first), ended(&first, TurnEnd::Stopped)];
        with.ear.hears(&told).await;
        if is_open {
            with.ear.waits_for(&[&first]);
        }
        with.goes().await;
        assert_eq!(with.moved(since).await, Ok(()));
        assert_eq!(with.asked(1), ["tidy the notes"]);
        with.run_in(1, 1, "running");
        // The service hands it over until it is taken, and the new try waits for that.
        owner::soon(async {
            while with.stop(&first).await.is_err() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        // One taken just before the connector saw the new thread is kept, and ends the turn as it looks there.
        let ends = |state: &t3::State| state.done.iter().any(|c| c["type"] == INTERRUPT);
        with.t3().until(ends).await;
        let ends = with.t3().done(INTERRUPT);
        assert_eq!(ends.len(), 1, "{ends:?}");
        assert_eq!(ends[0]["threadId"], with.threads()[1].as_str());
        let turn = Turn {
            message: first.message,
            attempt: 2,
        };
        let task = GoOn {
            channel: with.channel.clone(),
            turn,
            request: "tidy the notes".into(),
            steps: vec![],
        };
        assert_eq!(with.deliver(Body::GoOn(task)).await, Ok(()));
        assert_eq!(with.asked(1).len(), 2);
        with.end().await;
    }
}

/// The new try of a turn that was cut before goes to the thread where the bot is, with its request and steps.
#[tokio::test]
async fn a_new_try_after_the_move_goes_where_the_bot_is() {
    let mut with = Goes::new().await;
    let first = with.write("tidy the notes").await;
    with.t3().run(1, "running");
    with.t3().run(1, "interrupted");
    let told = [began(&first), ended(&first, TurnEnd::Stopped)];
    with.ear.hears(&told).await;
    tokio::time::sleep(Duration::from_millis(5)).await;
    let turn = Turn {
        message: first.message,
        attempt: 2,
    };
    with.goes().await;
    assert_eq!(with.moved(now()).await, Ok(()));
    let task = GoOn {
        channel: with.channel.clone(),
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
    assert_eq!(with.asked(0), ["tidy the notes"]);
    let asked = with.asked(1);
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].contains("> done: Read\n"), "{}", asked[0]);
    assert!(asked[0].ends_with("What your owner asked:\n\ntidy the notes"));
    with.run_in(1, 1, "running");
    with.run_in(1, 1, "completed");
    let told = [began(&turn), ended(&turn, TurnEnd::Completed)];
    with.ear.hears(&told).await;
    with.end().await;
}

/// Two turns were cut, and each has a question that no turn waits for. Gives back the first question.
async fn two_questions() -> (With, Turn, Turn, client_contract::RequestRead) {
    let mut with = With::new().await;
    let first = with.write("first").await;
    with.lab.t3.run(1, "running");
    with.lab.raise_question("q1");
    let question = with.owner.asked("lia").await;
    with.restart(|t3| t3.cut("cancelled")).await;
    with.owner.until_it("lia", BotActivity::Asking).await;
    with.hears(&[began(&first)]).await;

    let second = with.write("second").await;
    with.lab.t3.run(2, "running");
    with.lab.raise_second_question("q2");
    with.owner.until_waits("lia", 2).await;
    with.restart(|t3| t3.cut("cancelled")).await;
    with.owner.until_it("lia", BotActivity::Asking).await;
    with.hears(&[began(&second)]).await;
    (with, first, second, question)
}

/// The owner answers the first question here, and in T3 Code's own app before it is put aside. T3 Code makes a
/// message of that by itself. The second question still waits, and its turn is not over.
#[tokio::test]
async fn an_answer_in_t3_code_ends_no_turn_but_the_one_that_asked() {
    let (mut with, first, second, question) = two_questions().await;
    with.lab.t3.hold(SEND, true);
    let red = vec![owner::requests::picks(&["Red"])];
    with.owner.replies(&question, red).await;
    with.lab.t3.until(|state| state.holds).await;
    assert_eq!(with.lab.t3.done(SEND)[2]["text"], "Which color?\nRed");
    with.lab.t3.run(3, "running");
    with.lab.t3.run(3, "completed");
    let blue = json!({
        "type": "runtime-request.respond", "requestId": "q1", "answers": { "Which color?": "Blue" }
    });
    with.lab.t3.other("other-1", blue).expect("answered");
    with.lab.t3.answers_held();
    with.lab.t3.run(4, "completed");
    with.owner.until_waits("lia", 1).await;
    with.owner.until_it("lia", BotActivity::Asking).await;
    // Time to tell of the wrong one.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let heard = with.ear.heard.lock().expect("a lock").clone();
    let thread = with.lab.t3.thread();
    let waits = with.lab.t3.state().threads[&thread].requests[1]["status"].clone();
    with.end().await;
    assert_eq!(waits, "pending");
    let over = |turn: &Turn| heard.contains(&ended(turn, TurnEnd::Completed));
    assert!(over(&first) && !over(&second), "{heard:?}");
}

/// The same for a program that starts after the answer went, also when T3 Code no longer tells who asked the first.
#[tokio::test]
async fn of_two_cut_turns_the_one_that_asked_goes_on_after_a_start() {
    for long in [false, true] {
        let (mut with, first, second, question) = two_questions().await;
        let red = vec![owner::requests::picks(&["Red"])];
        with.owner.replies(&question, red).await;
        let aside = "thread.user-input.dismiss";
        with.lab
            .t3
            .until(|state| state.done.iter().any(|c| c["type"] == aside))
            .await;
        with.lab.t3.run(3, "running");
        with.hears(&[began(&first)]).await;
        *with.inside.engine.0.write().await = None;
        if long {
            let thread = with.lab.t3.thread();
            let mut state = with.lab.t3.state();
            let held = state.threads.get_mut(&thread).expect("it");
            held.items.retain(|item| item["requestId"] != "q1");
        }
        with.ear.waits_for(&[&first, &second]);
        with.inside
            .engine_heard(&with.lab, Some(with.ear.clone()))
            .await;
        with.owner.until_it("lia", BotActivity::Working).await;
        with.lab.t3.run(3, "completed");
        with.owner.until_it("lia", BotActivity::Asking).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        let heard = with.ear.heard.lock().expect("a lock").clone();
        with.end().await;
        let over = |turn: &Turn| heard.contains(&ended(turn, TurnEnd::Completed));
        assert!(over(&first) && !over(&second), "long: {long}, {heard:?}");
    }
}
