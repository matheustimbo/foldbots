//! `forbid` while the node cannot tell where a bot works. It takes the process's open files, so it is alone
//! in its file.

#![allow(clippy::unwrap_used)]

mod support;

use node_protocol::{Answer, Question};
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
use support::app::*;
use support::*;

/// With no way to compare the places, a bot may work in a forbidden one, so it is ended.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_whose_place_cannot_be_told_from_a_forbidden_one_is_ended() {
    let app = App::new(&["a"]);
    app.kept("c", &app.folder("c"));
    let mut node = app.start(&LabEngine::default()).await;
    assert!(answers_with_nothing(&app, "c").await, "the control");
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
    let why = node_protocol::No::Unfinished;
    assert_eq!(answer, Answer::No { why });
    assert!(!app.socket("c").exists(), "it works on");
    let said = node.said().join("\n");
    assert!(
        said.contains("bot c, from the app, runs no more: whether the folder"),
        "{said}"
    );
    assert!(
        why_of(&node).contains("cannot be told"),
        "{}",
        why_of(&node)
    );
    assert!(answers(&app, "a").await);
    // Asked again it is done, and the bot comes back as any that was stopped so.
    assert_eq!(node.answer(question, roomy()).await, Answer::Done);
}

fn why_of(node: &service::Node<LabEngine>) -> String {
    why(node, "c")
}
