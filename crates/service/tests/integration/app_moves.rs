//! A bot from the app goes to another folder: the rules of a new bot hold for it, the old folder and what is
//! in it stay, its memory does not follow, and whatever goes wrong leaves it where it was. The kills are with
//! those of every other step, in `app.rs`.

#![allow(clippy::unwrap_used)]

use crate::support;

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use node_protocol::{Choice, FolderProblem, Placed};
use service::Node;
use service::app::{Change, No};
use service::records::{Publishes, State};
use support::app::*;
use support::*;

fn to(folder: Choice) -> Change {
    Change {
        folder: Some(folder),
        publishes: None,
    }
}

fn fresh(name: &str) -> Choice {
    Choice::Fresh { name: name.into() }
}

/// A lab with the kept bot `c`, that has something to remember, history of its own and work in its folder.
async fn lab() -> (App, LabEngine, Node<LabEngine>) {
    let app = App::new(&[]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    node.make(app.ask("c")).await.unwrap();
    node.keep("c", 1).await.unwrap();
    std::fs::write(app.places("c").join("g1/state/memory"), "a word").unwrap();
    let git = app.places("c").join("g1/private/git");
    std::fs::create_dir_all(&git).unwrap();
    std::fs::write(git.join("HEAD"), "its commits").unwrap();
    std::fs::write(app.folder("c").join("work"), "the owner's").unwrap();
    (app, engine, node)
}

/// A session of `c` in generation `g`, for as long as this is kept.
fn session(app: &App, g: u32) -> File {
    let lock = app.places("c").join(format!("g{g}/private/lock"));
    let mut open = File::options();
    let lock = open.create(true).truncate(false).write(true).open(lock);
    let lock = lock.unwrap();
    lock.lock().unwrap();
    lock
}

fn old(app: &App) -> PathBuf {
    app.lab.root.join(app.own).join("old")
}

/// The rounds of the node until nothing of generation `g` of `c` is among its places, and its record names it no
/// more. The removal goes on for a moment after the places are gone, so a round can come before its end.
async fn until_shed(app: &App, node: &mut Node<LabEngine>, g: u32) {
    for _ in 0..500 {
        node.go_on().await;
        let record = app.read("c");
        let mut left = record["left"].as_array().into_iter().flatten();
        let is_left = left.any(|left| left["generation"] == g);
        if !is_left && !app.places("c").join(format!("g{g}")).exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the places of generation {g} stay: {:?}", node.said());
}

/// `c` is as it was before, in its old folder, and works.
fn is_as_before(app: &App, node: &Node<LabEngine>, engine: &LabEngine) {
    let record = app.read("c");
    assert_eq!(record["now"]["generation"], 1);
    assert_eq!(record["now"]["folder"], app.folder("c").to_str().unwrap());
    assert_eq!(state(node, "c"), State::Kept);
    assert_eq!(node.list()[0].runs, Ok(()));
    assert!(engine.registered().contains_key("c"));
    let memory = app.places("c").join("g1/state/memory");
    assert_eq!(std::fs::read_to_string(memory).unwrap(), "a word");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bot_goes_to_another_folder_and_remembers_nothing() {
    let (app, engine, mut node) = lab().await;
    let there = app.folder("other");
    let placed = node.change("c", 2, to(app.there(&there))).await.unwrap();
    let expected = Placed {
        folder: "work/other".into(),
        existed: true,
        git: false,
    };
    assert_eq!(placed, expected);
    // The same again is the same.
    let again = node.change("c", 2, to(app.there(&there))).await;
    assert_eq!(again.unwrap(), expected);
    let record = app.read("c");
    assert_eq!(record["now"]["folder"], there.to_str().unwrap());
    assert_eq!(record["now"]["publishes"], "asksToSend");
    assert_eq!(record["state"]["changing"]["before"]["generation"], 1);
    assert!(app.places("c").join("g2/exit").exists());
    assert!(!app.places("c").join("g2/state/memory").exists());
    // Until it is kept nothing of before goes.
    node.go_on().await;
    assert!(app.places("c").join("g1/state/memory").exists());

    assert_eq!(node.keep("c", 1).await, Err(No::OtherGeneration(2)));
    node.keep("c", 2).await.unwrap();
    assert_eq!(node.list()[0].runs, Ok(()));
    until_shed(&app, &mut node, 1).await;
    let work = std::fs::read_to_string(app.folder("c").join("work"));
    assert_eq!(work.unwrap(), "the owner's");
    let git = std::fs::read_to_string(old(&app).join("c-g1/git/HEAD"));
    assert_eq!(git.unwrap(), "its commits", "its history is kept aside");

    // Stopped, brought back and forgotten, it is one bot as any other.
    node.stop("c", 2).await.unwrap();
    node.take_back("c", 2).await.unwrap();
    assert_eq!(node.list()[0].runs, Ok(()));
    node.stop("c", 2).await.unwrap();
    node.forget("c", 2).await.unwrap();
    app.gone("c", &engine);
    assert!(there.exists() && app.folder("c").join("work").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_taken_back_leaves_the_bot_and_the_home_as_they_were() {
    let (app, engine, mut node) = lab().await;
    let rule = Change {
        publishes: Some(Publishes::AsksAlways),
        ..to(fresh("Novo"))
    };
    for _ in 0..2 {
        let placed = node.change("c", 2, rule.clone()).await.unwrap();
        assert_eq!(placed.folder, "FoldBots/novo");
        assert_eq!(app.read("c")["now"]["publishes"], "asksAlways");
        // It would be said of the bot as it is now, and that is not to be undone by mistake.
        assert!(matches!(node.take_back("c", 2).await, Err(No::Open(_))));
        for _ in 0..2 {
            node.take_back("c", 1).await.unwrap();
            assert!(!app.places("c").join("g2").exists());
        }
        is_as_before(&app, &node, &engine);
        assert_eq!(app.read("c")["now"]["publishes"], "asksToSend");
        assert!(!app.lab.root.join("FoldBots/novo").exists());
    }
    node.go_on().await;
    is_as_before(&app, &node, &engine);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_will_not_do_leaves_the_bot_running() {
    let (app, engine, mut node) = lab().await;
    node.make(app.ask("d")).await.unwrap();
    let file = app.lab.root.join(app.own);
    let link = app.lab.root.join("work/link");
    std::os::unix::fs::symlink(app.folder("other"), &link).unwrap();
    for (folder, problem) in [
        (app.folder("d"), FolderProblem::TakenByBot),
        (app.lab.root.join("work/none"), FolderProblem::Missing),
        (link, FolderProblem::NotAllowed),
        (file, FolderProblem::NotAllowed),
    ] {
        let before = std::fs::read(app.record("c")).unwrap();
        let no = node.change("c", 2, to(app.there(&folder))).await;
        let Err(No::Folder(unfit)) = no else {
            panic!("{}: {no:?}", folder.display());
        };
        assert_eq!(unfit.problem, problem, "{}", folder.display());
        assert_eq!(std::fs::read(app.record("c")).unwrap(), before);
        is_as_before(&app, &node, &engine);
    }
    let there = Choice::Make {
        path: "work/c".into(),
    };
    let no = node.change("c", 2, to(there)).await;
    assert!(matches!(no, Err(No::Folder(unfit)) if unfit.problem == FolderProblem::Exists));
    for (generation, now) in [(1, "another folder"), (3, "a later generation")] {
        let no = node.change("c", generation, to(fresh("x"))).await;
        assert!(no.is_err(), "{now}: {no:?}");
        is_as_before(&app, &node, &engine);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_does_not_start_there_is_back_in_its_folder() {
    let (app, engine, mut node) = lab().await;
    // The engine refuses the next registration, and takes the one after.
    engine.refuses_next("c");
    let no = node.change("c", 2, to(fresh("Novo"))).await;
    assert!(matches!(no, Err(No::NotStarted(_))), "{no:?}");
    is_as_before(&app, &node, &engine);
    assert!(!app.lab.root.join("FoldBots/novo").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn both_folders_are_the_bots_while_it_is_on_its_way() {
    let (app, _engine, mut node) = lab().await;
    let there = app.folder("other");
    node.change("c", 2, to(app.there(&there))).await.unwrap();
    for folder in [app.folder("c"), there.clone()] {
        let no = node.make(app.ask_in("d", &folder)).await;
        let Err(No::Folder(unfit)) = no else {
            panic!("{no:?}")
        };
        assert_eq!(unfit.problem, FolderProblem::TakenByBot);
        assert_eq!(unfit.bot.as_deref(), Some("c"));
    }
    drop(node);
    // Also to a node that was started again.
    let mut node = app.start(&LabEngine::default()).await;
    let no = node.make(app.ask_in("d", &app.folder("c"))).await;
    assert!(matches!(no, Err(No::Folder(_))), "{no:?}");
    // One that was left behind is free again.
    node.keep("c", 2).await.unwrap();
    until_shed(&app, &mut node, 1).await;
    node.make(app.ask_in("d", &app.folder("c"))).await.unwrap();
}

/// Its own folder does not keep the bot from the one around it, or one inside.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_may_go_further_in_and_back_out() {
    let (app, _engine, mut node) = lab().await;
    let inner = app.folder("c/inner");
    for (generation, folder) in [(2, inner), (3, app.folder("c"))] {
        let there = to(app.there(&folder));
        node.change("c", generation, there).await.unwrap();
        node.keep("c", generation).await.unwrap();
    }
    assert_eq!(app.read("c")["now"]["generation"], 3);
    assert!(!app.places("c").join("g3/state/memory").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_that_still_runs_keeps_the_old_memory_until_it_ends() {
    let (app, engine, mut node) = lab().await;
    let lock = session(&app, 1);
    node.change("c", 2, to(fresh("Novo"))).await.unwrap();
    node.keep("c", 2).await.unwrap();
    for _ in 0..3 {
        node.go_on().await;
    }
    assert!(app.places("c").join("g1/state/memory").exists());
    // Nor does a removal take it from under that session.
    node.stop("c", 2).await.unwrap();
    assert_eq!(node.forget("c", 2).await, Err(No::StillRuns));
    drop(lock);
    node.forget("c", 2).await.unwrap();
    app.gone("c", &engine);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_history_of_a_bot_stays_thirty_days_and_no_more() {
    let (app, engine, mut node) = lab().await;
    node.stop("c", 1).await.unwrap();
    node.forget("c", 1).await.unwrap();
    app.gone("c", &engine);
    let kept = old(&app).join("c-g1");
    assert!(kept.join("git/HEAD").exists());
    let ages = |days: u64| {
        let then = SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
        File::open(&kept).unwrap().set_modified(then).unwrap();
    };
    ages(29);
    for _ in 0..3 {
        node.go_on().await;
    }
    assert!(kept.exists());
    ages(31);
    for _ in 0..500 {
        node.go_on().await;
        if !Path::exists(&kept) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("it stays");
}

/// One that was never for good has nothing that anybody could miss.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_kept_of_a_bot_that_never_was_for_good() {
    let app = App::new(&[]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    node.make(app.ask("c")).await.unwrap();
    std::fs::create_dir_all(app.places("c").join("g1/private/git")).unwrap();
    node.take_back("c", 1).await.unwrap();
    app.gone("c", &engine);
    assert!(!old(&app).exists());
}

/// `d` does not get this folder, since it is `c`'s.
async fn is_taken(app: &App, node: &mut Node<LabEngine>, folder: &Path) {
    let no = node.make(app.ask_in("d", folder)).await;
    let Err(No::Folder(unfit)) = no else {
        panic!("{}: {no:?}", folder.display());
    };
    assert_eq!(unfit.problem, FolderProblem::TakenByBot);
    assert_eq!(unfit.bot.as_deref(), Some("c"));
}

/// A session of it may still write there. That holds for each folder it went from, and for a node that was
/// started again.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_it_went_from_is_the_bots_until_its_session_there_ends() {
    let (app, engine, mut node) = lab().await;
    let sessions = session(&app, 1);
    let second = app.folder("second");
    node.change("c", 2, to(app.there(&second))).await.unwrap();
    node.keep("c", 2).await.unwrap();
    let in_second = session(&app, 2);
    let third = app.folder("third");
    node.change("c", 3, to(app.there(&third))).await.unwrap();
    node.keep("c", 3).await.unwrap();
    for _ in 0..2 {
        node.go_on().await;
        is_taken(&app, &mut node, &app.folder("c")).await;
        is_taken(&app, &mut node, &second).await;
        drop(node);
        node = app.start(&engine).await;
    }
    drop(in_second);
    until_shed(&app, &mut node, 2).await;
    is_taken(&app, &mut node, &app.folder("c")).await;
    node.make(app.ask_in("e", &second)).await.unwrap();
    drop(sessions);
    until_shed(&app, &mut node, 1).await;
    assert_eq!(app.read("c").get("left"), None);
    node.make(app.ask_in("d", &app.folder("c"))).await.unwrap();
}

/// An older copy of the node's records names a generation before the one the bot is in. What it remembers there
/// is not something it left behind.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_record_takes_no_memory_of_a_later_generation() {
    let (app, engine, mut node) = lab().await;
    let older = std::fs::read(app.record("c")).unwrap();
    node.change("c", 2, to(app.there(&app.folder("other"))))
        .await
        .unwrap();
    node.keep("c", 2).await.unwrap();
    until_shed(&app, &mut node, 1).await;
    let memory = app.places("c").join("g2/state/memory");
    std::fs::write(&memory, "a later word").unwrap();
    drop(node);
    std::fs::write(app.record("c"), older).unwrap();
    let mut node = app.start(&engine).await;
    for _ in 0..20 {
        node.go_on().await;
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(std::fs::read_to_string(memory).unwrap(), "a later word");
}

/// It is back only once nothing of the new folder runs, and what it had there is gone by then.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_is_taken_back_once_no_session_of_it_runs() {
    let (app, engine, mut node) = lab().await;
    let there = app.folder("other");
    node.change("c", 2, to(app.there(&there))).await.unwrap();
    let lock = session(&app, 2);
    assert_eq!(node.take_back("c", 1).await, Err(No::StillRuns));
    assert_eq!(app.read("c")["now"]["generation"], 2);
    is_taken(&app, &mut node, &there).await;
    drop(lock);
    node.take_back("c", 1).await.unwrap();
    is_as_before(&app, &node, &engine);
    assert!(!app.places("c").join("g2").exists());
}
