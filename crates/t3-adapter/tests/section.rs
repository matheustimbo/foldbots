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
                    "project": at("a-project"), "private": at("a-private"), "state": at("a-state"),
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

fn refused(section: Value, config: &Config) -> String {
    match Section::check(section, &config.owner) {
        Ok(_) => "accepted".into(),
        Err(e) => e,
    }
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
