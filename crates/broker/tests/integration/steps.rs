//! `task_steps`: what a bot says of the work it is at. The broker checks its size and keeps none of it.

use crate::support;

use broker::{Asked, MAX_ENGINE_CALLS_PER_BOT, Operation, Reason, Verdict};
use serde_json::{Value, json};
use support::{Client, Lab, strict_policy};

fn steps(title: &str, steps: Value) -> Value {
    json!({ "title": title, "steps": steps })
}

fn step(text: &str) -> Value {
    json!({ "text": text, "done": true })
}

#[tokio::test(flavor = "multi_thread")]
async fn steps_within_their_bounds_are_noted_and_nothing_else_is() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let bot = Client::new(&lab.exit_socket("green"));
    let long = "\u{1f98a}".repeat(120);
    let over = "a".repeat(121);
    let good = [
        steps("Links", json!([step("Read")])),
        steps(&long, json!(vec![step(&long); 12])),
        // What an emoji is made of hides nothing.
        steps(
            "Links \u{2764}\u{fe0f}",
            json!([step("\u{1f469}\u{200d}\u{1f4bb}")]),
        ),
    ];
    for args in good {
        let answer = bot.tool("task_steps", args).await.allowed();
        let answer: Value = serde_json::from_str(&answer.expect("allowed")).expect("json");
        assert_eq!(answer, json!({ "noted": true }));
        let last = lab.broker.decisions().pop().expect("a decision");
        assert_eq!(last.asked, Asked::Tool(Operation::TaskSteps));
        assert_eq!((last.verdict, last.detail), (Verdict::Allowed, None));
    }
    let bad = [
        json!({}),
        json!({ "title": "Links" }),
        steps("Links", json!([])),
        steps("Links", json!(vec![step("Read"); 13])),
        steps("", json!([step("Read")])),
        steps(" ", json!([step("Read")])),
        steps(&over, json!([step("Read")])),
        steps("two\nlines", json!([step("Read")])),
        steps("Links", json!([step(&over)])),
        steps("Links", json!([step(" ")])),
        steps("Links", json!([step("a\u{1b}b")])),
        // The service takes no such line, so the bot hears of it here.
        steps("Links", json!([step("a\u{2028}b")])),
        steps("a\u{2029}b", json!([step("Read")])),
        steps("Links", json!([step("\u{feff}")])),
        // What hides in a line, or turns it around.
        steps("Links", json!([step("a\u{202e}b")])),
        steps("Links", json!([step("a\u{2066}b")])),
        steps("Links", json!([step("a\u{200b}b")])),
        steps("Links", json!([{ "text": "Read" }])),
        steps("Links", json!([{ "text": "Read", "done": "yes" }])),
        steps(
            "Links",
            json!([{ "text": "Read", "done": true, "by": "me" }]),
        ),
        json!({ "title": "Links", "steps": [step("Read")], "task": "another" }),
    ];
    for args in bad {
        let answer = bot.tool("task_steps", args.clone()).await;
        assert_eq!(answer.allowed(), None, "{args}");
        let last = lab.broker.decisions().pop().expect("a decision");
        assert_eq!(
            last.verdict,
            Verdict::Refused(Reason::BadArguments),
            "{args}"
        );
    }
}

/// It asks nothing of the engine, so a bot whose calls to it all wait can still say where it is.
#[tokio::test(flavor = "multi_thread")]
async fn steps_take_none_of_the_bots_engine_calls() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let socket = lab.exit_socket("green");
    let mut holds = Vec::new();
    let mut waiting = Vec::new();
    for _ in 0..MAX_ENGINE_CALLS_PER_BOT {
        let hold = lab.engine.hold_next_listing();
        let bot = Client::new(&socket);
        waiting.push(tokio::spawn(async move {
            bot.tool("thread_list", json!({ "projectId": "p-green" }))
                .await
        }));
        support::within("the engine answers", hold.answered)
            .await
            .expect("answered");
        holds.push(hold.release);
    }
    let bot = Client::new(&socket);
    let noted = bot.tool("task_steps", steps("Links", json!([step("Read")])));
    assert!(noted.await.allowed().is_some());
    for release in holds {
        release.send(()).expect("release");
    }
    for call in waiting {
        assert!(call.await.expect("task").allowed().is_some());
    }
}
