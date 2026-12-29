//! Tasks in the program that the owner runs: `foldbots-server` keeps them, and hears of the turns from the
//! connector. The contract suite has the same over the real T3 Code, in `contract/joined.rs`.

use client_contract::{
    Ability, Command, Hello, Reply, SuspendReason, Suspension, TaskOutcome, TaskState,
};
use owner::client::Client;
use owner::requests::picks;
use owner::tasks::done;

use super::changing::{With, pause, resume};
use super::*;

/// What the bot gives in its `n`th turn, with this many of its two steps done.
fn gives(t3: &T3, n: usize, done: usize) {
    let steps = ["Read", "Mend"].iter().enumerate();
    let steps: Vec<_> = steps
        .map(|(at, text)| json!({ "text": text, "done": at < done }))
        .collect();
    t3.tell(
        "turn-item.updated",
        json!({
            "type": "dynamic_tool", "id": format!("steps-{n}-{done}"), "threadId": t3.thread(),
            "runId": format!("run-{n}"), "status": "completed",
            "toolName": "mcp__foldbots__task_steps", "input": { "title": "Links", "steps": steps }
        }),
    );
}

/// The one switch. Routines stay off.
#[tokio::test]
async fn the_owners_program_says_that_it_keeps_tasks_and_no_routines() {
    let lab = Lab::new().await;
    let server = lab.server().await;
    let mut client = Client::connect(server.addr(), "owner").await;
    // Also an app from before hears the version that the service speaks, and goes on with what it knows.
    let hello = Command::Hello(Hello {
        contract_version: 6,
    });
    let Reply::Welcome(welcome) = client.ask(hello).await else {
        panic!("not welcomed")
    };
    assert_eq!(welcome.contract_version, 7);
    let abilities = client.state().await.abilities.expect("abilities");
    assert!(abilities.contains(&Ability::Tasks), "{abilities:?}");
    assert!(!abilities.contains(&Ability::Routines), "{abilities:?}");
    clean(server.stop().await);
}

#[tokio::test]
async fn a_message_with_steps_is_a_task_with_one_end() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    gives(&lab.t3, 1, 1);
    let task = owner.until_stands("lia", TaskState::Running).await;
    assert_eq!((task.title.as_str(), done(&task)), ("Links", 1));
    gives(&lab.t3, 1, 2);
    lab.t3.say(1, "m1", "done", false);
    lab.t3.run(1, "completed");
    let task = owner.until_stands("lia", TaskState::Finished).await;
    assert_eq!(task.outcome, Some(TaskOutcome::Done));
    assert_eq!((task.attempt, done(&task)), (1, 2));
    owner.until_reads_just("lia", &[Said::whole("done")]).await;
    clean(server.stop().await);
}

#[tokio::test]
async fn a_question_answered_with_no_steps_is_no_task() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.t3.say(1, "m1", "a price list", false);
    lab.t3.run(1, "completed");
    owner.until_it("lia", BotActivity::Done).await;
    assert_eq!(owner.all_tasks("lia").await, (vec![], vec![]));
    clean(server.stop().await);
}

/// The bot meets the usage limit in its `n`th turn. T3 Code lets go on nothing of what waits behind that, and does not
/// mark it as held: a stop does, or a start of T3 Code. The contract suite pins it in
/// `what_waits_behind_the_usage_limit_is_answered_once`.
fn meets_the_limit(t3: &T3, n: usize) {
    let thread = t3.thread();
    t3.tell(
        "turn-item.updated",
        json!({
            "type": "error", "id": format!("why-{n}"), "threadId": thread,
            "runId": format!("run-{n}"), "status": "failed",
            "failure": { "class": "usage_limit", "message": "words" }
        }),
    );
    t3.run(n, "failed");
}

/// T3 Code starts again, and marks what waits as held. The connector looks at all of it anew.
async fn starts_again(t3: &mut T3) {
    t3.stop().await;
    let thread = t3.thread();
    let runs = t3.state().threads[&thread].runs.clone();
    for mut run in runs.into_iter().filter(|run| run["status"] == "queued") {
        run["queueHeld"] = json!(true);
        t3.tell("run.updated", run);
    }
    t3.again().await;
}

fn is_held(t3: &T3, n: usize) -> bool {
    let thread = t3.thread();
    t3.state().threads[&thread].runs[n - 1]["queueHeld"] == true
}

/// A task has a step left, a message meets the usage limit, and the owner's next word on the task waits behind it.
async fn waits_behind_the_limit(lab: &Lab) -> (Server, Owner) {
    let (server, mut owner) = lab.at_work().await;
    gives(&lab.t3, 1, 1);
    owner.write("lia", "two").await;
    lab.t3.until_asked(2).await;
    owner.until_stands("lia", TaskState::Running).await;
    lab.t3.run(1, "completed");
    // It was written before the bot left the step, so it is no word on that.
    owner.until_stands("lia", left_steps()).await;
    lab.t3.run(2, "running");
    owner.until_it("lia", BotActivity::Working).await;
    owner.write("lia", "three").await;
    lab.t3.until_asked(3).await;
    meets_the_limit(&lab.t3, 2);
    owner.until_it("lia", BotActivity::Error).await;
    (server, owner)
}

fn left_steps() -> TaskState {
    let reason = SuspendReason::StepsLeft;
    TaskState::Suspended(Suspension { reason })
}

/// T3 Code lets nothing go on that waits behind the limit until something else begins. What the owner writes next is
/// that, so it goes there, and what waited is answered behind it. It is still their word on the step that was left,
/// also when the service heard the end of the other answer long before.
#[tokio::test]
async fn what_the_owner_writes_at_the_limit_arrives_and_what_waited_is_answered_once() {
    let each = [(false, false), (false, true), (true, false), (true, true)];
    let each = each.map(|(held, apart)| what_waited_is_answered_once(held, apart));
    futures_util::future::join_all(each).await;
}

/// `held`: T3 Code started again at the limit, and marked what waits. `apart`: the service hears that the first of the
/// two answers is over before the second one begins.
async fn what_waited_is_answered_once(held: bool, apart: bool) {
    let mut lab = Lab::new().await;
    let (server, mut owner) = waits_behind_the_limit(&lab).await;
    assert!(!is_held(&lab.t3, 3));
    if held {
        starts_again(&mut lab.t3).await;
        assert!(is_held(&lab.t3, 3));
    }
    owner.write("lia", "four").await;
    let asked = lab.t3.until_asked(4).await;
    assert_eq!(asked, ["go", "two", "three", "four"]);
    assert!(!is_held(&lab.t3, 3));
    lab.t3.run(4, "running");
    lab.t3.say(4, "m4", "to four", false);
    if apart {
        owner.until_stands("lia", TaskState::Running).await;
    }
    lab.t3.run(4, "completed");
    if apart {
        owner.until_stands("lia", left_steps()).await;
    }
    lab.t3.run(3, "running");
    gives(&lab.t3, 3, 2);
    lab.t3.say(3, "m3", "to three", false);
    lab.t3.run(3, "completed");
    let task = owner.until_stands("lia", TaskState::Finished).await;
    assert_eq!(task.outcome, Some(TaskOutcome::Done));
    let all = [Said::whole("to four"), Said::whole("to three")];
    owner.until_reads_just("lia", &all).await;
    assert_eq!(lab.t3.done("message.dispatch").len(), 4);
    clean(server.stop().await);
}

/// The owner's program is killed while the bot is at "four". When it starts again, both answers are over, and the bot did
/// the step in "three". `turned`: T3 Code lists "three" after "four".
#[tokio::test]
async fn both_answers_can_be_over_when_the_program_starts_again() {
    let each = [false, true].map(async |turned| {
        let lab = Lab::new().await;
        let (server, mut owner) = waits_behind_the_limit(&lab).await;
        owner.write("lia", "four").await;
        lab.t3.until_asked(4).await;
        lab.t3.run(4, "running");
        owner.until_stands("lia", TaskState::Running).await;
        drop(owner);
        server.kill().await;
        lab.t3.say(4, "m4", "to four", false);
        lab.t3.run(4, "completed");
        lab.t3.run(3, "running");
        gives(&lab.t3, 3, 2);
        lab.t3.say(3, "m3", "to three", false);
        lab.t3.run(3, "completed");
        if turned {
            let thread = lab.t3.thread();
            let mut state = lab.t3.state();
            let held = state.threads.get_mut(&thread).expect("the thread");
            held.runs.swap(2, 3);
        }
        let server = lab.server().await;
        let mut owner = Owner::open(server.addr()).await;
        let task = owner.until_stands("lia", TaskState::Finished).await;
        assert_eq!(task.outcome, Some(TaskOutcome::Done));
        assert_eq!(lab.t3.done("message.dispatch").len(), 4);
        clean(server.stop().await);
    });
    futures_util::future::join_all(each).await;
}

/// The same when T3 Code goes on by itself after the limit, which takes the mark from nothing that waits. So what a
/// start of T3 Code marked is let go once, and for what has no mark nothing is asked.
#[tokio::test]
async fn what_waits_behind_the_limit_goes_on_once_t3_code_went_on() {
    tokio::join!(goes_on_by_itself(true), goes_on_by_itself(false));
}

async fn goes_on_by_itself(held: bool) {
    let mut lab = Lab::new().await;
    let (server, mut owner) = waits_behind_the_limit(&lab).await;
    if held {
        starts_again(&mut lab.t3).await;
        owner.until_it("lia", BotActivity::Error).await;
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(is_held(&lab.t3, 3), held);
    assert_eq!(lab.t3.refused("queue.resume"), 0);
    let own = instance("lia");
    let next = json!({ "providerInstanceId": own, "usageLimitContinuationOfRunId": "run-2" });
    lab.t3.foreign_run(4, "running", next);
    owner::soon(async {
        while is_held(&lab.t3, 3) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    lab.t3.run(4, "completed");
    lab.t3.run(3, "running");
    gives(&lab.t3, 3, 2);
    lab.t3.run(3, "completed");
    let task = owner.until_stands("lia", TaskState::Finished).await;
    assert_eq!(task.outcome, Some(TaskOutcome::Done));
    assert_eq!(lab.t3.done("queue.resume").len(), usize::from(held));
    clean(server.stop().await);
}

/// T3 Code refuses to let go on what waits behind the limit. That is its answer also in other words than those of
/// today, or what the owner writes next would wait behind a question that it never takes.
#[tokio::test]
async fn a_refusal_at_the_limit_is_an_answer_in_any_words() {
    let mut with = With::pipa().await;
    with.owner.write("lia", "one").await;
    with.t3().until_asked(1).await;
    with.t3().run(1, "running");
    with.owner.until_it("lia", BotActivity::Working).await;
    with.owner.write("lia", "two").await;
    with.t3().until_asked(2).await;
    meets_the_limit(with.t3(), 1);
    with.owner.until_it("lia", BotActivity::Error).await;
    let words = vec!["Not behind a limit.".to_owned(); 100];
    let refuse = ("queue.resume".to_owned(), words);
    with.t3().state().refuse.extend([refuse]);
    is_resumed(&mut with).await;
    let asked = with.t3().until_asked(3).await;
    assert_eq!(asked, ["one", "two", "three"]);
    assert_eq!(with.t3().refused("queue.resume"), 1);
    with.end().await;
}

/// A bot met the usage limit in its task's turn, and "two" waits behind that.
async fn at_the_limit() -> With {
    let mut with = With::pipa().await;
    with.owner.write("lia", "one").await;
    with.t3().until_asked(1).await;
    with.t3().run(1, "running");
    with.owner.until_it("lia", BotActivity::Working).await;
    gives(with.t3(), 1, 1);
    with.owner.until_stands("lia", TaskState::Running).await;
    with.owner.write("lia", "two").await;
    with.t3().until_asked(2).await;
    meets_the_limit(with.t3(), 1);
    with.owner.until_it("lia", BotActivity::Error).await;
    with
}

/// The owner pauses the bot, resumes it and writes. T3 Code refuses the resume, and lets "two" go on with what comes.
async fn is_resumed(with: &mut With) {
    with.asks(pause("lia")).await;
    with.until_still().await;
    assert!(is_held(with.t3(), 2), "a stop marks what waits");
    with.asks(resume("lia")).await;
    with.owner.write("lia", "three").await;
}

/// The owner pauses a bot at the usage limit and resumes it. What waited there and what they write next is answered.
/// It takes a minute until the task is said to wait for the limit: T3 Code has that long to go on by itself.
#[tokio::test]
async fn a_bot_resumed_at_the_limit_gets_what_the_owner_writes() {
    let mut with = at_the_limit().await;
    let reason = SuspendReason::RateLimited;
    let limited = TaskState::Suspended(Suspension { reason });
    with.owner.until_stands("lia", limited).await;
    is_resumed(&mut with).await;
    let asked = with.t3().until_asked(3).await;
    assert_eq!(asked, ["one", "two", "three"]);
    assert!(!is_held(with.t3(), 2));
    assert_eq!(with.t3().refused("queue.resume"), 1);
    with.end().await;
}

/// The same within that minute. When the connector sees the pause, that cut the work, and the resume tries it once
/// more, before or after what the owner writes. When the resume is there first, nothing was cut, and the task waits
/// for the limit. In both the owner's words arrive once, and the task is not forgotten.
#[tokio::test]
async fn a_bot_paused_just_as_it_met_the_limit_gets_what_the_owner_writes() {
    let mut with = at_the_limit().await;
    is_resumed(&mut with).await;
    let is_try = |text: &String| text.starts_with("You were stopped in the middle");
    let limited = TaskState::Suspended(Suspension {
        reason: SuspendReason::RateLimited,
    });
    let asked = owner::soon(async {
        loop {
            let (tasks, _) = with.owner.all_tasks("lia").await;
            let asked = with.t3().until_asked(3).await;
            let goes_on = asked.iter().any(is_try) || tasks[0].state == limited;
            if goes_on && asked.iter().any(|text| text == "three") {
                return asked;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert_eq!(asked[..2], ["one", "two"]);
    let (tries, words): (Vec<_>, Vec<_>) = asked[2..].iter().partition(|text| is_try(text));
    assert_eq!(words, ["three"]);
    assert!(tries.len() < 2, "{tries:?}");
    assert!(!is_held(with.t3(), 2));
    assert_eq!(with.t3().refused("queue.resume"), 1);
    with.end().await;
}

/// The owner wrote two answers to the step left. The bot asks something in the first, T3 Code starts again, the second
/// runs, and the owner's reply has the first go on, which does all.
#[tokio::test]
async fn a_reply_after_a_restart_goes_on_with_the_earlier_answer() {
    let mut lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    gives(&lab.t3, 1, 1);
    owner.until_stands("lia", TaskState::Running).await;
    lab.t3.run(1, "completed");
    owner.until_stands("lia", left_steps()).await;
    owner.write("lia", "do the rest").await;
    owner.write("lia", "and say how far it is").await;
    lab.t3.until_asked(3).await;
    lab.t3.run(2, "running");
    owner.until_stands("lia", TaskState::Running).await;
    lab.raise_second_question("q");
    let question = owner.asked("lia").await;
    lab.t3.stop().await;
    owner.until_it("lia", BotActivity::Paused).await;
    lab.t3.cut("expired");
    lab.t3.again().await;
    lab.t3.run(3, "running");
    owner.until_it("lia", BotActivity::Working).await;
    gives(&lab.t3, 3, 1);
    lab.t3.say(3, "m3", "half of it", false);
    lab.t3.run(3, "completed");
    let half = Said::whole("half of it");
    owner
        .until_reads_just("lia", std::slice::from_ref(&half))
        .await;
    owner.replies(&question, vec![picks(&["Red"])]).await;
    let goes_on = |state: &t3::State| state.threads.values().any(|thread| thread.runs.len() == 4);
    lab.t3.until(goes_on).await;
    lab.t3.run(4, "running");
    owner.until_stands("lia", TaskState::Running).await;
    gives(&lab.t3, 4, 2);
    lab.t3.say(4, "m4", "Red it is.", false);
    lab.t3.run(4, "completed");
    let over = owner.until_stands("lia", TaskState::Finished).await;
    assert_eq!(over.outcome, Some(TaskOutcome::Done));
    let all = [half, Said::whole("Red it is.")];
    owner.until_reads_just("lia", &all).await;
    clean(server.stop().await);
}

/// The program is down while a restart of T3 Code cuts the first answer, or that one meets the limit, and the second one
/// does all.
#[tokio::test]
async fn an_earlier_answer_that_ended_badly_while_the_program_was_down_is_not_done_again() {
    let each = ["cancelled", "failed"].map(async |how| {
        let lab = Lab::new().await;
        let (server, mut owner) = lab.at_work().await;
        gives(&lab.t3, 1, 1);
        owner.until_stands("lia", TaskState::Running).await;
        lab.t3.run(1, "completed");
        owner.until_stands("lia", left_steps()).await;
        owner.write("lia", "do the rest").await;
        owner.write("lia", "all of it, please").await;
        lab.t3.until_asked(3).await;
        drop(owner);
        server.kill().await;
        lab.t3.run(2, "running");
        gives(&lab.t3, 2, 1);
        if how == "failed" {
            meets_the_limit(&lab.t3, 2);
        } else {
            lab.t3.run(2, how);
        }
        lab.t3.run(3, "running");
        gives(&lab.t3, 3, 2);
        lab.t3.say(3, "m3", "all done", false);
        lab.t3.run(3, "completed");
        let server = lab.server().await;
        let mut owner = Owner::open(server.addr()).await;
        let over = owner.until_stands("lia", TaskState::Finished).await;
        assert_eq!(over.outcome, Some(TaskOutcome::Done), "{how}");
        assert_eq!(lab.t3.done("message.dispatch").len(), 3, "{how}");
        clean(server.stop().await);
    });
    futures_util::future::join_all(each).await;
}

/// The conversation is deleted before the bot comes to the owner's answer to the step left. It goes on in a new one, and
/// has the owner's words there.
#[tokio::test]
async fn an_answer_in_a_deleted_conversation_still_reaches_the_bot() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    gives(&lab.t3, 1, 1);
    owner.until_stands("lia", TaskState::Running).await;
    lab.t3.run(1, "completed");
    owner.until_stands("lia", left_steps()).await;
    owner.write("lia", "do the rest").await;
    lab.t3.until_asked(2).await;
    lab.t3.delete(&lab.t3.thread());
    let asked = lab.t3.until_asked(3).await;
    assert!(asked[2].starts_with("You were stopped in the middle"));
    assert!(asked[2].ends_with("\n\ndo the rest"), "{}", asked[2]);
    let (open, over) = owner.all_tasks("lia").await;
    assert_eq!((open.len(), over.len(), open[0].attempt), (1, 0, 1));
    clean(server.stop().await);
}

/// The owner wrote more answers to the step left, and the bot is at the first as somebody deletes the conversation in
/// T3 Code. It never came to the others, so that costs the task one try, and the next one goes to a new conversation.
#[tokio::test]
async fn a_deleted_conversation_costs_one_try_however_many_answers_wait_there() {
    let each = [1, 2, 3].map(async |answers: usize| {
        let lab = Lab::new().await;
        let (server, mut owner) = lab.at_work().await;
        gives(&lab.t3, 1, 1);
        owner.until_stands("lia", TaskState::Running).await;
        lab.t3.run(1, "completed");
        owner.until_stands("lia", left_steps()).await;
        for n in 0..answers {
            owner.write("lia", &format!("answer {n}")).await;
        }
        lab.t3.until_asked(1 + answers).await;
        lab.t3.run(2, "running");
        owner.until_stands("lia", TaskState::Running).await;
        lab.t3.delete(&lab.t3.thread());
        let waits = owner.until_stands("lia", TaskState::Waiting).await;
        assert_eq!(waits.attempt, 2, "{answers}");
        // What is still said of the others comes in this time.
        tokio::time::sleep(Duration::from_secs(2)).await;
        let (open, over) = owner.all_tasks("lia").await;
        assert_eq!((open.len(), over.len()), (1, 0), "{answers}");
        assert_eq!(open[0].attempt, 2, "{answers}");
        clean(server.stop().await);
    });
    futures_util::future::join_all(each).await;
}
