//! `forbid` while the node cannot tell where a bot works. The child lowers its open file limit.

#![allow(clippy::unwrap_used)]

use crate::support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use node_protocol::{Answer, Question};
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
use serde_json::json;
use service::app::Limit;
use support::app::*;
use support::*;

/// With no way to compare the places, a bot may work in a forbidden one, so it is ended.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_whose_place_cannot_be_told_from_a_forbidden_one_is_ended() {
    if !crate::isolated::in_child(&[]) {
        return;
    }
    let app = App::new(&["a"]);
    app.kept("c", &app.folder("c"));
    let left = json!({"leaving": {"forgetting": false}});
    app.kept("w", &app.folder("w"));
    app.write("w", &app.text("w", &app.folder("w"), "asksToSend", &left));
    let engine = LabEngine {
        slow_register: Some(("w".into(), Arc::default())),
        ..LabEngine::default()
    };
    let mut node = app.start(&engine).await;
    assert!(answers_with_nothing(&app, "c").await, "the control");
    // One the engine does not take in time waits to be started again.
    let now = Instant::now();
    let soon = Limit {
        work: now + Duration::from_millis(500),
        end: now + Duration::from_secs(60),
    };
    node.take_back_within("w", 1, soon).await.unwrap();
    assert!(why(&node, "w").contains("cut short"), "{}", why(&node, "w"));
    let store = app.folder("store").to_str().unwrap().to_owned();
    let places = vec![store];
    let question = Question::Forbid { places };
    // The list of mounts can then not be opened.
    let before = getrlimit(Resource::Nofile);
    let none = Rlimit {
        current: Some(0),
        ..before
    };
    setrlimit(Resource::Nofile, none).unwrap();
    let answer = node.answer(question.clone(), roomy()).await;
    setrlimit(Resource::Nofile, before).unwrap();
    let unfinished = node_protocol::No::Unfinished;
    assert_eq!(answer, Answer::No { why: unfinished });
    assert!(!app.socket("c").exists(), "it works on");
    let said = node.said().join("\n");
    assert!(
        said.contains("bot c, from the app, runs no more: whether the folder"),
        "{said}"
    );
    assert!(
        said.contains("bot w, from the app, does not come up: whether the folder"),
        "{said}"
    );
    for bot in ["c", "w"] {
        let stands = why(&node, bot);
        assert!(stands.contains("cannot be told"), "{stands}");
    }
    assert!(answers(&app, "a").await);
    // Asked again it is done, and the bot comes back as any that was stopped so.
    assert_eq!(node.answer(question, roomy()).await, Answer::Done);
}
