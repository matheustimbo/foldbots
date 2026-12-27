//! The folder a bot from the app works in: which ones the configuration, the other bots and the service
//! that asks keep from it, the new one, and what becomes of each when something changes. What an
//! ordinary folder is, is tested where it is judged (`src/folders/tests.rs`), and mounts in the node
//! suite.

#![allow(clippy::unwrap_used)]

use crate::support;

use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use node_protocol::{Answer, BotAt, Choice, FolderIs, FolderProblem, Placed, Publishes, Question};
use serde_json::{Value, json};
use service::Node;
use service::app::{Change, Limit, Make, No};
use service::config::{Config, OwnerKind};
use service::folders::Unfit;
use service::records::{self, State};
use service::steps::Steps;
use support::app::*;
use support::*;

async fn forbid(node: &mut Node<LabEngine>, places: &[&Path]) -> Answer {
    let places = places.iter().map(|p| p.to_str().unwrap().into()).collect();
    node.answer(Question::Forbid { places }, roomy()).await
}

/// The folders in `path` as the app is shown them.
async fn listed(node: &mut Node<LabEngine>, path: Option<&str>) -> Result<Vec<String>, Answer> {
    let path = path.map(str::to_owned);
    let question = Question::Folders { path, after: None };
    match node.answer(question, roomy()).await {
        Answer::Folders { folders, more } => {
            assert!(!more);
            Ok(folders.into_iter().map(|folder| folder.name).collect())
        }
        no => Err(no),
    }
}

async fn shown(node: &mut Node<LabEngine>, path: &str) -> Option<FolderIs> {
    let (holder, name) = match path.rsplit_once('/') {
        Some((holder, name)) => (Some(holder.to_owned()), name),
        None => (None, path),
    };
    let question = Question::Folders {
        path: holder,
        after: None,
    };
    match node.answer(question, roomy()).await {
        Answer::Folders { folders, .. } => folders
            .into_iter()
            .find(|folder| folder.name == name)
            .map(|folder| folder.is),
        _ => None,
    }
}

/// Neither `path` nor a folder in it is shown, opened or taken, typed or tapped, and the folder that
/// holds it is not taken.
#[track_caller]
fn never(runtime: &tokio::runtime::Runtime, app: &App, node: &mut Node<LabEngine>, path: &str) {
    let inside = format!("{path}/inside");
    std::fs::create_dir_all(app.lab.root.join(&inside)).unwrap();
    runtime.block_on(async {
        assert_eq!(shown(node, path).await, None, "{path} is shown");
        for path in [path, inside.as_str()] {
            let opened = listed(node, Some(path)).await;
            assert!(
                matches!(
                    opened,
                    Err(Answer::No {
                        why: node_protocol::No::Folder {
                            problem: FolderProblem::NotAllowed,
                            bot: None
                        }
                    })
                ),
                "{path}: {opened:?}"
            );
            let taken = node.make(app.ask_in("d", Path::new(path))).await;
            assert_eq!(problem(&taken), FolderProblem::NotAllowed, "{path}");
        }
        if let Some((holder, _)) = path.rsplit_once('/') {
            let taken = node.make(app.ask_in("d", Path::new(holder))).await;
            unfit(&taken);
        }
    });
}

fn problem(answer: &Result<Placed, No>) -> FolderProblem {
    match answer {
        Err(No::Folder(Unfit { problem, .. })) => *problem,
        _ => panic!("no refusal of a folder: {answer:?}"),
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Runtime::new().unwrap()
}

/// A node on `file`, told that nothing is the service's that asks.
fn told_nothing(
    runtime: &tokio::runtime::Runtime,
    app: &App,
    file: &Value,
    also: &[(&str, &str, OwnerKind)],
) -> Node<LabEngine> {
    runtime.block_on(async {
        let config = app.lab.config(file);
        for (field, path, kind) in also {
            let path = app.lab.root.join(path);
            config.owner.check(field, &path, *kind).unwrap();
        }
        let mut node = Node::start(config, LabEngine::default()).await.unwrap();
        assert_eq!(forbid(&mut node, &[]).await, Answer::Done);
        node
    })
}

// What the configuration keeps from the app's bots, each a row of the design's table.

#[test]
fn never_the_folder_of_a_claude_login_the_file_names() {
    let (runtime, mut app) = (runtime(), App::new(&[]));
    let login = app.folder("logins/one");
    let text = json!({"claudeAiOauth": {"accessToken": "sk-ant-oat01-MADE-UP",
                                        "refreshToken": "sk-ant-ort01-MADE-UP"}});
    std::fs::write(login.join(".credentials.json"), text.to_string()).unwrap();
    std::fs::set_permissions(
        login.join(".credentials.json"),
        PermissionsExt::from_mode(0o600),
    )
    .unwrap();
    let mut file = app.file.clone();
    file["app"]["bot"]["model_credential"] = json!(LOGIN);
    file["app"]["bot"]["claude_config_dir"] = json!(login);
    let mut node = told_nothing(&runtime, &app, &file, &[]);
    never(&runtime, &app, &mut node, "work/logins/one");
    drop(node);
    // One that a bot of the file names, the same.
    app.file["bots"] = json!([app.lab.bot("a")]);
    app.file["bots"][0]["model_credential"] = json!(LOGIN);
    app.file["bots"][0]["claude_config_dir"] = json!(login);
    let mut node = told_nothing(&runtime, &app, &app.file, &[]);
    never(&runtime, &app, &mut node, "work/logins/one");
    drop(node);
    // One that only a bot the node refuses names.
    let bot = &mut app.file["bots"][0];
    bot.as_object_mut().unwrap().remove("model_credential");
    let mut node = told_nothing(&runtime, &app, &app.file, &[]);
    assert_eq!(node.refused().len(), 1);
    never(&runtime, &app, &mut node, "work/logins/one");
}

#[test]
fn never_the_folders_of_the_node_itself() {
    let (runtime, mut app) = (runtime(), App::new(&["a"]));
    for name in ["policies", "keys", "programs"] {
        app.folder(name);
    }
    let work = app.lab.root.join("work");
    std::fs::rename(app.lab.root.join("policy.json"), work.join("policies/p")).unwrap();
    std::fs::rename(app.lab.root.join("key"), work.join("keys/key")).unwrap();
    std::fs::copy("/usr/bin/true", work.join("programs/launcher")).unwrap();
    private(&work.join("run"));
    app.file["policy"] = json!(work.join("policies/p"));
    app.file["upstream"]["credential"] = json!(work.join("keys/key"));
    app.file["launcher"] = json!(work.join("programs/launcher"));
    app.file["run"] = json!(work.join("run"));
    private(&work.join("records"));
    app.file["app"]["home"] = json!(work.join("records"));
    let mut node = told_nothing(&runtime, &app, &app.file, &[]);
    for name in ["policies", "keys", "programs", "run", "records"] {
        never(&runtime, &app, &mut node, &format!("work/{name}"));
    }
    runtime.block_on(async {
        assert_eq!(shown(&mut node, "work").await, Some(FolderIs::OpenOnly));
    });
}

#[test]
fn never_the_places_of_the_service_that_asks() {
    let (runtime, app) = (runtime(), App::new(&["a"]));
    let mut node = told_nothing(&runtime, &app, &app.file, &[]);
    let store = app.folder("central/store");
    runtime.block_on(async {
        let before = shown(&mut node, "work/central/store").await;
        assert_eq!(before, Some(FolderIs::Free), "the control");
        assert_eq!(forbid(&mut node, &[&store]).await, Answer::Done);
        // What is told later joins it and takes nothing off.
        let later = app.folder("central/page");
        assert_eq!(forbid(&mut node, &[&later]).await, Answer::Done);
    });
    never(&runtime, &app, &mut node, "work/central/store");
    never(&runtime, &app, &mut node, "work/central/page");
}

#[test]
fn never_the_engines_folders() {
    let (runtime, app) = (runtime(), App::new(&["a"]));
    app.folder("engine/base");
    app.folder("engine/session");
    std::fs::write(app.lab.root.join("work/engine/session/key"), "made up").unwrap();
    std::fs::set_permissions(
        app.lab.root.join("work/engine/session/key"),
        PermissionsExt::from_mode(0o600),
    )
    .unwrap();
    let also = [
        ("engine.base_dir", "work/engine/base", OwnerKind::Folder),
        (
            "engine.session",
            "work/engine/session/key",
            OwnerKind::Secret,
        ),
    ];
    let mut node = told_nothing(&runtime, &app, &app.file, &also);
    never(&runtime, &app, &mut node, "work/engine/base");
    never(&runtime, &app, &mut node, "work/engine/session");
}

/// The owner's shell looks in them. The setup names each in `never`.
#[test]
fn never_a_folder_of_programs_nor_the_set_around_it() {
    let (runtime, mut app) = (runtime(), App::new(&["a"]));
    for path in ["flutter/bin", "flutter/packages", "scripts/bin", "tools"] {
        app.folder(path);
    }
    std::fs::copy("/usr/bin/true", app.lab.root.join("work/tools/gitfilter")).unwrap();
    app.file["app"]["never"] = json!([
        app.lab.root.join("work/flutter/bin"),
        app.lab.root.join("work/scripts/bin")
    ]);
    app.file["app"]["bot"]["launch"]["tools"]["gitfilter"] =
        json!(app.lab.root.join("work/tools/gitfilter"));
    let mut node = told_nothing(&runtime, &app, &app.file, &[]);
    for path in [
        "work/flutter/bin",
        "work/flutter",
        "work/scripts/bin",
        "work/tools",
    ] {
        never(&runtime, &app, &mut node, path);
    }
    runtime.block_on(async {
        // Alone, a `bin` says nothing of the folder around it, which only holds it.
        let around = shown(&mut node, "work/scripts").await;
        assert_eq!(around, Some(FolderIs::OpenOnly));
    });
}

/// The first bot's test keeps every version in one folder, each with a script that the owner runs outside any
/// jail when they go back to it. `scripts/first-bot.sh` names that one folder in `never`.
#[test]
fn never_the_folder_of_a_first_test_nor_an_old_version_in_it() {
    let (runtime, mut app) = (runtime(), App::new(&["a"]));
    let test = app.folder("tries/foldbots-test");
    for path in ["v/1", "v/2", "update/source/scripts"] {
        app.folder(&format!("tries/foldbots-test/{path}"));
    }
    private(&test.join("app"));
    app.file["app"]["home"] = json!(test.join("app"));
    symlink(test.join("v/1"), app.lab.root.join("work/shortcut")).unwrap();
    app.file["app"]["never"] = json!([]);
    let mut node = told_nothing(&runtime, &app, &app.file, &[]);
    runtime.block_on(async {
        let open = shown(&mut node, "work/tries/foldbots-test/v/1").await;
        assert_eq!(open, Some(FolderIs::Free), "the control");
    });
    drop(node);
    app.file["app"]["never"] = json!([test]);
    let mut node = told_nothing(&runtime, &app, &app.file, &[]);
    for path in ["v/1", "v/2", "v", "update/source/scripts", "update"] {
        let path = format!("work/tries/foldbots-test/{path}");
        never(&runtime, &app, &mut node, &path);
    }
    // The folder itself, and with it `work/tries`, which holds it.
    never(&runtime, &app, &mut node, "work/tries/foldbots-test");
    runtime.block_on(async {
        for path in ["work/shortcut", "work/shortcut/bin"] {
            let taken = node.make(app.ask_in("d", Path::new(path))).await;
            unfit(&taken);
        }
        assert_eq!(shown(&mut node, "work/shortcut").await, None);
    });
}

#[test]
fn never_the_places_of_a_bot_of_the_file_but_its_project_is_shown_closed() {
    let (runtime, app) = (runtime(), App::new(&["a"]));
    let mut node = told_nothing(&runtime, &app, &app.file, &[]);
    for place in ["a-private", "a-state", "exits/a"] {
        never(&runtime, &app, &mut node, place);
    }
    runtime.block_on(async {
        let taken = FolderIs::TakenByBot { bot: "a".into() };
        assert_eq!(shown(&mut node, "a-project").await, Some(taken));
        let no = |bot: &str| Answer::No {
            why: node_protocol::No::Folder {
                problem: FolderProblem::TakenByBot,
                bot: Some(bot.into()),
            },
        };
        assert_eq!(listed(&mut node, Some("a-project")).await, Err(no("a")));
        node.make(app.ask("c")).await.unwrap();
        let taken = FolderIs::TakenByBot { bot: "c".into() };
        assert_eq!(shown(&mut node, "work/c").await, Some(taken));
        assert_eq!(shown(&mut node, "work").await, Some(FolderIs::HoldsBot));
        assert_eq!(listed(&mut node, Some("work/c")).await, Err(no("c")));
    });
}

/// A home where everything is, as an owner has it: only what is ordinary is shown.
#[test]
fn a_home_shows_the_app_only_what_is_ordinary() {
    let (runtime, app) = (runtime(), App::new(&["a"]));
    let app = app.on_login();
    let home = app.lab.root.clone();
    for path in [
        ".ssh",
        ".config/app",
        ".local/bin",
        "bin",
        "go/bin",
        "snap",
        "Projetos/site",
        "Documentos",
        "copia/.gnupg",
        "never/env",
    ] {
        std::fs::create_dir_all(home.join(path)).unwrap();
    }
    std::fs::create_dir_all(home.join("dotfiles/zsh")).unwrap();
    std::fs::write(home.join("dotfiles/zsh/rc"), "").unwrap();
    symlink(home.join("dotfiles/zsh/rc"), home.join(".zshrc")).unwrap();
    symlink(home.join("Projetos"), home.join("atalho")).unwrap();
    std::fs::create_dir(home.join("aberta")).unwrap();
    std::fs::set_permissions(home.join("aberta"), PermissionsExt::from_mode(0o777)).unwrap();
    std::fs::write(home.join("notas.txt"), "").unwrap();
    let mut node = told_nothing(&runtime, &app, &app.file, &[]);
    runtime.block_on(async {
        let shown = listed(&mut node, None).await.unwrap();
        // The lab's own folders for its bot are of the home too.
        let expected = [
            "FoldBots",
            "a-home",
            "a-project",
            "Documentos",
            "dotfiles",
            "exits",
            "Projetos",
        ];
        assert_eq!(shown, expected);
        assert_eq!(listed(&mut node, Some("dotfiles")).await.unwrap(), [""; 0]);
    });
}

// What the service that asks says is its own.

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_listed_or_made_before_the_first_word_of_what_is_forbidden() {
    let app = App::new(&["a"]);
    let mut node = app.start(&LabEngine::default()).await;
    let first = Answer::No {
        why: node_protocol::No::ForbidFirst,
    };
    assert_eq!(listed(&mut node, None).await, Err(first.clone()));
    let make = |bot: &str| Question::Make {
        at: node_protocol::BotAt {
            bot: bot.into(),
            generation: 1,
        },
        folder: app.there(&app.folder(bot)),
        publishes: node_protocol::Publishes::AsksToSend,
    };
    assert_eq!(node.answer(make("c"), roomy()).await, first);
    // One that is no word leaves it unsaid.
    for places in [vec!["relative"], vec!["/x/../y"], vec!["/x"; 17]] {
        let places = places.into_iter().map(str::to_owned).collect();
        let said = node.answer(Question::Forbid { places }, roomy()).await;
        let no = node_protocol::No::NotUnderstood;
        assert_eq!(said, Answer::No { why: no });
    }
    assert_eq!(listed(&mut node, None).await, Err(first));
    assert_eq!(forbid(&mut node, &[]).await, Answer::Done);
    let made = node.answer(make("c"), roomy()).await;
    assert!(matches!(made, Answer::Placed(_)), "{made:?}");
}

/// One that works where the service that asks says is its own runs no more, and stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_where_nobody_may_work_stops_running_and_stays() {
    let app = App::new(&["a"]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    for bot in ["c", "d"] {
        node.make(app.ask(bot)).await.unwrap();
        node.keep(bot, 1).await.unwrap();
    }
    let store = app.folder("c").join("store");
    for _ in 0..2 {
        assert_eq!(forbid(&mut node, &[&store]).await, Answer::Done);
        assert!(!app.socket("c").exists() && !engine.registered().contains_key("c"));
        assert_eq!(state(&node, "c"), State::Kept);
        assert!(
            why(&node, "c").contains("service that asks"),
            "{}",
            why(&node, "c")
        );
    }
    let said = node.said();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("bot c") && said[0].contains("runs no more"));
    assert!(answers(&app, "a").await && answers_with_nothing(&app, "d").await);
    // It does not come back while the node knows.
    node.stop("c", 1).await.unwrap();
    node.take_back("c", 1).await.unwrap();
    assert!(!app.socket("c").exists());
    assert!(why(&node, "c").contains("service that asks"));
}

/// One bot whose program cannot be removed, or whose engine does not answer in the time there is, does
/// not leave the others working there.
#[tokio::test(flavor = "multi_thread")]
async fn forbid_ends_the_work_of_every_bot_there_whatever_one_leaves() {
    for silent in [false, true] {
        let app = App::new(&["a"]);
        let store = app.folder("store");
        for bot in ["c", "d", "e"] {
            app.kept(bot, &app.folder(&format!("store/{bot}")));
        }
        let engine = LabEngine {
            // The one of the first bot that is taken down: the start asks once, and once for each.
            hang_listing: silent.then_some(5),
            ..LabEngine::default()
        };
        let mut node = app.start(&engine).await;
        for bot in ["c", "d", "e"] {
            assert!(answers_with_nothing(&app, bot).await, "the control: {bot}");
        }
        let run = app.lab.root.join("run/c");
        let mode = |mode| std::fs::set_permissions(&run, PermissionsExt::from_mode(mode)).unwrap();
        mode(if silent { 0o700 } else { 0o500 });
        let places = vec![store.to_str().unwrap().to_owned()];
        let question = Question::Forbid { places };
        let answer = node.answer(question.clone(), soon_over(200, 400)).await;
        let why = match silent {
            true => node_protocol::No::TooLong,
            false => node_protocol::No::Unfinished,
        };
        assert_eq!(answer, Answer::No { why });
        for bot in ["c", "d", "e"] {
            assert!(!app.socket(bot).exists(), "silent {silent}: {bot} works on");
            assert_eq!(
                app.lab.program(bot).exists(),
                !silent && bot == "c",
                "{bot}"
            );
        }
        assert!(answers(&app, "a").await);
        mode(0o700);
        assert_eq!(node.answer(question, roomy()).await, Answer::Done);
        for bot in ["c", "d", "e"] {
            assert!(!engine.registered().contains_key(bot), "{bot}");
            assert_eq!(state(&node, bot), State::Kept);
        }
    }
}

/// A `~/.claude/settings.json` that is a link into a folder of the home: who writes there says what
/// runs when the owner opens Claude Code.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_the_owners_settings_are_linked_from_is_no_bots() {
    let app = App::new(&["a"]);
    let dots = app.lab.root.join("dotfiles/claude");
    std::fs::create_dir_all(&dots).unwrap();
    std::fs::create_dir_all(app.lab.root.join(".claude")).unwrap();
    let kept = app.folder("kept");
    app.kept("k", &kept);
    std::fs::write(dots.join("settings.json"), "{}").unwrap();
    let links = [("settings.json", &dots), ("rules", &kept)];
    for (name, to) in links {
        symlink(to.join(name), app.lab.root.join(".claude").join(name)).unwrap();
    }
    let mut node = app.start(&LabEngine::default()).await;
    // One that was a bot's before the link was made does not start.
    assert!(
        refusal(&node, "k").contains("a hidden file"),
        "{:?}",
        node.refused()
    );
    assert_eq!(forbid(&mut node, &[]).await, Answer::Done);
    assert_eq!(shown(&mut node, "dotfiles/claude").await, None);
    let taken = node.make(app.ask_in("c", &dots)).await;
    assert_eq!(problem(&taken), FolderProblem::NotAllowed);
}

/// What a bot writes in a place of its own, wherever that is, says nothing of where the owner's settings
/// are: no bot closes another's folder, nor all of them, from there. FoldBots itself is in a hidden
/// folder of the home.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_a_bot_writes_in_its_own_places_closes_a_folder() {
    type Writes = fn(&App, &Path);
    let writes: [(&str, Writes); 4] = [
        ("a link to where the bots work", |app, own| {
            symlink(app.lab.root.join("work"), own.join("x")).unwrap();
        }),
        ("folders one inside another", |_, own| {
            let deep: PathBuf = std::iter::repeat_n("d", 70).collect();
            std::fs::create_dir_all(own.join(deep)).unwrap();
        }),
        ("`npm link` in its own project", |app, own| {
            let at = own.join(".npm/lib/node_modules");
            std::fs::create_dir_all(&at).unwrap();
            symlink(app.folder("a"), at.join("a")).unwrap();
        }),
        ("a link behind one of the owner's", |app, own| {
            symlink(app.lab.root.join("work/b"), own.join("tool")).unwrap();
            let tools = app.lab.root.join(".tools");
            std::fs::create_dir_all(&tools).unwrap();
            symlink(own.join("tool"), tools.join("tool")).unwrap();
        }),
    ];
    for (what, write) in writes {
        // In the places of a bot from the app, and in each place of one of the file, all hidden.
        for of_the_file in [None, Some("state"), Some("project"), Some("private")] {
            let mut app = App::with_own(".foldbots", &["f"]);
            for bot in ["a", "b"] {
                app.kept(bot, &app.folder(bot));
            }
            let own = match of_the_file {
                None => app.places("a").join("g1/state"),
                Some(place) => {
                    let own = app.lab.root.join(".bots").join(place);
                    private(&app.lab.root.join(".bots"));
                    private(&own);
                    app.file["bots"][0]["launch"][place] = json!(own);
                    own
                }
            };
            write(&app, &own);
            let mut node = app.start(&LabEngine::default()).await;
            let what = format!("{what}, of the file: {of_the_file:?}");
            assert_eq!(refusal(&node, "a"), "", "{what}");
            assert_eq!(refusal(&node, "b"), "", "{what}");
            assert_eq!(forbid(&mut node, &[]).await, Answer::Done);
            node.make(app.ask("c")).await.expect(&what);
            // The control: a link of the owner's own settings, beside those places.
            let settings = app.lab.root.join(".config");
            std::fs::create_dir_all(&settings).unwrap();
            symlink(app.lab.root.join("work"), settings.join("x")).unwrap();
            drop(node);
            let node = app.start(&LabEngine::default()).await;
            for bot in ["a", "b"] {
                assert!(refusal(&node, bot).contains("a hidden file"), "{what}");
            }
        }
    }
}

/// The owner's settings are linked into a bot's folder. What the bot links to from there is its word, and
/// closes no other folder.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_that_ends_in_a_bots_folder_is_followed_no_further() {
    for of in ["nobody", "a bot from the app", "a bot of the file"] {
        let mut app = App::new(&["a"]);
        let (k, other) = (app.folder("k"), app.folder("other"));
        match of {
            "a bot from the app" => app.kept("k", &k),
            "a bot of the file" => app.file["bots"][0]["launch"]["project"] = json!(k),
            _ => {}
        }
        std::fs::create_dir(k.join("sub")).unwrap();
        std::fs::create_dir(app.lab.root.join(".tools")).unwrap();
        symlink(k.join("sub"), app.lab.root.join(".tools/sub")).unwrap();
        symlink(&other, k.join("sub/x")).unwrap();
        let mut node = app.start(&LabEngine::default()).await;
        let made = node.make(app.ask_in("d", &other)).await;
        match of {
            // The control: the owner made both links.
            "nobody" => assert!(unfit(&made).contains("a hidden file"), "{made:?}"),
            _ => _ = made.expect(of),
        }
    }
}

/// Looks for links that begin, and do not end until this is dropped.
struct HeldLook {
    gate: Option<Gate>,
    begun: Arc<AtomicUsize>,
}

impl HeldLook {
    fn of(config: &mut Config) -> HeldLook {
        HeldLook::after(0, config)
    }

    /// The first `free` looks end as they do.
    fn after(free: usize, config: &mut Config) -> HeldLook {
        let gate = Gate(Arc::new(AtomicBool::new(false)));
        let (open, begun) = (gate.0.clone(), Arc::new(AtomicUsize::new(0)));
        let count = begun.clone();
        let looks = &mut config.app.as_mut().unwrap().looks;
        looks.at_start = Duration::from_millis(200);
        looks.begun = Steps::new(move || {
            let before = count.fetch_add(1, Ordering::Relaxed);
            while before >= free && !open.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let gate = Some(gate);
        HeldLook { gate, begun }
    }

    /// Lets it end, and has the node go on until `done`.
    async fn ends(&mut self, node: &mut Node<LabEngine>, done: impl Fn(&Node<LabEngine>) -> bool) {
        self.gate = None;
        for _ in 0..2000 {
            node.go_on().await;
            if done(node) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("nothing came of it: {:?}", node.said());
    }
}

/// A late look holds up neither the start nor the file's bots, and is no word that no link is there. The
/// bots that wait for it come up by themselves, or are refused then.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_look_holds_up_only_the_bots_from_the_app() {
    let app = App::new(&["a"]);
    let (linked, free) = (app.folder("linked"), app.folder("free"));
    app.kept("k", &linked);
    app.kept("m", &free);
    std::fs::create_dir(app.lab.root.join(".config")).unwrap();
    symlink(&linked, app.lab.root.join(".config/x")).unwrap();
    let engine = LabEngine::default();
    let program = app.lab.program("k");
    // One an earlier run left.
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::set_permissions(program.parent().unwrap(), PermissionsExt::from_mode(0o700)).unwrap();
    std::fs::write(&program, "").unwrap();
    let mut config = app.config();
    let mut look = HeldLook::of(&mut config);
    let mut node = Node::start(config, engine.clone()).await.unwrap();
    assert!(answers(&app, "a").await);
    for bot in ["k", "m"] {
        assert!(
            why(&node, bot).contains("still looks"),
            "{}",
            why(&node, bot)
        );
        assert!(
            !app.socket(bot).exists() && !app.lab.program(bot).exists(),
            "{bot}"
        );
    }
    let said = node.said().join("\n");
    assert!(
        said.contains("the bots from the app wait: the node still looks"),
        "{said}"
    );
    // It is for good, and what it waits for is told, not passed over.
    node.keep("m", 1).await.unwrap();
    let again = node
        .make_within(app.ask_in("m", &free), soon_over(200, 400))
        .await;
    assert!(
        matches!(&again, Err(No::DoesNotRun(why)) if why.contains("still looks")),
        "{again:?}"
    );
    let new = node.make_within(app.ask("c"), soon_over(200, 400)).await;
    assert!(matches!(new, Err(No::TooLong(_))), "{new:?}");
    assert!(!app.record("c").exists());
    node.go_on().await;
    assert!(!app.socket("k").exists() && !app.socket("m").exists());
    look.ends(&mut node, |node| {
        node.list().iter().any(|bot| bot.runs.is_ok())
    })
    .await;
    assert_eq!(
        look.begun.load(Ordering::Relaxed),
        1,
        "one look for all of it"
    );
    assert!(answers_with_nothing(&app, "m").await);
    assert!(
        refusal(&node, "k").contains("a hidden file"),
        "{}",
        refusal(&node, "k")
    );
    assert!(why(&node, "k").contains("a hidden file"));
    assert!(!app.lab.program("k").exists());
    let said = node.said().join("\n");
    assert!(
        said.contains("bot m: serving at ") && said.contains("bot k: refused: "),
        "{said}"
    );
    node.go_on().await;
    assert_eq!(node.said(), Vec::<String>::new());
}

/// An engine that takes the registration of `bot` once the flag is set.
fn slow_for(bot: &str) -> (LabEngine, Arc<AtomicBool>) {
    let answers = Arc::new(AtomicBool::new(false));
    let engine = LabEngine {
        slow_register: Some((bot.into(), answers.clone())),
        ..LabEngine::default()
    };
    (engine, answers)
}

/// How often `engine` was asked to register `bot`.
fn times_asked(engine: &LabEngine, bot: &str) -> usize {
    let line = format!("register {bot}");
    let asked = engine.seen.all();
    asked.iter().filter(|asked| **asked == line).count()
}

/// Goes on with `node`, as it does by itself, until `engine` is asked to register `bot`.
async fn asked_for(node: &mut Node<LabEngine>, engine: &LabEngine, bot: &str) {
    for _ in 0..2000 {
        let held = tokio::time::timeout(Duration::from_secs(60), node.go_on());
        held.await.expect("the start holds the node");
        if times_asked(engine, bot) > 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("nobody asked for {bot}: {:?}", node.said());
}

/// Takes in the start that goes on beside `node`.
async fn takes_in(node: &mut Node<LabEngine>) {
    let ended = tokio::time::timeout(Duration::from_secs(300), node.arrival());
    ended.await.expect("the start beside the node ends");
    node.go_on().await;
}

/// A bot that waited has as long to come up as at a start, and the node goes on meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_waited_comes_up_however_slow_the_engine_is() {
    let app = App::new(&["a"]);
    app.kept("k", &app.folder("k"));
    app.kept("m", &app.folder("m"));
    let (engine, answers) = slow_for("k");
    let mut config = app.config();
    let mut look = HeldLook::of(&mut config);
    let mut node = Node::start(config, engine.clone()).await.unwrap();
    look.gate = None;
    asked_for(&mut node, &engine, "k").await;
    // The node is not held: it makes another bot, and says how this one stands.
    let stands = why(&node, "k");
    assert!(stands.contains("still starts it"), "{stands}");
    node.make(app.ask("d")).await.unwrap();
    assert!(answers_with_nothing(&app, "d").await);
    // It has its share of what the bots may take: three that run or come leave no room for a fourth.
    let room = service::Room {
        descriptors: 3 * service::fds::per_bot(LAB_DESCRIPTORS_PER_CALL),
        memory: u64::MAX,
    };
    let full = node.make_with(app.ask("e"), room, roomy()).await;
    assert!(matches!(full, Err(No::Full(_))), "{full:?}");
    // What changes meanwhile starts nothing twice.
    let change = Change {
        folder: None,
        publishes: Some(records::Publishes::AsksAlways),
    };
    node.change("k", 1, change).await.unwrap();
    node.keep("k", 1).await.unwrap();
    node.go_on().await;
    assert_eq!(times_asked(&engine, "m"), 0, "one at a time");
    answers.store(true, Ordering::Relaxed);
    takes_in(&mut node).await;
    assert!(answers_with_nothing(&app, "k").await);
    takes_in(&mut node).await;
    assert!(answers_with_nothing(&app, "m").await);
    let said = node.said().join("\n");
    for bot in ["k", "m"] {
        assert!(said.contains(&format!("bot {bot}: serving at ")), "{said}");
        assert_eq!(times_asked(&engine, bot), 1, "{bot}");
    }
    assert!(node.refused().is_empty(), "{:?}", node.refused());
}

/// It is started once. When its time is over it is refused, as at a start, and the next one comes up.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_waited_and_has_had_its_time_is_refused() {
    let app = App::new(&["a"]);
    app.kept("k", &app.folder("k"));
    app.kept("m", &app.folder("m"));
    let (engine, _) = slow_for("k");
    let mut config = app.config();
    let mut look = HeldLook::of(&mut config);
    // Long enough for the one the engine answers for.
    config.app.as_mut().unwrap().up_within = Duration::from_secs(10);
    let mut node = Node::start(config, engine.clone()).await.unwrap();
    look.gate = None;
    asked_for(&mut node, &engine, "k").await;
    takes_in(&mut node).await;
    let told = refusal(&node, "k");
    assert!(told.contains("cut short"), "{told}");
    let no = node.list().into_iter().find(|l| l.bot == "k").unwrap().runs;
    assert!(matches!(no, Err(No::NotStarted(_))), "{no:?}");
    assert!(!app.lab.program("k").exists() && !app.socket("k").exists());
    takes_in(&mut node).await;
    assert!(answers_with_nothing(&app, "m").await);
    let said = node.said().join("\n");
    assert!(said.contains("bot k: refused: it took too long"), "{said}");
    node.go_on().await;
    assert_eq!(times_asked(&engine, "k"), 1);
}

/// Whoever ends a bot that is coming up ends its start: nothing of it runs later. Whoever asks for it waits
/// for that start.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_is_coming_up_is_stopped_taken_back_and_asked_for_as_any() {
    for what in [
        "stopped",
        "taken back",
        "asked for",
        "asked for, and cut",
        "left by the node",
    ] {
        let app = App::new(&["a"]);
        let folder = app.folder("k");
        app.kept("k", &folder);
        if what != "stopped" {
            app.write("k", &app.text("k", &folder, "asksToSend", &json!("held")));
        }
        let (engine, answers) = slow_for("k");
        let mut config = app.config();
        let mut look = HeldLook::of(&mut config);
        let mut node = Node::start(config, engine.clone()).await.unwrap();
        look.gate = None;
        asked_for(&mut node, &engine, "k").await;
        let program = app.lab.program("k");
        assert!(app.socket("k").exists() && program.exists(), "{what}");
        match what {
            "stopped" => {
                node.stop("k", 1).await.unwrap();
                assert!(!app.socket("k").exists() && !program.exists());
                answers.store(true, Ordering::Relaxed);
                node.go_on().await;
                assert!(!engine.registered().contains_key("k"));
                assert_eq!(why(&node, "k"), No::Stopped.to_string());
                node.take_back("k", 1).await.unwrap();
                assert!(answers_with_nothing(&app, "k").await);
            }
            "taken back" => {
                // The engine may still take it, so its record stays a while.
                let back = node.take_back("k", 1).await;
                assert!(matches!(back, Err(No::Stays(_))), "{back:?}");
                assert!(!app.socket("k").exists() && !program.exists());
            }
            "asked for" => {
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    answers.store(true, Ordering::Relaxed);
                });
                node.make(app.ask_in("k", &folder)).await.unwrap();
                assert!(answers_with_nothing(&app, "k").await);
                assert_eq!(times_asked(&engine, "k"), 1);
            }
            "left by the node" => {
                drop(node);
                for _ in 0..2000 {
                    if !app.socket("k").exists() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                assert!(!app.socket("k").exists());
                answers.store(true, Ordering::Relaxed);
            }
            _ => {
                let made = node
                    .make_within(app.ask_in("k", &folder), soon_over(200, 5000))
                    .await;
                assert!(matches!(made, Err(No::TooLong(_))), "{made:?}");
                assert!(!app.socket("k").exists() && !program.exists());
                assert!(matches!(state(&node, "k"), State::Undoing { .. }));
            }
        }
    }
}

/// A folder of a bot that waits, or is coming up, turns out to be one of the service's: the bot stays down
/// for that, and the owner reads it.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_waits_in_a_forbidden_folder_is_told_and_stays_down() {
    for comes in [false, true] {
        let app = App::new(&["a"]);
        let folder = app.folder("k");
        app.kept("k", &folder);
        let (engine, answers) = slow_for("k");
        let mut config = app.config();
        let mut look = HeldLook::of(&mut config);
        let mut node = Node::start(config, engine.clone()).await.unwrap();
        if comes {
            look.gate = None;
            asked_for(&mut node, &engine, "k").await;
        }
        node.said();
        assert_eq!(forbid(&mut node, &[&folder]).await, Answer::Done);
        let one = "one of the service that asks for bots";
        assert!(why(&node, "k").contains(one), "{}", why(&node, "k"));
        let said = node.said().join("\n");
        assert!(
            said.contains("bot k, from the app, does not come up: ") && said.contains(one),
            "{said}"
        );
        look.gate = None;
        answers.store(true, Ordering::Relaxed);
        for _ in 0..20 {
            node.go_on().await;
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(!app.socket("k").exists() && !app.lab.program("k").exists());
        assert!(!engine.registered().contains_key("k"));
        // Said again it changes nothing.
        assert_eq!(forbid(&mut node, &[&folder]).await, Answer::Done);
        assert!(why(&node, "k").contains(one), "{}", why(&node, "k"));
    }
}

/// What the engine keeps of a bot that is refused is told with the refusal.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_bot_the_engine_does_not_let_go_is_told() {
    let app = App::new(&["a"]);
    app.kept("k", &app.folder("k"));
    let mut engine = LabEngine::default();
    drop(app.start(&engine).await);
    assert!(engine.registered().contains_key("k"), "the control");
    engine.refuse_unregister = vec!["k".into()];
    std::fs::create_dir(app.lab.root.join(".config")).unwrap();
    symlink(app.folder("k"), app.lab.root.join(".config/x")).unwrap();
    let node = app.start(&engine).await;
    let told = refusal(&node, "k");
    assert!(told.contains("a hidden file"), "{told}");
    let stays = "the engine refused to withdraw its registration";
    assert!(told.contains(stays), "{told}");
}

/// The bots of the file run before anything waits for the look.
#[tokio::test(flavor = "multi_thread")]
async fn the_files_bots_are_up_before_the_look_is_waited_for() {
    let app = App::new(&["a"]);
    app.kept("k", &app.folder("k"));
    let mut config = app.config();
    let _look = HeldLook::of(&mut config);
    config.app.as_mut().unwrap().looks.at_start = Duration::from_secs(3600);
    let starting = Node::start(config, LabEngine::default());
    let up = async {
        while !app.lab.socket("a").exists() || !answers(&app, "a").await {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::select! {
        _ = starting => panic!("the start did not wait for the look"),
        () = up => {}
        () = tokio::time::sleep(Duration::from_secs(60)) => panic!("the file's bot waits"),
    }
}

/// What a look found may be too old before the last bot of a start is up. The next look is waited for no
/// longer than the first.
#[tokio::test(flavor = "multi_thread")]
async fn a_look_that_gets_old_while_the_node_starts_holds_up_no_start() {
    let app = App::new(&["a"]);
    app.kept("k", &app.folder("k"));
    app.kept("m", &app.folder("m"));
    let mut config = app.config();
    let _look = HeldLook::after(1, &mut config);
    let looks = &mut config.app.as_mut().unwrap().looks;
    looks.good_for = Duration::ZERO;
    looks.dear = 0;
    // Time for the first look to end on a busy computer. The start takes this long, for the second.
    looks.at_start = Duration::from_secs(10);
    let starting = Node::start(config, LabEngine::default());
    let node = tokio::time::timeout(Duration::from_secs(300), starting).await;
    let node = node.expect("the start waits for the second look").unwrap();
    assert!(answers_with_nothing(&app, "k").await);
    assert!(
        why(&node, "m").contains("still looks"),
        "{}",
        why(&node, "m")
    );
    assert!(!app.lab.program("m").exists());
}

/// A look that fails says where, and is made again by itself. That it is not made all the time is held by
/// `what_a_look_found_is_good_for_a_while`, which needs no clock.
#[tokio::test(flavor = "multi_thread")]
async fn a_look_that_fails_is_made_again_by_itself() {
    let app = App::new(&["a"]);
    app.kept("k", &app.folder("k"));
    let deep = app.lab.root.join(".cache/deep");
    let folders: PathBuf = std::iter::repeat_n("d", 70).collect();
    std::fs::create_dir_all(deep.join(folders)).unwrap();
    let mut config = app.config();
    let mut look = HeldLook::of(&mut config);
    look.gate = None;
    let looks = &mut config.app.as_mut().unwrap().looks;
    looks.at_start = Duration::from_secs(60);
    looks.again_in = Duration::from_millis(1);
    let mut node = Node::start(config, LabEngine::default()).await.unwrap();
    assert!(answers(&app, "a").await && !app.socket("k").exists());
    let where_it_is = app.lab.root.join(".cache").display().to_string();
    let said = node.said().join("\n");
    for told in [said, why(&node, "k")] {
        assert!(
            told.contains(&format!("{where_it_is} holds folders more than 64 deep")),
            "{told}"
        );
    }
    std::fs::remove_dir_all(&deep).unwrap();
    look.ends(&mut node, |node| node.list()[0].runs.is_ok())
        .await;
    assert!(look.begun.load(Ordering::Relaxed) > 1);
}

/// Once a late look has failed, how a bot that waits stands is why, on the socket too: no more that the
/// node is on its way.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_waits_for_a_look_that_failed_stands_by_why() {
    let app = App::new(&["a"]);
    app.kept("k", &app.folder("k"));
    app.kept("m", &app.folder("m"));
    let folders: PathBuf = std::iter::repeat_n("d", 70).collect();
    std::fs::create_dir_all(app.lab.root.join(".cache/deep").join(folders)).unwrap();
    let mut config = app.config();
    let mut look = HeldLook::of(&mut config);
    let mut node = Node::start(config, LabEngine::default()).await.unwrap();
    assert!(why(&node, "m").contains("still looks"), "the control");
    look.ends(&mut node, |node| {
        ["k", "m"]
            .iter()
            .all(|bot| why(node, bot).contains("holds folders more than 64 deep"))
    })
    .await;
    let Answer::Bots { bots } = node.answer(Question::List, roomy()).await else {
        panic!("no list");
    };
    for bot in bots {
        assert_eq!(bot.stands, Some(node_protocol::No::NotStarted), "{bot:?}");
    }
}

/// A bot that waited is judged by the look it waited for, not by the one before.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_look_is_what_a_waiting_bot_is_judged_by() {
    let app = App::new(&["a"]);
    app.kept("k", &app.folder("k"));
    app.kept("m", &app.folder("m"));
    let mut config = app.config();
    let mut look = HeldLook::after(1, &mut config);
    let looks = &mut config.app.as_mut().unwrap().looks;
    let good_for = Duration::from_secs(2);
    looks.good_for = good_for;
    looks.dear = 0;
    looks.at_start = Duration::from_secs(10);
    // The first look is old when the first bot is up: it ended before the engine was asked for that bot.
    let (engine, answers) = slow_for("k");
    let asked = engine.clone();
    tokio::spawn(async move {
        while times_asked(&asked, "k") == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        tokio::time::sleep(good_for).await;
        answers.store(true, Ordering::Relaxed);
    });
    let mut node = Node::start(config, engine).await.unwrap();
    assert!(answers_with_nothing(&app, "k").await, "the first look");
    assert!(why(&node, "m").contains("still looks"), "the control");
    std::fs::create_dir(app.lab.root.join(".config")).unwrap();
    symlink(app.folder("m"), app.lab.root.join(".config/x")).unwrap();
    look.ends(&mut node, |node| !why_or_runs(node, "m").contains("still"))
        .await;
    let told = why_or_runs(&node, "m");
    assert!(told.contains("a hidden file"), "{told}");
    assert!(!app.socket("m").exists() && !app.lab.program("m").exists());
}

/// A bot of the file whose name a kept record has too loses nothing when that record's bot is not started.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_with_the_name_of_a_bot_of_the_file_takes_nothing_from_it() {
    for late in [false, true] {
        let app = App::new(&["a"]);
        app.kept("a", &app.folder("other"));
        app.kept("k", &app.folder("k"));
        let engine = LabEngine::default();
        let mut config = app.config();
        let mut look = HeldLook::of(&mut config);
        if !late {
            config.app.as_mut().unwrap().looks.at_start = Duration::from_secs(60);
            look.gate = None;
        }
        let mut node = Node::start(config, engine.clone()).await.unwrap();
        look.ends(&mut node, |node| why_or_runs(node, "k") == "runs")
            .await;
        for _ in 0..5 {
            node.go_on().await;
        }
        assert!(answers(&app, "a").await, "late: {late}");
        assert!(app.lab.program("a").exists(), "late: {late}");
        assert!(engine.registered().contains_key("a"), "late: {late}");
        let asked = engine.seen.all();
        assert!(!asked.contains(&"unregister a".into()), "{asked:?}");
    }
}

/// Why `bot` does not run, or `runs`.
fn why_or_runs(node: &Node<LabEngine>, bot: &str) -> String {
    let listed = node.list().into_iter().find(|listed| listed.bot == bot);
    match listed.expect("it is listed").runs {
        Ok(()) => "runs".into(),
        Err(no) => no.to_string(),
    }
}

/// A bot that is coming up is ended by a step whose time is over before its start has let go: a disk does
/// not answer. It is stopped all the same, has no program, then and later, and what the engine may still
/// take of it is waited for.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_that_does_not_let_go_in_time_is_ended_all_the_same() {
    for state in ["kept", "held"] {
        let app = App::new(&["a"]);
        let folder = app.folder("k");
        app.kept("k", &folder);
        app.write("k", &app.text("k", &folder, "asksToSend", &json!(state)));
        let engine = LabEngine::default();
        let mut config = app.config();
        let mut look = HeldLook::of(&mut config);
        let gate = Gate(Arc::new(AtomicBool::new(false)));
        let (open, held) = (gate.0.clone(), Arc::new(AtomicBool::new(false)));
        let (holds, program) = (held.clone(), app.lab.program("k"));
        config.app.as_mut().unwrap().steps = Steps::new(move || {
            // On the task of the start, which nothing ends while it holds its thread.
            if program.exists() && !holds.swap(true, Ordering::Relaxed) {
                while !open.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        });
        let mut node = Node::start(config, engine.clone()).await.unwrap();
        look.gate = None;
        for _ in 0..2000 {
            node.go_on().await;
            if held.load(Ordering::Relaxed) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(app.lab.program("k").exists(), "the control");
        let ended = match state {
            "kept" => node.stop_within("k", 1, soon_over(100, 200)).await,
            _ => node.take_back_within("k", 1, soon_over(100, 200)).await,
        };
        assert!(matches!(ended, Err(No::TooLong(_))), "{ended:?}");
        assert!(!app.lab.program("k").exists(), "{state}");
        assert_eq!(why(&node, "k"), No::Stopped.to_string(), "{state}");
        drop(gate);
        takes_in(&mut node).await;
        assert!(!app.lab.program("k").exists(), "{state}");
        assert!(!app.socket("k").exists(), "{state}");
        assert_eq!(why(&node, "k"), No::Stopped.to_string(), "{state}");
        assert_eq!(refusal(&node, "k"), "", "{state}");
        match state {
            "kept" => {
                node.stop("k", 1).await.unwrap();
                node.take_back("k", 1).await.unwrap();
                assert!(answers_with_nothing(&app, "k").await);
            }
            _ => {
                let back = node.take_back("k", 1).await;
                assert!(matches!(back, Err(No::Stays(_))), "{back:?}");
                assert!(app.record("k").exists());
            }
        }
    }
}

/// A sample in a project refuses it when it is taken, with where it is, and stops no bot that has it.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_is_kept_runs_whatever_its_folder_holds_by_now() {
    let app = App::new(&["a"]);
    let (kept, new) = (app.folder("kept"), app.folder("new"));
    let sample = |folder: &Path| {
        let fixtures = folder.join("tests/fix\u{202E}tures");
        std::fs::create_dir_all(&fixtures).unwrap();
        std::fs::write(fixtures.join(".netrc"), "").unwrap();
    };
    let mut node = app.start(&LabEngine::default()).await;
    node.make(app.ask_in("k", &kept)).await.unwrap();
    node.keep("k", 1).await.unwrap();
    sample(&kept);
    std::fs::write(kept.join(".netrc"), "").unwrap();
    sample(&new);
    drop(node);
    let mut node = app.start(&LabEngine::default()).await;
    assert_eq!(refusal(&node, "k"), "");
    node.stop("k", 1).await.unwrap();
    node.take_back("k", 1).await.unwrap();
    assert!(answers_with_nothing(&app, "k").await);
    assert_eq!(forbid(&mut node, &[]).await, Answer::Done);
    assert_eq!(shown(&mut node, "work/new").await, Some(FolderIs::Free));
    let question = Question::Make {
        at: BotAt {
            bot: "c".into(),
            generation: 1,
        },
        folder: app.there(&new),
        publishes: Publishes::AsksToSend,
    };
    let why = node_protocol::No::Folder {
        problem: FolderProblem::NotAllowed,
        bot: None,
    };
    node.said();
    assert_eq!(node.answer(question, roomy()).await, Answer::No { why });
    let said = node.said().join("\n");
    assert!(
        said.contains("a copy of a home: tests/fix?tures has .netrc"),
        "{said}"
    );
}

/// Where the links lead is asked again for each bot that is made or comes back, and before anything of
/// a new one is written.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_made_while_the_node_runs_is_seen() {
    let app = App::new(&["a"]);
    let (kept, new) = (app.folder("kept"), app.folder("new"));
    app.kept("k", &kept);
    let mut config = app.config();
    let section = config.app.as_mut().unwrap();
    section.looks.good_for = Duration::ZERO;
    section.looks.dear = 0;
    let (record, written) = (app.record("c"), Arc::new(AtomicBool::new(false)));
    let seen = written.clone();
    section.steps = Steps::new(move || {
        seen.fetch_or(record.exists(), Ordering::Relaxed);
    });
    let mut node = Node::start(config, LabEngine::default()).await.unwrap();
    assert!(node.list()[0].runs.is_ok(), "the control");
    node.stop("k", 1).await.unwrap();
    let hidden = app.lab.root.join(".config/editor");
    std::fs::create_dir_all(&hidden).unwrap();
    for (name, to) in [("one", &kept), ("two", &new)] {
        symlink(to, hidden.join(name)).unwrap();
    }
    node.take_back("k", 1).await.unwrap();
    // It is for good again, and does not run.
    assert!(
        why(&node, "k").contains("a hidden file"),
        "{}",
        why(&node, "k")
    );
    let taken = node.make(app.ask_in("c", &new)).await;
    assert_eq!(problem(&taken), FolderProblem::NotAllowed);
    assert!(!written.load(Ordering::Relaxed), "its record was there");
}

/// A question whose turn comes when its time is over does nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_question_that_comes_late_is_not_begun() {
    let app = App::new(&["a"]);
    let mut node = app.start(&LabEngine::default()).await;
    assert_eq!(forbid(&mut node, &[]).await, Answer::Done);
    let store = app.folder("store");
    let places = vec![store.to_str().unwrap().to_owned()];
    let make = Question::Make {
        at: BotAt {
            bot: "c".into(),
            generation: 1,
        },
        folder: Choice::Fresh { name: "tan".into() },
        publishes: Publishes::AsksToSend,
    };
    let late = Answer::No {
        why: node_protocol::No::TooLong,
    };
    for question in [make, Question::Forbid { places }] {
        assert_eq!(node.answer(question, soon_over(0, 5000)).await, late);
    }
    assert!(!app.record("c").exists() && !app.lab.root.join("FoldBots").exists());
    let is = shown(&mut node, "work/store").await;
    assert_eq!(is, Some(FolderIs::Free));
}

// The new folder.

/// The disk took the folder and did not say it kept it. It goes with the bot's record.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_folder_the_disk_did_not_keep_goes_too() {
    let app = App::new(&["a"]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    let holder = app.folder("cego");
    let mode = |mode| std::fs::set_permissions(&holder, PermissionsExt::from_mode(mode)).unwrap();
    // It can be written in and not read, and so not flushed.
    mode(0o300);
    let ask = Make {
        folder: Choice::Make {
            path: "work/cego/novo".into(),
        },
        ..app.ask("c")
    };
    let refused = node.make(ask).await;
    mode(0o700);
    assert!(unfit(&refused).contains("cannot write it to the disk"));
    assert!(!holder.join("novo").exists());
    app.gone("c", &engine);
    assert_eq!(node.said(), Vec::<String>::new());
}

/// Somebody makes a folder of that name between the node's look and its own: that one is theirs, and
/// no record says otherwise.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_somebody_makes_meanwhile_is_not_the_nodes() {
    for fresh in [false, true] {
        let app = App::new(&["a"]);
        let engine = LabEngine::default();
        app.folder("x");
        std::fs::create_dir(app.lab.root.join("FoldBots")).unwrap();
        let path = match fresh {
            true => "FoldBots/tan",
            false => "work/tan",
        };
        let (theirs, record) = (app.lab.root.join(path), app.record("c"));
        let at = theirs.clone();
        let mut node = swaps(
            &app,
            &engine,
            move || record.exists(),
            move || std::fs::create_dir(&at).unwrap(),
        )
        .await;
        let folder = match fresh {
            true => Choice::Fresh { name: "tan".into() },
            false => Choice::Make { path: path.into() },
        };
        let made = node
            .make(Make {
                folder,
                ..app.ask("c")
            })
            .await;
        if fresh {
            assert_eq!(made.unwrap().folder, "FoldBots/tan-2");
            node.take_back("c", 1).await.unwrap();
        } else {
            assert_eq!(problem(&made), FolderProblem::Exists);
        }
        app.gone("c", &engine);
        assert!(theirs.exists(), "it was not the node's to remove");
        assert_eq!(node.take_back("c", 1).await, Ok(()));
        assert!(theirs.exists());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_folder_comes_and_goes_with_its_bot() {
    let app = App::new(&["a"]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    let at = app.lab.root.join("FoldBots/revisao-de-codigo");
    let made = node
        .make(app.ask_fresh("c", "Revisão de Código"))
        .await
        .unwrap();
    let there = Placed {
        folder: "FoldBots/revisao-de-codigo".into(),
        existed: false,
        git: false,
    };
    assert_eq!(made, there);
    assert_eq!(std::fs::metadata(&at).unwrap().mode() & 0o7777, 0o700);
    assert_eq!(std::fs::read_dir(&at).unwrap().count(), 0, "it is empty");
    assert!(answers_with_nothing(&app, "c").await);
    // Asked again it is the same folder, and another bot's is another.
    let again = node.make(app.ask_fresh("c", "Revisão de Código")).await;
    assert_eq!(again.unwrap(), there);
    let other = node.make(app.ask_fresh("d", "revisao de codigo")).await;
    assert_eq!(other.unwrap().folder, "FoldBots/revisao-de-codigo-2");
    node.take_back("c", 1).await.unwrap();
    assert!(!at.exists());
    app.gone("c", &engine);
    node.take_back("d", 1).await.unwrap();
    let left = std::fs::read_dir(app.lab.root.join("FoldBots")).unwrap();
    assert_eq!(left.count(), 0);
}

/// A new folder with something in it is not removed, whoever put it there, and the owner is told.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_folder_with_something_in_it_stays() {
    let app = App::new(&["a"]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    node.make(app.ask_fresh("c", "tan")).await.unwrap();
    let file = app.lab.root.join("FoldBots/tan/cartaz");
    std::fs::write(&file, "the owner's by now").unwrap();
    node.take_back("c", 1).await.unwrap();
    app.gone("c", &engine);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "the owner's by now"
    );
    let said = node.said();
    assert!(
        said.iter().any(|line| line.contains("FoldBots/tan")),
        "{said:?}"
    );
}

/// Neither stopping a bot nor forgetting it takes its folder, and a folder that was there is never
/// removed, empty as it is.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_folder_of_a_bot_that_never_was_for_good_goes() {
    let app = App::new(&["a"]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    node.make(app.ask_fresh("c", "tan")).await.unwrap();
    node.keep("c", 1).await.unwrap();
    node.stop("c", 1).await.unwrap();
    node.forget("c", 1).await.unwrap();
    assert!(app.lab.root.join("FoldBots/tan").exists());
    node.make(app.ask("d")).await.unwrap();
    node.take_back("d", 1).await.unwrap();
    assert!(app.lab.root.join("work/d").exists());
}

/// A new folder typed by the owner: it must not be there, and one the node made goes with its bot.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_folder_at_a_typed_path() {
    let app = App::new(&["a"]);
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    let ask = |path: &str| Make {
        folder: Choice::Make { path: path.into() },
        ..app.ask("c")
    };
    app.folder("there");
    use FolderProblem::*;
    for (path, why) in [
        ("work/there", Exists),
        ("work/nowhere/new", Missing),
        ("novo", TopFolder),
        ("work/.escondida", NotAllowed),
        (".ssh/new", NotAllowed),
        ("a-project/new", TakenByBot),
    ] {
        assert_eq!(problem(&node.make(ask(path)).await), why, "{path}");
        app.gone("c", &engine);
    }
    let made = node.make(ask("work/novo")).await.unwrap();
    assert_eq!((made.folder.as_str(), made.existed), ("work/novo", false));
    node.take_back("c", 1).await.unwrap();
    assert!(!app.lab.root.join("work/novo").exists());
}

/// A bot that does not start leaves no new folder either.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_that_does_not_start_leaves_no_new_folder() {
    let app = App::new(&["a"]);
    let engine = LabEngine {
        refuse: vec!["c".into()],
        ..LabEngine::default()
    };
    let mut node = app.start(&engine).await;
    let refused = node.make(app.ask_fresh("c", "tan")).await;
    assert!(matches!(refused, Err(No::NotStarted(_))), "{refused:?}");
    assert!(!app.lab.root.join("FoldBots/tan").exists());
    app.gone("c", &engine);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_was_there_is_told_with_whether_it_is_git() {
    let app = App::new(&["a"]);
    let mut node = app.start(&LabEngine::default()).await;
    app.lab.repository(&app.folder("c"));
    std::fs::write(app.folder("d").join("notas"), "the owner's").unwrap();
    for (bot, git) in [("c", true), ("d", false)] {
        let there = Placed {
            folder: format!("work/{bot}"),
            existed: true,
            git,
        };
        assert_eq!(node.make(app.ask(bot)).await.unwrap(), there);
    }
    assert!(app.folder("d").join("notas").exists());
}

// Changed while the node looks.

/// Puts a node on `app` that does `swap` once, at the first thing it does after a bot is asked for.
async fn swaps(
    app: &App,
    engine: &LabEngine,
    when: impl Fn() -> bool + Send + Sync + 'static,
    swap: impl Fn() + Send + Sync + 'static,
) -> Node<LabEngine> {
    let mut config = app.config();
    let done = AtomicBool::new(false);
    config.app.as_mut().unwrap().steps = Steps::new(move || {
        if when() && !done.swap(true, Ordering::Relaxed) {
            swap();
        }
    });
    Node::start(config, engine.clone()).await.unwrap()
}

/// The folder is judged before anything of the bot is written. What is put in its place, or done to it,
/// before the bot is up, refuses the bot, and nothing of it stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_changed_while_its_bot_is_made_refuses_the_bot() {
    type Swap = fn(&Path, &Path);
    let link: Swap = |folder, other| {
        std::fs::rename(folder, folder.with_extension("old")).unwrap();
        symlink(other, folder).unwrap();
    };
    let open: Swap = |folder, _| {
        std::fs::set_permissions(folder, PermissionsExt::from_mode(0o777)).unwrap();
    };
    let another: Swap = |folder, other| {
        std::fs::rename(folder, folder.with_extension("old")).unwrap();
        std::fs::rename(other, folder).unwrap();
    };
    let copy: Swap = |folder, _| std::fs::create_dir(folder.join(".gnupg")).unwrap();
    for (what, swap) in [
        ("a link", link),
        ("others may write", open),
        ("another folder", another),
        ("a copy of a home", copy),
    ] {
        // As the record is written, as the bot's program is, and at the last thing before it is up.
        for late in ["record", "program", "registered"] {
            let app = App::new(&["a"]);
            let engine = LabEngine::default();
            let (folder, other) = (app.folder("c"), app.folder("other"));
            let (record, program) = (app.record("c"), app.lab.program("c"));
            let known = engine.registered.clone();
            let when = move || match late {
                "record" => record.exists(),
                "program" => program.exists(),
                _ => known.lock().unwrap().contains_key("c"),
            };
            let mut node = swaps(&app, &engine, when, move || swap(&folder, &other)).await;
            let refused = node.make(app.ask("c")).await;
            // Between the first judging and the start's own, another folder is as good as the first.
            if (what, late) == ("another folder", "record") {
                refused.unwrap();
                continue;
            }
            unfit(&refused);
            app.gone("c", &engine);
            assert!(answers(&app, "a").await);
        }
    }
}

/// A kept bot whose folder is no longer one it may have does not start, and stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_bots_folder_is_judged_again_at_each_start() {
    let app = App::new(&["a"]);
    let engine = LabEngine::default();
    let folder = app.folder("c");
    app.kept("c", &folder);
    drop(app.start(&engine).await);
    std::fs::set_permissions(&folder, PermissionsExt::from_mode(0o775)).unwrap();
    let node = app.start(&engine).await;
    assert!(
        refusal(&node, "c").contains("chmod g-w,o-w"),
        "{:?}",
        node.refused()
    );
    assert_eq!(state(&node, "c"), State::Kept);
    drop(node);
    std::fs::set_permissions(&folder, PermissionsExt::from_mode(0o755)).unwrap();
    app.start(&engine).await;
    // Outside the home, as by another node's rules.
    app.write(
        "c",
        &app.text("c", Path::new("/usr/share"), "asksToSend", &json!("kept")),
    );
    let node = app.start(&engine).await;
    assert!(refusal(&node, "c").contains("not in the owner's home"));
}

// What the slice before left.

/// What a record that is not read names is still its bot's, as far as a new one goes.
#[tokio::test(flavor = "multi_thread")]
async fn the_folder_of_a_record_nobody_reads_goes_to_no_new_bot() {
    let app = App::new(&["a"]);
    let work = app.folder("w");
    let mut record: Value =
        serde_json::from_str(&app.text("c", &work, "asksToSend", &json!("kept"))).unwrap();
    let whole = record.to_string();
    record["format"] = json!(2);
    let elsewhere = json!({"changing": {"before": record["now"]}});
    let mut moved = record.clone();
    moved["state"] = elsewhere;
    moved["now"]["folder"] = json!(app.folder("other"));
    let mut left = moved.clone();
    left["state"] = json!("kept");
    left["left"] = json!([record["now"]]);
    // One of another node's format, one that others may have written, one that was on its way to another
    // folder, and one that has something left where it was before.
    for (text, mode) in [
        (record.to_string(), 0o600),
        (whole, 0o666),
        (moved.to_string(), 0o600),
        (left.to_string(), 0o600),
    ] {
        app.write("c", &text);
        std::fs::set_permissions(app.record("c"), PermissionsExt::from_mode(mode)).unwrap();
        let mut node = app.start(&LabEngine::default()).await;
        assert_eq!(forbid(&mut node, &[]).await, Answer::Done);
        let taken = node.make(app.ask_in("d", &work)).await;
        assert_eq!(problem(&taken), FolderProblem::TakenByBot, "{text}");
        assert!(unfit(&taken).contains("bot c works in it"));
        let is = FolderIs::TakenByBot { bot: "c".into() };
        assert_eq!(shown(&mut node, "work/w").await, Some(is));
    }
}

/// Such a record only forbids: naming a folder of the owner's settings, it hides no link in it.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_nobody_reads_opens_no_folder() {
    let app = App::new(&["a"]);
    let plugins = app.folder("plugins");
    let settings = app.lab.root.join(".config");
    std::fs::create_dir(&settings).unwrap();
    symlink(&plugins, settings.join("lua")).unwrap();
    let text = app.text("c", &settings, "asksToSend", &json!("kept"));
    let mut record: Value = serde_json::from_str(&text).unwrap();
    record["format"] = json!(2);
    app.write("c", &record.to_string());
    let mut node = app.start(&LabEngine::default()).await;
    let made = node.make(app.ask_in("d", &plugins)).await;
    assert!(unfit(&made).contains("a hidden file"), "{made:?}");
}

/// Left by a kill, or written by another hand.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_that_names_the_nodes_own_folder_holds_up_no_other_bot() {
    let app = App::new(&["a"]);
    let home = app.lab.root.join("fb");
    app.write("c", &app.text("c", &home, "asksToSend", &json!("held")));
    let engine = LabEngine::default();
    let mut node = app.start(&engine).await;
    assert!(
        refusal(&node, "c").contains("node's own records"),
        "{:?}",
        node.refused()
    );
    node.make(app.ask("d")).await.unwrap();
    assert!(answers_with_nothing(&app, "d").await);
    node.take_back("c", 1).await.unwrap();
    assert!(home.join("node/bots/d.json").exists());
}

/// Programs of the owner's run or obey these when a project is opened.
#[tokio::test(flavor = "multi_thread")]
async fn every_bot_of_the_mould_is_kept_from_what_programs_obey() {
    let mut app = App::new(&["a"]);
    app.file["app"]["bot"]["launch"]["protect"] = json!([".claude", "Makefile"]);
    let mut node = app.start(&LabEngine::default()).await;
    node.make(app.ask("c")).await.unwrap();
    let protected = |bot: &str| {
        let settings = app.lab.root.join(format!("run/{bot}/launch.json"));
        let read = launch::settings::Settings::load(&settings).unwrap();
        let mut protect: Vec<PathBuf> = read.protect.iter().map(PathBuf::from).collect();
        protect.sort();
        protect
    };
    let expected = [
        ".claude",
        ".envrc",
        ".gitattributes",
        ".githooks",
        ".husky",
        ".idea",
        ".lfsconfig",
        ".mcp.json",
        ".vscode",
        "Makefile",
    ];
    assert_eq!(protected("c"), expected.map(PathBuf::from));
    assert!(protected("a").is_empty(), "a bot of the file");
}

// How long a step takes.

fn soon_over(work: u64, end: u64) -> Limit {
    let now = std::time::Instant::now();
    Limit {
        work: now + Duration::from_millis(work),
        end: now + Duration::from_millis(end),
    }
}

/// An engine that does not take a registration holds up a make no longer than its limit. The engine may
/// take it later, so the bot is on its way out until then, with no program to start.
#[tokio::test(flavor = "multi_thread")]
async fn a_make_the_engine_does_not_answer_ends_in_time() {
    let app = App::new(&[]);
    let engine = LabEngine {
        hang_register: true,
        ..LabEngine::default()
    };
    let mut node = app.start(&engine).await;
    let begun = std::time::Instant::now();
    let cut = node
        .make_within(app.ask_fresh("c", "tan"), soon_over(4000, 8000))
        .await;
    assert!(matches!(cut, Err(No::TooLong(_))), "{cut:?}");
    assert!(begun.elapsed() < Duration::from_secs(10));
    assert!(!app.lab.program("c").exists() && !app.socket("c").exists());
    assert_eq!(app.read("c")["state"], json!({"undoing": {"ran": false}}));
    // Not before the engine had its time to take it.
    node.go_on().await;
    assert!(app.record("c").exists());
    drop(node);
    let engine = LabEngine::default();
    let node = app.start(&engine).await;
    assert_eq!(node.list(), []);
    app.gone("c", &engine);
    assert!(!app.lab.root.join("FoldBots/tan").exists());
}

/// So does a bot that was stopped and comes back: it is there, and has no program. It comes up by itself
/// when the engine takes it.
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_whose_coming_back_is_cut_leaves_no_program() {
    let app = App::new(&[]);
    app.kept("c", &app.folder("c"));
    let left = json!({"leaving": {"forgetting": false}});
    app.write("c", &app.text("c", &app.folder("c"), "asksToSend", &left));
    let (engine, answers) = slow_for("c");
    let mut node = app.start(&engine).await;
    let back = node.take_back_within("c", 1, soon_over(500, 3000)).await;
    back.unwrap();
    assert_eq!(state(&node, "c"), State::Kept);
    assert!(why(&node, "c").contains("cut short"), "{}", why(&node, "c"));
    assert!(!app.lab.program("c").exists() && !app.socket("c").exists());
    answers.store(true, Ordering::Relaxed);
    node.go_on().await;
    takes_in(&mut node).await;
    assert!(answers_with_nothing(&app, "c").await);
}

/// A stop whose engine does not answer has ended the bot's work all the same, and says it is not done.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_the_engine_does_not_answer_ends_in_time() {
    let app = App::new(&[]);
    app.kept("c", &app.folder("c"));
    let engine = LabEngine {
        // The start asks once, and once for the bot.
        hang_listing: Some(3),
        ..LabEngine::default()
    };
    let mut node = app.start(&engine).await;
    assert!(answers_with_nothing(&app, "c").await);
    let cut = node.stop_within("c", 1, soon_over(200, 500)).await;
    assert!(matches!(cut, Err(No::TooLong(_))), "{cut:?}");
    assert!(!app.socket("c").exists() && !app.lab.program("c").exists());
    assert!(engine.registered().contains_key("c"), "the control");
    node.stop("c", 1).await.unwrap();
    assert!(!engine.registered().contains_key("c"));
}

/// Opens when it is dropped, also by a test that fails: a thread waits at it.
struct Gate(Arc<AtomicBool>);

impl Drop for Gate {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// How long a bot's folders take to go is up to what it left there. The step does not wait past its
/// limit, the removal goes on, and nothing else waits for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_removal_is_cut_and_goes_on() {
    let app = App::new(&["a"]);
    let engine = LabEngine::default();
    let gate = Gate(Arc::new(AtomicBool::new(false)));
    let mut config = app.config();
    let (open, places, record) = (gate.0.clone(), app.places("c"), app.record("c"));
    let (stands, waited) = (Arc::new(AtomicBool::new(false)), AtomicBool::new(false));
    let armed = stands.clone();
    config.app.as_mut().unwrap().steps = Steps::new(move || {
        // On the removal's own thread, with the places gone and the record there.
        let there = armed.load(Ordering::Relaxed) && !places.exists() && record.exists();
        if there && !waited.swap(true, Ordering::Relaxed) {
            while !open.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    });
    let mut node = Node::start(config, engine.clone()).await.unwrap();
    node.make(app.ask("c")).await.unwrap();
    stands.store(true, Ordering::Relaxed);
    let cut = node.take_back_within("c", 1, soon_over(300, 600)).await;
    assert!(matches!(cut, Err(No::TooLong(_))), "{cut:?}");
    assert!(app.record("c").exists());
    // Asked again it waits for the same removal, and other bots come meanwhile.
    let cut = node.take_back_within("c", 1, soon_over(100, 200)).await;
    assert!(matches!(cut, Err(No::TooLong(_))), "{cut:?}");
    node.make(app.ask("d")).await.unwrap();
    drop(gate);
    let mut done = false;
    for _ in 0..200 {
        node.go_on().await;
        done = !app.record("c").exists();
        if done {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(done);
    app.gone("c", &engine);
    let said = node.said();
    assert!(
        said.iter()
            .any(|line| line.contains("bot c") && line.contains("is done")),
        "{said:?}"
    );
}

/// The mould came to the owner's login after the bot was asked for: neither of the two steps that make
/// a bot be for good makes one be so with the forbidden pair, nor says it did.
#[tokio::test(flavor = "multi_thread")]
async fn no_step_leaves_the_forbidden_pair_for_good() {
    let app = App::new(&["a"]).on_login();
    let engine = LabEngine::default();
    let before = json!({"changing": {"before": {"generation": 1, "folder": app.folder("c"),
                                               "made": false, "publishes": "asksAlways"}}});
    for (left, step) in [
        (json!("held"), "keep"),
        (before, "keep"),
        (json!({"leaving": {"forgetting": false}}), "take_back"),
    ] {
        app.kept("c", &app.folder("c"));
        app.write("c", &app.text("c", &app.folder("c"), "onItsOwn", &left));
        let written = std::fs::read(app.record("c")).unwrap();
        let mut node = app.start(&engine).await;
        let done = match step {
            "keep" => node.keep("c", 1).await,
            _ => node.take_back("c", 1).await,
        };
        assert_eq!(done, Err(No::LoginMayNotPublish), "{left}");
        assert_eq!(std::fs::read(app.record("c")).unwrap(), written, "{left}");
        assert!(!app.socket("c").exists());
        assert!(answers(&app, "a").await);
    }
}
