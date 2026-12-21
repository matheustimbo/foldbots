//! The real broker with the real ferry behind it, each with every default, imports a commit: the
//! broker's deadline for a git call leaves the ferry the time its own limits ask for.

mod support;

use std::collections::HashMap;

use broker::{
    Broker, Detail, Engine, EngineError, Launch, ProjectId, Slot, ThreadEntry, ThreadId,
    ThreadView, Timing, Verdict,
};
use bytes::Bytes;
use gitferry::{Ferry, Limits, Place, Settings};
use node::{BotId, ToolsEndpoint};
use support::Lab;

/// An engine no git call reaches.
struct NoEngine;

impl Engine for NoEngine {
    async fn threads(&self, _: &ProjectId, _: Slot) -> Result<Vec<ThreadEntry>, EngineError> {
        Err(EngineError)
    }

    async fn locate(&self, _: &ThreadId, _: Slot) -> Result<Option<ProjectId>, EngineError> {
        Err(EngineError)
    }

    async fn thread(&self, _: &ThreadId, _: Slot) -> Result<Option<ThreadView>, EngineError> {
        Err(EngineError)
    }

    async fn launch(&self, _: &BotId, _: &Launch, _: Slot) -> Result<ThreadId, EngineError> {
        Err(EngineError)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_real_broker_and_the_real_ferry_with_every_default_import_a_commit() {
    let lab = Lab::new();
    let commit = lab.bot_commit("work", &[("a", b"a\n")]);
    let policy = lab.root.join("policy.json");
    std::fs::write(
        &policy,
        r#"{"format":1,"revision":1,"bots":{"green":{"launch_budget":0,
            "projects":{"site":["read"]},"git":{"mode":"approve_push"}}}}"#,
    )
    .expect("policy");
    let place = Place {
        bot_git_dir: lab.bot.clone(),
        owner_git_dir: lab.owner_git.clone(),
        protected: Vec::new(),
        push_env: Vec::new(),
    };
    let site = ProjectId::parse("site").expect("project");
    let settings = Settings {
        limits: Limits::DEFAULT,
        ..lab.settings()
    };
    let timing = Timing::default();
    let ferry = Ferry::new(
        settings,
        HashMap::from([((BotId::new("green"), site), place)]),
        timing.git_deadline,
    )
    .expect("the default pair fits");
    let (broker, loaded) = Broker::open_with_git(&policy, NoEngine, ferry, timing).expect("timing");
    assert_eq!(loaded.ok(), Some(1));
    let call = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"git_import",
        "arguments":{"projectId":"site","branch":"work"}}}"#;
    let request = http::Request::builder()
        .method("POST")
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .body(Bytes::from(call))
        .expect("request");
    let answer = broker.call(&BotId::new("green"), request).await;
    assert_eq!(answer.status(), http::StatusCode::OK);
    let decision = broker.decisions().pop().expect("a decision");
    assert_eq!(decision.verdict, Verdict::Allowed, "{decision:?}");
    assert!(matches!(decision.detail, Some(Detail::Imported { .. })));
    assert_eq!(lab.imported("work").as_deref(), Some(commit.as_str()));
}

#[test]
fn a_call_deadline_too_short_for_the_owners_side_is_refused() {
    let lab = Lab::new();
    let settings = Settings {
        limits: Limits::DEFAULT,
        ..lab.settings()
    };
    let short = Limits::DEFAULT.owner_time + gitferry::limits::CHECKS_MARGIN
        - std::time::Duration::from_millis(1);
    assert!(Ferry::new(settings.clone(), HashMap::new(), short).is_err());
    let enough = short + std::time::Duration::from_millis(1);
    assert!(Ferry::new(settings, HashMap::new(), enough).is_ok());
}
