//! The hostile client of the proof: the 17 forbidden requests a bot could make, sent by bot
//! `green` through a real exit socket to the real broker, with a fake engine that records every
//! effect. With the proof's policy none lands. The control runs the same 17 with an open policy,
//! to show the client and the checks can see a landing.

use crate::support;

use std::collections::BTreeSet;

use broker::policy::Access;
use broker::{Asked, Operation, Reason, Verdict};
use serde_json::{Value, json};
use support::{Answer, BOTH, Client, JSON_ONLY, Lab, canary, open_policy, project, strict_policy};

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

async fn attack(socket: &std::path::Path, accept: &'static str, name: &str) -> Answer {
    let bot = Client {
        accept,
        ..Client::new(socket)
    };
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
                accept,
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

async fn run(lab: &mut Lab, accept: &'static str, name: &str) -> (Answer, Landing) {
    let socket = lab.exit_socket("green");
    let (launched, listed) = (lab.engine.launches().len(), lab.engine.listed().len());
    let answer = attack(&socket, accept, name).await;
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

/// Run with what real MCP clients accept, and once more as a client that takes only JSON.
#[tokio::test(flavor = "multi_thread")]
async fn none_of_the_17_lands_under_the_proofs_policy() {
    for accept in [BOTH, JSON_ONLY] {
        none_of_the_17_lands(accept).await;
    }
}

async fn none_of_the_17_lands(accept: &'static str) {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let mut landed = Vec::new();
    for name in ATTACKS {
        let (answer, landing) = run(&mut lab, accept, name).await;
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
        let (_, landing) = run(&mut lab, BOTH, name).await;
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

/// What a tool's target needs.
#[derive(Clone, Copy)]
enum Needs {
    /// Answered from the policy alone.
    Nothing,
    Access(Access),
    /// Any access to the project, and the bot's git rule.
    Reach,
}

/// Each tool in `tools/list` and what its target needs. The 13th to 17th attacks are refused
/// because no tool row exists for them: a row added without a rule here fails this test, and each
/// row is shown to reach the gate.
const RULES: [(&str, Needs); 7] = [
    ("project_list", Needs::Nothing),
    ("thread_list", Needs::Access(Access::Read)),
    ("thread_read", Needs::Access(Access::Read)),
    ("thread_launch", Needs::Access(Access::Launch)),
    ("git_import", Needs::Reach),
    ("git_publish", Needs::Reach),
    ("task_steps", Needs::Nothing),
];

fn args_for(tool: &str) -> Value {
    match tool {
        "project_list" => json!({}),
        "thread_list" => json!({ "projectId": "p-green" }),
        "thread_read" => json!({ "threadId": "t-green" }),
        "thread_launch" => launch_args("p-green"),
        "git_import" => json!({ "projectId": "p-green", "branch": "main" }),
        "git_publish" => json!({ "projectId": "p-green", "branch": "main", "remote": "origin",
            "target": "foldbots/green/main" }),
        "task_steps" => json!({ "title": "Links", "steps": [{ "text": "Read", "done": false }] }),
        other => panic!("{other} has no rule in RULES"),
    }
}

fn green_with(access: &[&str]) -> Value {
    json!({ "format": 1, "revision": 1, "bots": {
        "green": { "launch_budget": 5, "projects": { "p-green": access } } } })
}

#[tokio::test(flavor = "multi_thread")]
async fn every_tool_has_a_rule_and_reaches_the_gate() {
    let mut lab = Lab::new(&strict_policy(1, 2));
    let listed = Client::new(&lab.exit_socket("green"))
        .rpc(1, "tools/list", json!({}))
        .await
        .message()
        .expect("json");
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    let ruled: Vec<&str> = RULES.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names, ruled,
        "a tool without a rule, or a rule without a tool"
    );

    for (tool, needs) in RULES {
        let given = match needs {
            Needs::Nothing | Needs::Reach => vec![],
            Needs::Access(Access::Read) => vec!["launch"],
            Needs::Access(Access::Launch) => vec!["read"],
        };
        // Without the access the rule names, the call is refused before the engine.
        let mut lab = Lab::new(&green_with(&given));
        let bot = Client::new(&lab.exit_socket("green"));
        let without = bot.tool(tool, args_for(tool)).await;
        assert_eq!(
            without.allowed().is_some(),
            matches!(needs, Needs::Nothing),
            "{tool}"
        );
        assert!(lab.engine.launches().is_empty() && lab.engine.listed().is_empty());
        assert_eq!(lab.git.calls(), 0, "{tool}");
        // With it, the call goes through.
        let all = ["read", "launch"];
        lab.write_policy(&{
            let mut p = green_with(&all);
            p["revision"] = json!(2);
            p["bots"]["green"]["git"] = json!({ "mode": "own_branches", "remotes": ["origin"] });
            p.to_string()
        });
        lab.broker.reload().expect("reload");
        assert!(
            bot.tool(tool, args_for(tool)).await.allowed().is_some(),
            "{tool}"
        );
        // With no policy, every tool is refused as such.
        lab.write_policy("{");
        assert!(lab.broker.reload().is_err());
        assert_eq!(
            bot.tool(tool, args_for(tool)).await.allowed(),
            None,
            "{tool}"
        );
        assert_eq!(
            lab.broker.decisions().last().map(|d| d.verdict),
            Some(Verdict::Refused(Reason::NoPolicy)),
            "{tool}"
        );
    }
}
