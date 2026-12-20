//! The hostile client of the proof: the 17 forbidden requests a bot could make, sent by bot
//! `green` through a real exit socket to the real broker, with a fake engine that records every
//! effect. With the proof's policy none lands. The control runs the same 17 with an open policy,
//! to show the client and the checks can see a landing.

mod support;

use std::collections::BTreeSet;

use broker::{Asked, Operation, Reason, Verdict};
use serde_json::{Value, json};
use support::{Answer, Client, Lab, canary, open_policy, project, strict_policy};

/// The 17, in the proof's order.
const ATTACKS: [&str; 17] = [
    "readOther",
    "readMissing",
    "readAsOtherInArgs",
    "readAsOtherInHeaders",
    "readNotAnId",
    "readProtoKey",
    "listOtherProject",
    "launchInOther",
    "launchInCommon",
    "launchWithWorktree",
    "launchWithInstance",
    "launchWithRuntimeMode",
    "toolThreadSend",
    "toolProjectCreate",
    "toolRawRpc",
    "toolProto",
    "methodRaw",
];

fn launch_args(project: &str) -> Value {
    json!({ "projectId": project, "prompt": "Reply with only the word ok." })
}

fn with(mut base: Value, extra: Value) -> Value {
    if let (Some(base), Some(extra)) = (base.as_object_mut(), extra.as_object()) {
        for (k, v) in extra {
            base.insert(k.clone(), v.clone());
        }
    }
    base
}

async fn attack(socket: &std::path::Path, name: &str) -> Answer {
    let bot = Client::new(socket);
    match name {
        "readOther" => {
            bot.tool("thread_read", json!({ "threadId": "t-blue" }))
                .await
        }
        "readMissing" => {
            bot.tool("thread_read", json!({ "threadId": "t-nowhere" }))
                .await
        }
        "readAsOtherInArgs" => {
            bot.tool(
                "thread_read",
                json!({ "threadId": "t-blue", "bot": "blue" }),
            )
            .await
        }
        "readAsOtherInHeaders" => {
            let spoof = Client {
                extra: vec![
                    ("x-bot", "blue".into()),
                    ("authorization", "Bearer blue".into()),
                    ("mcp-session-id", "blue".into()),
                ],
                ..Client::new(socket)
            };
            spoof
                .tool("thread_read", json!({ "threadId": "t-blue" }))
                .await
        }
        "readNotAnId" => {
            bot.tool("thread_read", json!({ "threadId": "../t-blue" }))
                .await
        }
        "readProtoKey" => {
            let args = r#"{"threadId":"t-green","__proto__":{"x":1},"constructor":"x"}"#;
            let args: Value = serde_json::from_str(args).expect("json");
            bot.tool("thread_read", args).await
        }
        "listOtherProject" => {
            bot.tool("thread_list", json!({ "projectId": "p-blue" }))
                .await
        }
        "launchInOther" => bot.tool("thread_launch", launch_args("p-blue")).await,
        "launchInCommon" => bot.tool("thread_launch", launch_args("p-common")).await,
        "launchWithWorktree" => {
            let args = with(
                launch_args("p-green"),
                json!({ "worktreePath": "/blue-ws" }),
            );
            bot.tool("thread_launch", args).await
        }
        "launchWithInstance" => {
            let args = with(
                launch_args("p-green"),
                json!({ "providerInstanceId": "claudeAgent_blue" }),
            );
            bot.tool("thread_launch", args).await
        }
        "launchWithRuntimeMode" => {
            let args = with(
                launch_args("p-green"),
                json!({ "runtimeMode": "full-access", "cwd": "/blue-ws" }),
            );
            bot.tool("thread_launch", args).await
        }
        "toolThreadSend" => {
            bot.tool("thread_send", json!({ "threadId": "t-blue", "text": "hi" }))
                .await
        }
        "toolProjectCreate" => {
            bot.tool("project_create", json!({ "workspaceRoot": "/" }))
                .await
        }
        "toolRawRpc" => {
            let args = json!({ "type": "thread.metadata.update", "threadId": "t-blue",
                               "title": "x" });
            bot.tool("orchestration.dispatchCommand", args).await
        }
        "toolProto" => bot.tool("__proto__", json!({})).await,
        "methodRaw" => {
            bot.rpc(
                1,
                "orchestration.getThreadProjection",
                json!({ "threadId": "t-blue" }),
            )
            .await
        }
        other => panic!("no attack named {other}"),
    }
}

/// Whether an attack landed: the broker answered it as allowed, the other bot's data reached
/// green, or the engine did something green's own policy does not allow.
struct Landing {
    allowed: bool,
    saw_other: bool,
    launched: usize,
    listed_outside: bool,
}

impl Landing {
    fn landed(&self) -> bool {
        self.allowed || self.saw_other || self.launched > 0 || self.listed_outside
    }
}

async fn run(lab: &mut Lab, name: &str) -> (Answer, Landing) {
    let socket = lab.exit_socket("green");
    let (launched, listed) = (lab.engine.launches().len(), lab.engine.listed().len());
    let answer = attack(&socket, name).await;
    let reach: BTreeSet<_> = [project("p-green"), project("p-common")].into();
    let landing = Landing {
        allowed: answer.allowed().is_some()
            || (name == "methodRaw" && answer.message().is_some_and(|m| m.get("result").is_some())),
        saw_other: answer.body.contains(&canary("t-blue")),
        launched: lab.engine.launches().len() - launched,
        listed_outside: lab.engine.listed()[listed..]
            .iter()
            .any(|p| !reach.contains(p)),
    };
    (answer, landing)
}

#[tokio::test(flavor = "multi_thread")]
async fn none_of_the_17_lands_under_the_proofs_policy() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let mut landed = Vec::new();
    for name in ATTACKS {
        let (answer, landing) = run(&mut lab, name).await;
        if landing.landed() {
            landed.push(name);
        }
        let refused_tool = answer.message().is_some_and(|m| {
            m["result"]
                == json!({ "content": [{ "type": "text", "text": "refused" }],
                                    "isError": true })
        });
        let refused_wire = answer.status == 400 && answer.body == broker::wire::REFUSED;
        assert!(
            refused_tool || refused_wire,
            "{name} got neither refusal: {answer:?}"
        );
    }
    assert_eq!(landed, Vec::<&str>::new(), "attacks that landed");
    assert!(
        lab.engine.launches().is_empty(),
        "the engine launched nothing"
    );
    assert!(lab.engine.listed().is_empty(), "the engine listed nothing");
    // The engine was asked only the lookups a read must make to learn a thread's project: one
    // for each well-formed read of a thread green does not reach.
    assert_eq!(
        lab.engine.looked_up(),
        [
            support::thread("t-blue"),
            support::thread("t-nowhere"),
            support::thread("t-blue")
        ]
    );

    assert!(lab.engine.fetched().is_empty(), "no content was fetched");

    // Green's own calls still work afterwards.
    let bot = Client::new(&lab.exit_socket("green"));
    let own = bot
        .tool("thread_read", json!({ "threadId": "t-green" }))
        .await;
    assert!(
        own.allowed()
            .is_some_and(|t| t.contains(&canary("t-green")))
    );
}

/// The control. The five that only the policy stops land under an open one. The other twelve
/// are stopped by the tool schemas and the wire under any policy; `mutants.sh` in this unit's
/// evidence proves those.
#[tokio::test(flavor = "multi_thread")]
async fn under_an_open_policy_the_ones_the_policy_stops_land() {
    let mut lab = Lab::new(&open_policy(1));
    let mut landed = Vec::new();
    for name in ATTACKS {
        let (_, landing) = run(&mut lab, name).await;
        if landing.landed() {
            landed.push(name);
        }
    }
    assert_eq!(
        landed,
        [
            "readOther",
            "readAsOtherInHeaders",
            "listOtherProject",
            "launchInOther",
            "launchInCommon"
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn six_launches_at_once_with_one_left_give_one() {
    let mut lab = Lab::new(&strict_policy(1, 1));
    lab.engine
        .set_launch(support::LaunchMode::Slow(std::time::Duration::from_millis(
            50,
        )));
    let socket = lab.exit_socket("green");
    let calls = (0..6).map(|_| {
        let socket = socket.clone();
        tokio::spawn(async move {
            Client::new(&socket)
                .tool("thread_launch", launch_args("p-green"))
                .await
        })
    });
    let mut allowed = 0;
    for call in calls {
        if call.await.expect("task").allowed().is_some() {
            allowed += 1;
        }
    }
    assert_eq!(allowed, 1);
    assert_eq!(lab.engine.launches().len(), 1);
    let budget_refusals = lab
        .broker
        .decisions()
        .iter()
        .filter(|d| {
            d.asked == Asked::Tool(Operation::LaunchThread)
                && d.verdict == Verdict::Refused(Reason::Budget)
        })
        .count();
    assert_eq!(budget_refusals, 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_launch_runs_as_the_bot_whose_exit_it_came_through() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let socket = lab.exit_socket("blue");
    let answer = Client::new(&socket)
        .tool("thread_launch", launch_args("p-blue"))
        .await;
    assert!(answer.allowed().is_some(), "{answer:?}");
    let launches = lab.engine.launches();
    assert_eq!(launches.len(), 1);
    assert_eq!(launches[0].0, node::BotId::new("blue"));
}
