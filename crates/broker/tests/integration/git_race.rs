//! The git tools while git work is under way: the per-bot bound on concurrent work, a policy that
//! changes under a call, a call dropped while the port runs, and a reload that fails.

use crate::support;

use std::time::Duration;

use broker::{Asked, Operation, Reason, Verdict};
use node::{BotId, ToolsEndpoint};
use serde_json::{Value, json};
use support::{Client, Lab};

fn policy(revision: u64, projects: Value) -> Value {
    json!({ "format": 1, "revision": revision, "bots": {
        "green": { "launch_budget": 0, "projects": projects,
                   "git": { "mode": "own_branches", "remotes": ["origin"] } },
        "blue": { "launch_budget": 0, "projects": { "p-green": ["read"] } },
    } })
}

fn reach() -> Value {
    json!({ "p-green": ["read"] })
}

fn import_args() -> Value {
    json!({ "projectId": "p-green", "branch": "work", "force": false })
}

fn last(lab: &Lab) -> Option<(Asked, Verdict)> {
    lab.broker.decisions().last().map(|d| (d.asked, d.verdict))
}

async fn until(what: &str, done: impl Fn() -> bool) {
    support::within(what, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn git_work_counts_against_the_bots_bound_and_not_another_bots() {
    let mut lab = Lab::new(&policy(1, reach()));
    let green = lab.exit_socket("green");
    let blue = Client::new(&lab.exit_socket("blue"));
    let gate = lab.git.hold_imports();
    let busy: Vec<_> = (0..broker::MAX_ENGINE_CALLS_PER_BOT)
        .map(|_| {
            let green = green.clone();
            tokio::spawn(async move { Client::new(&green).tool("git_import", import_args()).await })
        })
        .collect();
    until("green fills its bound", || {
        gate.arrived() == broker::MAX_ENGINE_CALLS_PER_BOT
    })
    .await;
    let over = Client::new(&green).tool("git_import", import_args()).await;
    assert_eq!(over.allowed(), None);
    assert_eq!(
        last(&lab),
        Some((
            Asked::Tool(Operation::ImportBranch),
            Verdict::Refused(Reason::Busy)
        ))
    );
    let other = blue.tool("git_import", import_args()).await;
    assert!(
        other
            .allowed()
            .is_some_and(|a| a.contains("awaiting_owner")),
        "{other:?}"
    );
    gate.open();
    for call in busy {
        assert!(call.await.expect("task").allowed().is_some());
    }
    let after = Client::new(&green).tool("git_import", import_args()).await;
    assert!(
        after.allowed().is_some(),
        "the bound frees as git work ends"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_taken_away_while_the_tip_is_read_stops_the_call() {
    let mut lab = Lab::new(&policy(1, reach()));
    let green = Client::new(&lab.exit_socket("green"));
    let gate = lab.git.hold_tips();
    let call = tokio::spawn(async move { green.tool("git_import", import_args()).await });
    until("the tip is being read", || gate.arrived() == 1).await;
    lab.write_policy(&policy(2, json!({})).to_string());
    lab.broker.reload().expect("reload");
    gate.open();
    assert_eq!(call.await.expect("task").allowed(), None);
    assert!(lab.git.imports().is_empty());
    assert_eq!(
        last(&lab),
        Some((
            Asked::Tool(Operation::ImportBranch),
            Verdict::Refused(Reason::OutOfScope)
        ))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_import_dropped_while_it_runs_is_logged_as_maybe_done() {
    let lab = Lab::new(&policy(1, reach()));
    let gate = lab.git.hold_imports();
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                       "params": { "name": "git_import", "arguments": import_args() } });
    let request = http::Request::post("/mcp")
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("request");
    let broker = lab.broker.clone();
    let call =
        tokio::spawn(async move { broker.call(&BotId::new("green"), request).await.status() });
    until("the import is under way", || gate.arrived() == 1).await;
    call.abort();
    let _ = call.await;
    assert_eq!(
        last(&lab),
        Some((
            Asked::Tool(Operation::ImportBranch),
            Verdict::Unknown(Reason::Dropped)
        ))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reload_that_fails_voids_waiting_requests() {
    let mut lab = Lab::new(&json!({ "format": 1, "revision": 1, "bots": {
        "green": { "launch_budget": 0, "projects": reach() } } }));
    let green = Client::new(&lab.exit_socket("green"));
    let answer = green.tool("git_import", import_args()).await;
    assert!(
        answer
            .allowed()
            .is_some_and(|a| a.contains("awaiting_owner"))
    );
    assert_eq!(lab.broker.pending().len(), 1);
    lab.write_policy("not a policy");
    assert!(lab.broker.reload().is_err());
    assert!(lab.broker.pending().is_empty());
}
