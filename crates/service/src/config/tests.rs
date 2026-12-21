#![allow(clippy::unwrap_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::*;

struct Lab {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Lab {
    fn new() -> Lab {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        private(&root.join("run"));
        Lab { _dir: dir, root }
    }

    /// A bot's places, made, and its entry in the file.
    fn bot(&self, id: &str) -> Value {
        let at = |what: &str| self.root.join(format!("{id}-{what}"));
        for what in ["project", "state", "exit"] {
            std::fs::create_dir_all(at(what)).unwrap();
        }
        private(&at("private"));
        json!({
            "id": id,
            "provider": "claude-code",
            "socket_dir": at("exit"),
            "launch": {
                "project": at("project"),
                "private": at("private"),
                "state": at("state"),
                "home": self.root,
                "provider": "/usr/bin/true",
                "tools": {"bwrap": "/usr/bin/true", "gitfilter": "/usr/bin/true",
                          "entry": "/usr/bin/true", "git": "/usr/bin/git"},
            },
        })
    }

    fn file(&self, bots: Vec<Value>) -> Value {
        json!({
            "format": 1,
            "run": self.root.join("run"),
            "launcher": "/usr/bin/true",
            "policy": self.root.join("policy.json"),
            "upstream": {"origin": "http://127.0.0.1:9", "credential": self.root.join("key"),
                         "kind": "x-api-key"},
            "bots": bots,
        })
    }

    fn write(&self, value: &Value) -> PathBuf {
        let path = self.root.join("node.json");
        std::fs::write(&path, value.to_string()).unwrap();
        std::fs::set_permissions(&path, PermissionsExt::from_mode(0o600)).unwrap();
        path
    }

    fn load(&self, value: &Value) -> Result<Config, ConfigError> {
        Config::load(&self.write(value))
    }
}

fn private(path: &Path) {
    std::fs::create_dir_all(path).unwrap();
    std::fs::set_permissions(path, PermissionsExt::from_mode(0o700)).unwrap();
}

fn error(result: Result<Config, ConfigError>) -> String {
    result.map(|_| ()).unwrap_err().0
}

#[test]
fn two_bots_apart_load() {
    let lab = Lab::new();
    let config = lab
        .load(&lab.file(vec![lab.bot("a"), lab.bot("b")]))
        .unwrap();
    let ids: Vec<&str> = config.bots.iter().map(|b| b.id.as_str()).collect();
    assert_eq!(ids, ["a", "b"]);
    assert!(config.refused.is_empty());
    assert_eq!(config.bots[0].socket_dir, lab.root.join("a-exit"));
}

#[test]
fn the_file_must_be_private_regular_and_this_users() {
    let lab = Lab::new();
    let path = lab.write(&lab.file(vec![lab.bot("a")]));
    Config::load(&path).expect("the control");
    for mode in [0o640, 0o604, 0o620] {
        std::fs::set_permissions(&path, PermissionsExt::from_mode(mode)).unwrap();
        assert!(
            error(Config::load(&path)).contains("make it private"),
            "{mode:o}"
        );
    }
    std::fs::set_permissions(&path, PermissionsExt::from_mode(0o600)).unwrap();
    let link = lab.root.join("link.json");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert!(error(Config::load(&link)).contains("cannot open"));
    assert!(error(Config::load(&lab.root)).contains("not a regular file"));
}

#[test]
fn a_file_past_the_cap_is_refused() {
    let lab = Lab::new();
    let path = lab.write(&lab.file(vec![lab.bot("a")]));
    let text = std::fs::read_to_string(&path).unwrap();
    let cap = usize::try_from(MAX_CONFIG_FILE).unwrap();
    std::fs::write(&path, format!("{text}{}", " ".repeat(cap - text.len()))).unwrap();
    Config::load(&path).expect("at the cap");
    std::fs::write(&path, format!("{text}{}", " ".repeat(cap + 1 - text.len()))).unwrap();
    assert!(error(Config::load(&path)).contains("larger than"));
}

#[test]
fn unknown_fields_are_refused_at_every_level() {
    let lab = Lab::new();
    let good = lab.file(vec![lab.bot("a")]);
    for pointer in ["", "/upstream", "/bots/0"] {
        let mut file = good.clone();
        file.pointer_mut(pointer)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("surprise".into(), json!(1));
        assert!(
            error(lab.load(&file)).contains("unknown field `surprise`"),
            "{pointer}"
        );
    }
}

#[test]
fn another_format_is_refused() {
    let lab = Lab::new();
    let mut file = lab.file(vec![lab.bot("a")]);
    file["format"] = json!(2);
    assert!(error(lab.load(&file)).contains("format 2"));
}

#[test]
fn every_path_is_absolute() {
    let lab = Lab::new();
    let good = lab.file(vec![lab.bot("a")]);
    for pointer in [
        "/run",
        "/launcher",
        "/policy",
        "/upstream/credential",
        "/bots/0/socket_dir",
    ] {
        let mut file = good.clone();
        *file.pointer_mut(pointer).unwrap() = json!("relative/path");
        assert!(
            error(lab.load(&file)).contains("not an absolute path"),
            "{pointer}"
        );
    }
}

/// The file names where a credential is, never the credential: there is no field for one, so a
/// credential written in the file is an unknown field.
#[test]
fn the_file_has_no_place_for_a_credential() {
    let lab = Lab::new();
    let mut file = lab.file(vec![lab.bot("a")]);
    file["upstream"]["key"] = json!("sk-not-a-real-key");
    assert!(error(lab.load(&file)).contains("unknown field `key`"));
}

#[test]
fn the_run_folder_is_private_and_named_as_it_resolves() {
    let lab = Lab::new();
    let good = lab.file(vec![lab.bot("a")]);
    lab.load(&good).expect("the control");
    std::fs::set_permissions(lab.root.join("run"), PermissionsExt::from_mode(0o750)).unwrap();
    assert!(error(lab.load(&good)).contains("mode 0700"));
    std::fs::set_permissions(lab.root.join("run"), PermissionsExt::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink(lab.root.join("run"), lab.root.join("alias")).unwrap();
    let mut file = good.clone();
    file["run"] = json!(lab.root.join("alias"));
    assert!(error(lab.load(&file)).contains("folder this user owns"));
}

#[test]
fn ids_are_plain_and_unique_in_any_case() {
    let lab = Lab::new();
    for bad in ["", "-a", "a/b", "a b", "é", &"a".repeat(MAX_BOT_ID + 1)] {
        let mut bot = lab.bot("a");
        bot["id"] = json!(bad);
        assert!(
            error(lab.load(&lab.file(vec![bot]))).contains("is not 1 to"),
            "{bad:?}"
        );
    }
    let mut twin = lab.bot("b");
    twin["id"] = json!("A");
    assert!(error(lab.load(&lab.file(vec![lab.bot("a"), twin]))).contains("two bots are named"));
}

#[test]
fn fields_the_service_writes_are_refused_in_launch() {
    let lab = Lab::new();
    for field in SERVICE_OWNED {
        let mut bot = lab.bot("a");
        bot["launch"][field] = json!([]);
        let said = error(lab.load(&lab.file(vec![bot])));
        assert!(
            said.contains("which the service writes itself"),
            "{field}: {said}"
        );
    }
}

/// A provider that would receive the engine's token another way than an argument the launcher
/// strips is refused, saying why, and the other bots still load.
#[test]
fn an_unsupported_provider_kind_refuses_that_bot_alone() {
    let lab = Lab::new();
    let mut other = lab.bot("b");
    other["provider"] = json!("codex");
    let config = lab.load(&lab.file(vec![lab.bot("a"), other])).unwrap();
    assert_eq!(config.bots.len(), 1);
    assert_eq!(config.refused[0].bot, "b");
    let reason = &config.refused[0].reason;
    assert!(
        reason.contains("\"codex\" is not supported for a confined bot"),
        "{reason}"
    );
    assert!(
        reason.contains("standard input, in a file or in its environment"),
        "{reason}"
    );
}

#[test]
fn a_bot_whose_places_do_not_resolve_is_refused_alone() {
    let lab = Lab::new();
    let mut other = lab.bot("b");
    other["launch"]["state"] = json!(lab.root.join("nowhere"));
    let config = lab.load(&lab.file(vec![lab.bot("a"), other])).unwrap();
    assert_eq!(config.bots.len(), 1);
    assert!(config.refused[0].reason.contains("cannot resolve"));
}

/// Each place one bot keeps to itself, given to the other bot in each role, through a link too:
/// refused, naming both bots. The control loads.
#[test]
fn two_bots_never_share_their_own_places() {
    let lab = Lab::new();
    let a = lab.bot("a");
    std::os::unix::fs::symlink(&lab.root, lab.root.join("via")).unwrap();
    let via = |p: &Value| {
        json!(
            lab.root
                .join("via")
                .join(Path::new(p.as_str().unwrap()).file_name().unwrap())
        )
    };
    let owned = [
        ("socket", a["socket_dir"].clone()),
        ("private", a["launch"]["private"].clone()),
        ("state", a["launch"]["state"].clone()),
    ];
    let mut cases = 0;
    for (name, place) in &owned {
        for into in [
            "/socket_dir",
            "/launch/private",
            "/launch/state",
            "/launch/project",
        ] {
            for spelled in [place.clone(), via(place)] {
                let mut b = lab.bot("b");
                *b.pointer_mut(into).unwrap() = spelled.clone();
                let loaded = lab.load(&lab.file(vec![a.clone(), b]));
                let said = loaded
                    .map(|c| format!("loaded, refused {:?}", c.refused))
                    .unwrap_or_else(|e| e.0);
                assert!(
                    said.contains("bots a and b share a place"),
                    "{name} as {into} {spelled}: {said}"
                );
                cases += 1;
            }
        }
        let mut b = lab.bot("b");
        b["launch"]["read_only"] = json!([place]);
        let said = error(lab.load(&lab.file(vec![a.clone(), b])));
        assert!(said.contains("share a place"), "{name} read-only: {said}");
        // Below it, too.
        let inside = Path::new(place.as_str().unwrap()).join("below");
        std::fs::create_dir_all(&inside).unwrap();
        let mut b = lab.bot("b");
        b["launch"]["read_only"] = json!([inside]);
        assert!(error(lab.load(&lab.file(vec![a.clone(), b]))).contains("share a place"));
        cases += 2;
    }
    assert_eq!(cases, 30);
}

/// Two bots may work in one project, and read one install of their provider; a project inside
/// another bot's project, or another bot's read-only path in a place a bot writes, is refused.
#[test]
fn projects_are_one_or_apart_and_read_only_paths_may_meet() {
    let lab = Lab::new();
    let a = lab.bot("a");
    let shared = lab.root.join("install");
    std::fs::create_dir(&shared).unwrap();
    let mut a2 = a.clone();
    a2["launch"]["read_only"] = json!([shared]);
    let mut b = lab.bot("b");
    b["launch"]["project"] = a["launch"]["project"].clone();
    b["launch"]["read_only"] = json!([shared]);
    lab.load(&lab.file(vec![a2, b]))
        .expect("one project, one install");

    let inner = Path::new(a["launch"]["project"].as_str().unwrap()).join("sub");
    std::fs::create_dir(&inner).unwrap();
    let mut b = lab.bot("b");
    b["launch"]["project"] = json!(inner);
    assert!(error(lab.load(&lab.file(vec![a.clone(), b]))).contains("share a place"));

    let mut b = lab.bot("b");
    b["launch"]["read_only"] = json!([a["launch"]["project"]]);
    assert!(error(lab.load(&lab.file(vec![a.clone(), b]))).contains("share a place"));
}

#[test]
fn the_run_folder_is_apart_from_every_bot() {
    let lab = Lab::new();
    let mut b = lab.bot("b");
    b["launch"]["read_only"] = json!([lab.root.join("run")]);
    assert!(error(lab.load(&lab.file(vec![lab.bot("a"), b]))).contains("run"));
    let mut b = lab.bot("b");
    b["launch"]["state"] = json!(lab.root);
    assert!(error(lab.load(&lab.file(vec![b]))).contains("one inside the other"));
}
