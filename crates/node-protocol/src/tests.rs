#![allow(clippy::unwrap_used)]

use super::*;
use serde::de::DeserializeOwned;
use std::fmt::Debug;

/// `text` is what `value` is on the wire, both ways.
#[track_caller]
fn wire<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: &T, text: &str) {
    assert_eq!(serde_json::to_string(value).unwrap(), text);
    assert_eq!(&serde_json::from_str::<T>(text).unwrap(), value);
}

fn bia() -> BotAt {
    BotAt {
        bot: "bia".into(),
        generation: 2,
    }
}

#[test]
fn the_questions_on_the_wire() {
    use Question::*;
    let places = vec!["/srv/store".into()];
    wire(
        &Forbid { places },
        r#"{"ask":"forbid","places":["/srv/store"]}"#,
    );
    wire(&List, r#"{"ask":"list"}"#);
    let (path, after) = (Some("Projetos".into()), Some("cartazes".into()));
    wire(
        &Folders { path, after },
        r#"{"ask":"folders","path":"Projetos","after":"cartazes"}"#,
    );
    wire(
        &Make {
            at: bia(),
            folder: Choice::Fresh {
                name: "Convites".into(),
            },
            publishes: Publishes::AsksToSend,
        },
        r#"{"ask":"make","bot":"bia","generation":2,"folder":{"kind":"fresh","name":"Convites"},"publishes":"asksToSend"}"#,
    );
    wire(
        &Change {
            at: bia(),
            folder: Some(Choice::Use { path: "a/b".into() }),
            publishes: Some(Publishes::OnItsOwn),
        },
        r#"{"ask":"change","bot":"bia","generation":2,"folder":{"kind":"use","path":"a/b"},"publishes":"onItsOwn"}"#,
    );
    wire(&Stop(bia()), r#"{"ask":"stop","bot":"bia","generation":2}"#);
    wire(&Keep(bia()), r#"{"ask":"keep","bot":"bia","generation":2}"#);
    wire(
        &TakeBack(bia()),
        r#"{"ask":"takeBack","bot":"bia","generation":2}"#,
    );
    wire(
        &Forget(bia()),
        r#"{"ask":"forget","bot":"bia","generation":2}"#,
    );
}

#[test]
fn what_is_optional_in_a_question_may_be_left_out() {
    let folders = Question::read(br#"{"ask":"folders"}"#).unwrap();
    let (path, after) = (None, None);
    assert_eq!(folders, Question::Folders { path, after });
    let at = bia();
    let (folder, publishes) = (None, None);
    let change = Question::Change {
        at,
        folder,
        publishes,
    };
    let text = br#"{"ask":"change","bot":"bia","generation":2}"#;
    assert_eq!(Question::read(text), Some(change));
}

#[test]
fn a_field_no_question_of_its_kind_has_makes_it_none() {
    for text in [
        r#"{"ask":"list","more":1}"#,
        r#"{"ask":"folders","paht":"a"}"#,
        r#"{"ask":"stop","bot":"bia","generation":2,"now":true}"#,
        r#"{"ask":"make","bot":"bia","generation":2,"folder":{"kind":"use","path":"a"},"publishes":"asksToSend","model":"x"}"#,
        // Only the owner's own file takes the wall away.
        r#"{"ask":"make","bot":"bia","generation":2,"folder":{"kind":"use","path":"a"},"publishes":"asksToSend","wall":"none"}"#,
        r#"{"ask":"make","bot":"bia","generation":2,"folder":{"kind":"use","path":"a","x":1},"publishes":"asksToSend"}"#,
        r#"["list"]"#,
    ] {
        assert_eq!(Question::read(text.as_bytes()), None, "{text}");
    }
}

#[test]
fn the_answers_on_the_wire() {
    use Answer::*;
    wire(&Done, r#"{"answer":"done"}"#);
    wire(
        &Placed(super::Placed {
            folder: "Projetos/cartazes".into(),
            existed: true,
            git: false,
        }),
        r#"{"answer":"placed","folder":"Projetos/cartazes","existed":true,"git":false}"#,
    );
    let taken = FolderIs::TakenByBot { bot: "lia".into() };
    let folder = |name: &str, is, git| Folder {
        name: name.into(),
        is,
        git,
    };
    wire(
        &Folders {
            folders: vec![
                folder("a", FolderIs::OpenOnly, false),
                folder("b", taken, true),
            ],
            more: true,
        },
        r#"{"answer":"folders","folders":[{"name":"a","state":"openOnly","git":false},{"name":"b","state":"takenByBot","bot":"lia","git":true}],"more":true}"#,
    );
    let recorded = Recorded {
        generation: 1,
        state: State::Leaving,
        folder: Some("a/b".into()),
        publishes: Publishes::AsksAlways,
    };
    let standing = |bot: &str, recorded, stands| Standing {
        bot: bot.into(),
        recorded,
        stands,
    };
    let state = State::Leaving;
    wire(
        &Bots {
            bots: vec![
                standing("bia", Some(recorded), Some(super::No::InState { state })),
                standing("lia", None, Some(super::No::Unreadable)),
            ],
        },
        r#"{"answer":"bots","bots":[{"bot":"bia","recorded":{"generation":1,"state":"leaving","folder":"a/b","publishes":"asksAlways"},"stands":{"no":"inState","state":"leaving"}},{"bot":"lia","stands":{"no":"unreadable"}}]}"#,
    );
    let why = super::No::Folder {
        problem: FolderProblem::TakenByBot,
        bot: Some("lia".into()),
    };
    wire(
        &No { why },
        r#"{"answer":"no","why":{"no":"folder","problem":"takenByBot","bot":"lia"}}"#,
    );
}

/// Names of the longest a file system takes, each byte of them two on the wire.
#[test]
fn the_longest_answers_fit() {
    let folder = Folder {
        name: "\\".repeat(255),
        is: FolderIs::TakenByBot {
            bot: "x".repeat(32),
        },
        git: true,
    };
    let page = Answer::Folders {
        folders: vec![folder; FOLDERS_MAX],
        more: true,
    };
    let recorded = Recorded {
        generation: 9999,
        state: State::Forgetting,
        folder: Some("\u{10FFFF}".repeat(FOLDER_PATH_MAX)),
        publishes: Publishes::AsksToSend,
    };
    let standing = Standing {
        bot: "x".repeat(32),
        recorded: Some(recorded),
        stands: Some(No::Folder {
            problem: FolderProblem::TakenByBot,
            bot: Some("x".repeat(32)),
        }),
    };
    // Four times the bots the app may have at once.
    let bots = Answer::Bots {
        bots: vec![standing; 200],
    };
    for answer in [page, bots] {
        assert!(serde_json::to_vec(&answer).unwrap().len() < ANSWER_MAX);
    }
}
