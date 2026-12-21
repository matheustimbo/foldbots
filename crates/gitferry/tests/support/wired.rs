//! The real broker with the real ferry behind it, for the tests that need both.

use std::collections::HashMap;
use std::time::Duration;

use broker::{
    Broker, Decision, Engine, EngineError, Launch, ProjectId, Slot, ThreadEntry, ThreadId,
    ThreadView, Timing,
};
use bytes::Bytes;
use gitferry::{Ferry, Place, Settings};
use node::{BotId, ToolsEndpoint};

use super::Lab;

/// An engine no git call reaches.
pub struct NoEngine;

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

pub type Wired = Broker<NoEngine, Ferry>;

impl Lab {
    /// A broker whose policy gives bot `green` project `site` and the git rule `rule` (JSON),
    /// with the ferry for `settings` behind it, the lab's repositories its place.
    pub fn wired(&self, rule: &str, settings: Settings, timing: Timing) -> Wired {
        let policy = self.root.join("policy.json");
        std::fs::write(
            &policy,
            format!(
                r#"{{"format":1,"revision":1,"bots":{{"green":{{"launch_budget":0,
                    "projects":{{"site":["read"]}},"git":{rule}}}}}}}"#
            ),
        )
        .expect("policy");
        let place = Place {
            bot_git_dir: self.bot.clone(),
            owner_git_dir: self.owner_git.clone(),
            protected: Vec::new(),
            push_env: Vec::new(),
        };
        let site = ProjectId::parse("site").expect("project");
        let ferry = Ferry::new(
            settings,
            HashMap::from([((BotId::new("green"), site), place)]),
            timing.git_deadline,
        )
        .expect("deadline");
        let (broker, loaded) =
            Broker::open_with_git(&policy, NoEngine, ferry, timing).expect("timing");
        assert_eq!(loaded.ok(), Some(1));
        broker
    }
}

/// Bot `green` imports its `branch` in project `site` through `broker`: the decision logged.
pub async fn import(broker: &Wired, branch: &str) -> Decision {
    let call = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"git_import",
            "arguments":{{"projectId":"site","branch":"{branch}"}}}}}}"#
    );
    let request = http::Request::builder()
        .method("POST")
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .body(Bytes::from(call))
        .expect("request");
    let answer = broker.call(&BotId::new("green"), request).await;
    assert_eq!(answer.status(), http::StatusCode::OK);
    broker.decisions().pop().expect("a decision")
}

/// Waits until `done` holds, at most `within`.
pub async fn until(within: Duration, mut done: impl FnMut() -> bool) {
    let start = std::time::Instant::now();
    while !done() {
        assert!(start.elapsed() < within, "not within {within:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
