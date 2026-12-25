//! Folders for the bots from the app in a home whose hidden folders hold more than a look for links goes
//! through: the new folder that the node makes itself, and the folders the owner's file leaves out of the
//! look.

#![allow(clippy::unwrap_used)]

use crate::support;

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use node_protocol::{Answer, BotAt, Choice, FolderIs, FolderProblem, Publishes, Question};
use serde_json::json;
use service::Node;
use service::app::{Change, Limit, No};
use service::config::Config;
use service::steps::Steps;
use support::app::*;
use support::*;

/// What a look in these tests goes through at most. The home without its big folder has far fewer.
const MOST: usize = 200;

/// A home with a hidden link, `.agents/artifacts`, to a folder of another disk with more than [`MOST`] files.
struct Large {
    app: App,
    disk: PathBuf,
}

impl Large {
    fn new() -> Large {
        let app = App::new(&["a"]);
        let disk = app.lab.root.join("../").canonicalize().unwrap();
        let name = app.lab.root.file_name().unwrap().to_str().unwrap();
        let disk = disk.join(format!("{name}-disk"));
        std::fs::create_dir_all(disk.join("many")).unwrap();
        for number in 0..=MOST {
            std::fs::write(disk.join(format!("many/{number}")), "").unwrap();
        }
        let large = Large { app, disk };
        large.link(".agents/artifacts", &large.disk);
        large
    }

    /// With the big folder left out of the look by the owner's file.
    fn left_out() -> Large {
        let mut large = Large::new();
        large.app.file["app"]["not_searched"] = json!([large.at(".agents/artifacts")]);
        large
    }

    fn at(&self, path: &str) -> PathBuf {
        self.app.lab.root.join(path)
    }

    fn link(&self, from: &str, to: &Path) {
        let from = self.at(from);
        std::fs::create_dir_all(from.parent().unwrap()).unwrap();
        symlink(to, from).unwrap();
    }

    fn config(&self) -> Config {
        let mut config = self.app.config();
        let looks = &mut config.app.as_mut().unwrap().looks;
        looks.entries = MOST;
        looks.at_start = Duration::from_secs(60);
        config
    }

    async fn start(&self) -> Node<LabEngine> {
        self.start_as(self.config()).await
    }

    async fn start_as(&self, config: Config) -> Node<LabEngine> {
        let mut node = Node::start(config, LabEngine::default()).await.unwrap();
        let forbid = Question::Forbid { places: Vec::new() };
        assert_eq!(node.answer(forbid, roomy()).await, Answer::Done);
        node
    }
}

impl Drop for Large {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.disk);
    }
}

async fn list(node: &mut Node<LabEngine>, path: Option<&str>) -> Answer {
    let path = path.map(str::to_owned);
    let question = Question::Folders { path, after: None };
    node.answer(question, roomy()).await
}

async fn is(node: &mut Node<LabEngine>, holder: &str, name: &str) -> Option<FolderIs> {
    let Answer::Folders { folders, .. } = list(node, Some(holder)).await else {
        panic!("{holder} is not listed");
    };
    let mut found = folders.into_iter().filter(|folder| folder.name == name);
    found.next().map(|folder| folder.is)
}

/// Counts the looks of `config`, and holds each until the flag is set.
fn held(config: &mut Config) -> (Arc<AtomicUsize>, Arc<AtomicBool>) {
    let (begun, open) = (
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicBool::new(false)),
    );
    let (count, gate) = (begun.clone(), open.clone());
    config.app.as_mut().unwrap().looks.begun = Steps::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
        let until = Instant::now() + Duration::from_secs(120);
        while !gate.load(Ordering::Relaxed) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    (begun, open)
}

/// The folder the node makes itself needs no whole look, and an existing one does.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_folder_is_had_in_a_home_over_the_bound_and_an_existing_one_is_not() {
    let large = Large::new();
    let mut node = large.start().await;
    let old = node.make(large.app.ask("old")).await;
    assert!(unfit(&old).contains("hold more than 200 files"), "{old:?}");
    let new = node.make(large.app.ask_fresh("c", "Organa")).await.unwrap();
    assert_eq!(
        (new.folder.as_str(), new.existed),
        ("FoldBots/organa", false)
    );
    assert!(answers_with_nothing(&large.app, "c").await);
    let named = Choice::Make {
        path: "FoldBots/named".into(),
    };
    let named = service::app::Make {
        folder: named,
        ..large.app.ask_fresh("d", "x")
    };
    node.make(named).await.unwrap();
    // One in a folder of the owner's may be in a folder of settings.
    large.app.folder("old");
    let inside = service::app::Make {
        folder: Choice::Make {
            path: "work/old/new".into(),
        },
        ..large.app.ask_fresh("e", "x")
    };
    unfit(&node.make(inside).await);
    assert!(!large.at("work/old/new").exists());
    // The app is told that the folders cannot be told, and gets no empty list.
    let refused = Answer::No {
        why: node_protocol::No::Folder {
            problem: FolderProblem::CannotWork,
            bot: None,
        },
    };
    assert_eq!(list(&mut node, None).await, refused);
    // Its bot comes up again with the node, and one in a folder that was there does not.
    node.keep("c", 1).await.unwrap();
    drop(node);
    large.app.kept("k", &large.app.folder("k"));
    let node = large.start().await;
    assert!(answers_with_nothing(&large.app, "c").await);
    assert!(why(&node, "k").contains("hold more than 200 files"));
}

/// Nor does it wait for a look that takes long.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_folder_does_not_wait_for_a_look_that_goes_on() {
    let large = Large::new();
    let mut config = large.config();
    let (begun, open) = held(&mut config);
    let mut node = large.start_as(config).await;
    // As the app asks for it, and hears of it: not that the computer took too long.
    let asked = Question::Make {
        at: BotAt {
            bot: "c".into(),
            generation: 1,
        },
        folder: Choice::Fresh {
            name: "Organa".into(),
        },
        publishes: Publishes::AsksToSend,
    };
    let made = node.answer(asked, roomy());
    let made = tokio::time::timeout(Duration::from_secs(60), made).await;
    let made = made.expect("it waits for the look");
    assert!(
        matches!(&made, Answer::Placed(placed) if placed.folder == "FoldBots/organa"),
        "{made:?}"
    );
    assert!(answers_with_nothing(&large.app, "c").await);
    assert_eq!(begun.load(Ordering::Relaxed), 1);
    open.store(true, Ordering::Relaxed);
}

/// What a look came to see before it failed closes the new folder too: a link that hung in the air, and one
/// to `FoldBots` itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_folder_is_not_had_where_a_link_that_was_seen_leads() {
    for to in ["FoldBots/organa", "FoldBots"] {
        let large = Large::new();
        std::fs::create_dir(large.at("FoldBots")).unwrap();
        // In the home's top, which is read before anything else.
        large.link(".zshrc", &large.at(to));
        let mut node = large.start().await;
        // The first may be made while the look goes on: it is the one that failed that is asked.
        assert!(matches!(list(&mut node, None).await, Answer::No { .. }));
        let made = node.make(large.app.ask_fresh("c", "Organa")).await;
        assert!(unfit(&made).contains("a hidden file"), "{to}: {made:?}");
    }
}

/// With the big folder left out, ordinary folders are shown and had, and what the look protects stays closed.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_left_out_makes_the_others_known() {
    let large = Large::left_out();
    for name in ["plain", "dotfiles", "tail", "inner"] {
        large.app.folder(name);
    }
    // By a link deep in a hidden folder.
    large.link(".config/a/b/c/d/zsh", &large.at("work/dotfiles"));
    // Through the one left out and out of it again.
    large.link(".zshrc", &large.disk.join("many/zshrc"));
    symlink(large.at("work/tail/zshrc"), large.disk.join("many/zshrc")).unwrap();
    // This one no link leads to: the owner said that nobody reads settings there.
    symlink(large.at("work/inner"), large.disk.join("many/inner")).unwrap();
    let mut node = large.start().await;
    for (name, shown) in [
        ("plain", Some(FolderIs::Free)),
        ("inner", Some(FolderIs::Free)),
        ("dotfiles", None),
        ("tail", None),
    ] {
        assert_eq!(is(&mut node, "work", name).await, shown, "{name}");
    }
    for name in ["dotfiles", "tail"] {
        let taken = node
            .make(large.app.ask_in("c", &large.at("work").join(name)))
            .await;
        assert!(unfit(&taken).contains("a hidden file"), "{name}: {taken:?}");
    }
    node.make(large.app.ask("plain")).await.unwrap();
}

/// What the entry of `large` leads to is searched, so `plugins`, which a link in there leads to, is closed.
/// And it is told.
async fn is_still_looked_in(large: &Large, node: &mut Node<LabEngine>, what: &str) {
    let taken = node.make(large.app.ask("plugins")).await;
    assert!(unfit(&taken).contains("a hidden file"), "{what}: {taken:?}");
    let said = node.said().join("\n");
    let told = said.contains("not_searched") && said.contains("is searched all the same");
    assert!(told, "{what}: {said}");
}

/// A home whose `.agents/x`, an entry of the file, is a link to a small folder of the other disk, `dots`.
fn with_dots() -> Large {
    let mut large = Large::new();
    std::fs::remove_file(large.at(".agents/artifacts")).unwrap();
    large.app.folder("plugins");
    let dots = large.disk.join("dots");
    std::fs::create_dir_all(dots.join("vim")).unwrap();
    symlink(large.at("work/plugins"), dots.join("vim/pack")).unwrap();
    large.link(".agents/x", &dots);
    large.app.file["app"]["not_searched"] = json!([large.at(".agents/x")]);
    large
}

/// An entry that holds what a hidden folder of the home leads to is searched, and the node starts and says so.
#[tokio::test(flavor = "multi_thread")]
async fn an_entry_that_holds_a_hidden_folder_is_searched() {
    let large = with_dots();
    large.link(".vim", &large.disk.join("dots/vim"));
    let mut node = large.start().await;
    is_still_looked_in(&large, &mut node, ".vim").await;
}

/// The script may write an entry that turns out to lead to settings. It never keeps the node from starting.
#[tokio::test(flavor = "multi_thread")]
async fn an_entry_that_will_not_do_does_not_stop_the_node() {
    let mut large = with_dots();
    large.link(".cache/pack", &large.at("work/plugins"));
    large.link(".agents/artifacts", &large.at(".cache"));
    large.app.file["app"]["not_searched"] = json!([large.at(".agents/artifacts")]);
    let mut node = large.start().await;
    is_still_looked_in(&large, &mut node, ".cache").await;
    // Told once the node starts, also when no bot waits for a look.
    drop(node);
    let mut node = large.start().await;
    assert!(node.said().join("\n").contains("not_searched"));
}

/// A bot puts a link in the place of a folder on the way of an entry.
#[tokio::test(flavor = "multi_thread")]
async fn an_entry_that_passes_through_a_bots_place_is_searched() {
    let mut large = with_dots();
    large.link(".config/vim", &large.disk.join("dots/vim"));
    let state = large.at(".bots/state");
    private(&large.at(".bots"));
    private(&state);
    large.app.file["bots"][0]["launch"]["state"] = json!(state);
    std::fs::remove_file(large.at(".agents/x")).unwrap();
    large.link(".agents/x", &state.join("big"));
    symlink(large.disk.join("dots"), state.join("big")).unwrap();
    let mut node = large.start().await;
    is_still_looked_in(&large, &mut node, "a bot's").await;
}

/// What a good look knew is known also after one that failed before it came as far, and after two.
#[tokio::test(flavor = "multi_thread")]
async fn a_look_that_fails_takes_nothing_from_what_was_known() {
    let large = Large::new();
    std::fs::remove_file(large.at(".agents/artifacts")).unwrap();
    std::fs::create_dir(large.at("FoldBots")).unwrap();
    large.link(".zz/sub/x", &large.at("FoldBots"));
    let mut config = large.config();
    let looks = &mut config.app.as_mut().unwrap().looks;
    looks.good_for = Duration::ZERO;
    looks.dear = 0;
    let mut node = large.start_as(config).await;
    let made = node.make(large.app.ask_fresh("c", "Organa")).await;
    assert!(
        unfit(&made).contains("a hidden file"),
        "the control: {made:?}"
    );
    // More than a look goes through, right where every look begins.
    for number in 0..=MOST {
        std::fs::write(large.at(&format!(".{number}")), "").unwrap();
    }
    for _ in 0..2 {
        assert!(matches!(list(&mut node, None).await, Answer::No { .. }));
        let made = node.make(large.app.ask_fresh("c", "Organa")).await;
        assert!(unfit(&made).contains("a hidden file"), "{made:?}");
    }
}

/// A bot that was made and not kept waits at a start of the node as any other.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_not_kept_yet_waits_for_the_look_at_a_start() {
    let large = Large::new();
    let mut node = large.start().await;
    node.make(large.app.ask_fresh("c", "Organa")).await.unwrap();
    drop(node);
    let mut config = large.config();
    config.app.as_mut().unwrap().looks.at_start = Duration::from_secs(2);
    let (_, open) = held(&mut config);
    let node = large.start_as(config).await;
    assert!(why(&node, "c").contains("still looks"));
    open.store(true, Ordering::Relaxed);
}

/// A bot that is stopped and comes back is judged as at a start: the one in a folder the node made waits for a
/// look that goes on, and comes up by itself when that failed. One in a folder that was there does not.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_comes_back_waits_as_at_a_start() {
    let large = Large::new();
    let mut config = large.config();
    config.app.as_mut().unwrap().looks.at_start = Duration::from_millis(200);
    let (_, open) = held(&mut config);
    large.app.kept("k", &large.app.folder("k"));
    let mut node = large.start_as(config).await;
    node.make(large.app.ask_fresh("c", "Organa")).await.unwrap();
    node.keep("c", 1).await.unwrap();
    // A change of what it may publish asks for no folder, and the bot runs on.
    let change = Change {
        folder: None,
        publishes: Some(service::records::Publishes::AsksAlways),
    };
    node.change("c", 1, change).await.unwrap();
    node.keep("c", 1).await.unwrap();
    assert!(answers_with_nothing(&large.app, "c").await);
    for bot in ["c", "k"] {
        node.stop(bot, 1).await.unwrap();
        let now = Instant::now();
        let soon = Limit {
            work: now + Duration::from_millis(200),
            end: now + Duration::from_secs(60),
        };
        node.take_back_within(bot, 1, soon).await.unwrap();
        assert!(why(&node, bot).contains("still looks"), "{bot}");
    }
    open.store(true, Ordering::Relaxed);
    let until = Instant::now() + Duration::from_secs(120);
    while node.list().iter().all(|bot| bot.runs.is_err()) {
        assert!(Instant::now() < until, "{:?}", node.said());
        node.go_on().await;
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(answers_with_nothing(&large.app, "c").await);
    assert!(why(&node, "k").contains("hold more than 200 files"));
}

/// A folder left out that leads to settings later is looked in again.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_left_out_that_comes_to_lead_to_settings_is_looked_in() {
    let large = Large::left_out();
    large.link(".config/x", &large.app.folder("dotfiles"));
    let config = large.config();
    std::fs::remove_file(large.at(".agents/artifacts")).unwrap();
    large.link(".agents/artifacts", &large.at(".config"));
    let mut node = large.start_as(config).await;
    assert_eq!(is(&mut node, "work", "dotfiles").await, None);
}

/// A list does not wait for a look that is made again: it shows what the last one knew. To have a folder is
/// judged by the new one.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_shows_what_was_known_while_a_look_is_made_again() {
    let large = Large::left_out();
    let dots = large.app.folder("dots");
    let mut config = large.config();
    let (begun, open) = held(&mut config);
    let looks = &mut config.app.as_mut().unwrap().looks;
    looks.good_for = Duration::ZERO;
    looks.dear = 0;
    open.store(true, Ordering::Relaxed);
    let mut node = large.start_as(config).await;
    assert_eq!(is(&mut node, "work", "dots").await, Some(FolderIs::Free));
    open.store(false, Ordering::Relaxed);
    large.link(".config/x", &dots);
    let listed = is(&mut node, "work", "dots");
    let listed = tokio::time::timeout(Duration::from_secs(60), listed).await;
    assert_eq!(listed.expect("the list waits"), Some(FolderIs::Free));
    let now = Instant::now();
    let soon = Limit {
        work: now + Duration::from_millis(200),
        end: now + Duration::from_millis(400),
    };
    let late = node.make_within(large.app.ask_in("c", &dots), soon).await;
    assert!(matches!(late, Err(No::TooLong(_))), "{late:?}");
    assert_eq!(begun.load(Ordering::Relaxed), 2, "one look at a time");
    open.store(true, Ordering::Relaxed);
    let taken = node.make(large.app.ask_in("c", &dots)).await;
    assert!(unfit(&taken).contains("a hidden file"), "{taken:?}");
}
