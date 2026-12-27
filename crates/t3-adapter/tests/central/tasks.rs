//! Tasks in the program that the owner runs: `foldbots-server` keeps them, and hears of the turns from the
//! connector. The contract suite has the same over the real T3 Code, in `contract/joined.rs`.

use client_contract::{Ability, Command, Hello, Reply, TaskOutcome, TaskState};
use owner::client::Client;
use owner::tasks::done;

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
