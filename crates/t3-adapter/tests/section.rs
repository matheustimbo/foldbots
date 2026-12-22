//! The node's `engine` section for T3 Code: its paths are the owner's, checked against every
//! bot's places, and its session file holds one token.

#![allow(clippy::unwrap_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use service::config::Config;
use t3_adapter::node::{MAX_SESSION_FILE, Section, session};

struct Lab {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

fn private(path: &Path) {
    std::fs::create_dir_all(path).unwrap();
    std::fs::set_permissions(path, PermissionsExt::from_mode(0o700)).unwrap();
}

fn file(path: &Path, text: &str, mode: u32) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, PermissionsExt::from_mode(mode)).unwrap();
}

impl Lab {
    /// One bot, `a`, and a node configuration over it.
    fn new() -> Lab {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        private(&root.join("run"));
        private(&root.join("owner"));
        file(&root.join("key"), "lab-key\n", 0o600);
        file(&root.join("policy.json"), "{}", 0o644);
        for what in ["project", "state", "home"] {
            std::fs::create_dir_all(root.join(format!("a-{what}"))).unwrap();
        }
        private(&root.join("a-private"));
        Lab { _dir: dir, root }
    }

    fn config(&self) -> Config {
        self.config_with("a-project", "a-state")
    }

    /// The configuration with `a`'s project and state at these paths below the root.
    fn config_with(&self, project: &str, state: &str) -> Config {
        let at = |what: &str| self.root.join(what);
        let config = json!({
            "format": 1,
            "run": at("run"),
            "launcher": "/usr/bin/true",
            "policy": at("policy.json"),
            "upstream": {"origin": "http://127.0.0.1:9", "credential": at("key"), "kind": "x-api-key"},
            "bots": [{
                "id": "a",
                "provider": "claude-code",
                "socket_dir": at("a-exit"),
                "launch": {
                    "project": at(project), "private": at("a-private"), "state": at(state),
                    "home": at("a-home"), "provider": "/usr/bin/true",
                    "tools": {"bwrap": "/usr/bin/true", "gitfilter": "/usr/bin/true",
                              "entry": "/usr/bin/true", "git": "/usr/bin/git"},
                },
            }],
        });
        let path = at("node.json");
        file(&path, &config.to_string(), 0o600);
        Config::load(&path).unwrap()
    }

    /// A section whose paths are all in a folder of the owner's.
    fn section(&self) -> Value {
        let owner = self.root.join("owner");
        let cli = owner.join("t3");
        std::fs::copy("/usr/bin/true", &cli).unwrap();
        std::fs::set_permissions(&cli, PermissionsExt::from_mode(0o700)).unwrap();
        file(&owner.join("session"), "lab-session\n", 0o600);
        private(&owner.join("base"));
        json!({
            "endpoint": "http://127.0.0.1:3773",
            "session": owner.join("session"),
            "cli": cli,
            "base_dir": owner.join("base"),
            "model": "lab-model",
        })
    }
}

/// Why the node does not start, or `accepted`.
fn refused(section: Value, config: &Config) -> String {
    match Section::check(section, &config.owner) {
        Ok(_) => "accepted".into(),
        Err(e) => e,
    }
}

/// Why `a` alone does not run, when the node starts.
fn refused_alone(section: Value, config: &Config) -> String {
    let section = Section::check(section, &config.owner);
    let refused = section.map(|s| s.refused).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused[0].bot, "a");
    refused[0].reason.clone()
}

/// The engine's program, session or base folder in a bot's place stops the node; the control,
/// in a folder of the owner's, passes.
#[test]
fn the_engines_paths_in_a_bots_place_are_refused() {
    let lab = Lab::new();
    let config = lab.config();
    let good = lab.section();
    assert_eq!(refused(good.clone(), &config), "accepted");

    let planted = lab.root.join("a-project/t3");
    std::fs::copy("/usr/bin/true", &planted).unwrap();
    std::fs::set_permissions(&planted, PermissionsExt::from_mode(0o700)).unwrap();
    let mut section = good.clone();
    section["cli"] = json!(planted);
    let said = refused(section, &config);
    assert!(
        said.contains("engine.cli") && said.contains("a-project"),
        "{said}"
    );

    let session_in_state = lab.root.join("a-state/session");
    file(&session_in_state, "lab-session\n", 0o600);
    let mut section = good.clone();
    section["session"] = json!(session_in_state);
    assert!(refused(section, &config).contains("engine.session"));

    // A base folder that holds a bot's project is refused, both ways.
    let mut section = good.clone();
    section["base_dir"] = json!(lab.root);
    assert!(refused(section, &config).contains("engine.base_dir"));
    let base = lab.root.join("a-project/base");
    private(&base);
    let mut section = good.clone();
    section["base_dir"] = json!(base);
    let said = refused(section, &config);
    assert!(
        said.contains("engine.base_dir") && said.contains("a-project"),
        "{said}"
    );
}

/// A bot's project may be one of the engine's work trees, `<base>/worktrees/<project>/<tree>`, and
/// nothing else of a bot's may sit in the base folder: no other depth, no other folder of it, one
/// not made yet among them, and no place but a project. That stops the node.
#[test]
fn a_project_may_be_one_of_the_engines_work_trees_and_nothing_else_of_its_base() {
    let lab = Lab::new();
    let section = lab.section();
    let make = |at: &str, git: Option<bool>| {
        let folder = lab.root.join("owner/base").join(at);
        std::fs::create_dir_all(&folder).unwrap();
        match git {
            Some(true) => std::fs::write(folder.join(".git"), "gitdir: /elsewhere\n").unwrap(),
            Some(false) => std::fs::create_dir_all(folder.join(".git")).unwrap(),
            None => {}
        }
        format!("owner/base/{at}")
    };
    let tree = make("worktrees/repo/tree", Some(true));
    assert_eq!(
        refused(section.clone(), &lab.config_with(&tree, "a-state")),
        "accepted"
    );
    for project in [
        make("worktrees", Some(true)),
        make("worktrees/shallow", Some(true)),
        make("worktrees/repo/tree/deep", Some(true)),
        make("userdata", Some(true)),
        make("userdata/a/b", Some(true)),
        make("caches/repo/tree", Some(true)),
        make("worktrees-of/repo/tree", Some(true)),
        "owner/base".into(),
        "owner/base/worktrees/not-made".into(),
        "owner/base/new/repo/tree".into(),
    ] {
        let said = refused(section.clone(), &lab.config_with(&project, "a-state"));
        assert!(
            said.contains("engine.base_dir") && said.contains("bot a's project"),
            "{project}: {said}"
        );
    }
    let state = make("worktrees/repo/state", Some(true));
    let said = refused(section.clone(), &lab.config_with("a-project", &state));
    assert!(said.contains("bot a's state folder"), "{said}");

    // The engine's own files are not the bot's either way.
    let mut section = section;
    let session = lab.root.join(&tree).join("session");
    file(&session, "lab-session\n", 0o600);
    section["session"] = json!(session);
    assert!(refused(section, &lab.config_with(&tree, "a-state")).contains("engine.session"),);
}

/// A work tree the engine or the owner removed, or left broken, refuses its bot alone: the others
/// are not its to stop.
#[test]
fn a_work_tree_that_is_gone_or_broken_refuses_its_bot_alone() {
    let lab = Lab::new();
    let section = lab.section();
    let tree = |name: &str| {
        let folder = lab.root.join("owner/base/worktrees/repo").join(name);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    };
    let good = tree("good").join(".git");
    std::fs::write(&good, "gitdir: /elsewhere\n").unwrap();
    std::fs::create_dir_all(tree("whole").join(".git")).unwrap();
    std::os::unix::fs::symlink(&good, tree("linked").join(".git")).unwrap();
    tree("bare");
    std::fs::write(tree("bare").with_file_name("file"), "").unwrap();
    for (name, why) in [
        ("whole", "its .git is not a file"),
        ("linked", "its .git is not a file"),
        ("bare", ".git"),
        ("file", "not a folder of this user's"),
        ("gone", "is not there"),
    ] {
        let project = format!("owner/base/worktrees/repo/{name}");
        let config = lab.config_with(&project, "a-state");
        let said = refused_alone(section.clone(), &config);
        assert!(said.contains(why) && said.contains(name), "{name}: {said}");
    }
    let config = lab.config_with("owner/base/worktrees/repo/good", "a-state");
    let section = Section::check(section, &config.owner).ok().unwrap();
    assert!(section.refused.is_empty(), "the control");
}

/// A session file open to others is refused as an owner's secret.
#[test]
fn a_session_file_others_read_is_refused() {
    let lab = Lab::new();
    let config = lab.config();
    let section = lab.section();
    std::fs::set_permissions(
        lab.root.join("owner/session"),
        PermissionsExt::from_mode(0o640),
    )
    .unwrap();
    assert!(refused(section, &config).contains("at most mode 0600"));
}

/// The session file holds one token on one line, within the cap: empty, several lines, or one
/// byte past the cap is refused.
#[test]
fn a_session_file_holds_one_token_on_one_line() {
    let lab = Lab::new();
    let path = lab.root.join("owner/session");
    let cap = usize::try_from(MAX_SESSION_FILE).unwrap();
    for (text, ok) in [
        ("token\n".to_owned(), true),
        ("token".to_owned(), true),
        (String::new(), false),
        ("\n".to_owned(), false),
        ("one\ntwo\n".to_owned(), false),
        ("x".repeat(cap), true),
        ("x".repeat(cap + 1), false),
    ] {
        file(&path, &text, 0o600);
        assert_eq!(session(&path).is_ok(), ok, "{} bytes", text.len());
    }
    // Read again at each start: a mode opened since the check is refused there too.
    // Nor may it carry a set-id, sticky or execute bit.
    for mode in [0o640, 0o604, 0o644, 0o700, 0o4600, 0o2600, 0o1600] {
        file(&path, "token\n", mode);
        assert!(session(&path).is_err(), "mode {mode:o}");
    }
}
