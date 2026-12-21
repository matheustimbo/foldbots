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
        std::fs::write(root.join("key"), "lab-key-not-a-credential\n").unwrap();
        std::fs::set_permissions(root.join("key"), PermissionsExt::from_mode(0o600)).unwrap();
        std::fs::write(root.join("policy.json"), "{}").unwrap();
        std::fs::set_permissions(root.join("policy.json"), PermissionsExt::from_mode(0o644))
            .unwrap();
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
    assert!(error(lab.load(&file)).contains("named as it resolves"));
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
            for (spelled, expected) in [
                (place.clone(), "bots a and b share a place"),
                (via(place), "must be named as it resolves"),
            ] {
                let mut b = lab.bot("b");
                *b.pointer_mut(into).unwrap() = spelled.clone();
                let loaded = lab.load(&lab.file(vec![a.clone(), b]));
                let said = loaded
                    .map(|c| format!("loaded, refused {:?}", c.refused))
                    .unwrap_or_else(|e| e.0);
                assert!(
                    said.contains(expected),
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

/// Two bots never share a project, nor one inside the other; two read-only paths may meet,
/// such as one install of the provider; another bot's read-only path on a place a bot writes is
/// refused.
#[test]
fn projects_are_apart_and_read_only_paths_may_meet() {
    let lab = Lab::new();
    let a = lab.bot("a");
    let shared = lab.root.join("install");
    std::fs::create_dir(&shared).unwrap();
    let mut a2 = a.clone();
    a2["launch"]["read_only"] = json!([shared]);
    let mut b = lab.bot("b");
    b["launch"]["read_only"] = json!([shared]);
    lab.load(&lab.file(vec![a2, b])).expect("one install");

    let mut b = lab.bot("b");
    b["launch"]["project"] = a["launch"]["project"].clone();
    assert!(error(lab.load(&lab.file(vec![a.clone(), b]))).contains("share a place"));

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
    let held = lab.root.join("b-state/run");
    private(&held);
    let mut file = lab.file(vec![lab.bot("b")]);
    file["run"] = json!(held);
    assert!(error(lab.load(&file)).contains("run"));
}

/// A copy of `/usr/bin/true` at `path`, a program of this user's with one name.
fn program(path: &Path) -> PathBuf {
    std::fs::copy("/usr/bin/true", path).unwrap();
    std::fs::set_permissions(path, PermissionsExt::from_mode(0o700)).unwrap();
    path.to_owned()
}

/// A folder of this user's that anyone can write, without the sticky bit.
fn open_folder(path: &Path) -> PathBuf {
    std::fs::create_dir_all(path).unwrap();
    std::fs::set_permissions(path, PermissionsExt::from_mode(0o777)).unwrap();
    path.to_owned()
}

/// The launcher in a bot's project, which the bot writes, stops the node; the same program in a
/// folder of the owner's loads.
#[test]
fn a_launcher_inside_a_bots_project_stops_the_node() {
    let lab = Lab::new();
    let tools = lab.root.join("tools");
    private(&tools);
    let mut file = lab.file(vec![lab.bot("a"), lab.bot("b")]);
    file["launcher"] = json!(program(&tools.join("launcher")));
    lab.load(&file).expect("the control");
    file["launcher"] = json!(program(&lab.root.join("b-project/launcher")));
    let said = error(lab.load(&file));
    assert!(
        said.contains("launcher") && said.contains("b-project"),
        "{said}"
    );
}

/// A launcher below a folder anyone can write stops the node: another user can replace it.
#[test]
fn a_launcher_under_a_world_writable_folder_stops_the_node() {
    let lab = Lab::new();
    let open = open_folder(&lab.root.join("open"));
    let mut file = lab.file(vec![lab.bot("a")]);
    file["launcher"] = json!(program(&open.join("launcher")));
    let said = error(lab.load(&file));
    assert!(said.contains("others can write"), "{said}");
}

/// The run folder below a folder anyone can write stops the node.
#[test]
fn a_run_folder_under_a_world_writable_folder_stops_the_node() {
    let lab = Lab::new();
    let open = open_folder(&lab.root.join("open"));
    private(&open.join("run"));
    let mut file = lab.file(vec![lab.bot("a")]);
    file["run"] = json!(open.join("run"));
    let said = error(lab.load(&file));
    assert!(
        said.contains("run") && said.contains("others can write"),
        "{said}"
    );
}

/// Bot a's git in bot b's project, or its entry in b's state, refuses a alone; b runs.
#[test]
fn a_tool_in_another_bots_place_refuses_that_bot() {
    let lab = Lab::new();
    for (tool, place) in [("git", "b-project"), ("entry", "b-state")] {
        let b = lab.bot("b");
        let mut a = lab.bot("a");
        a["launch"]["tools"][tool] = json!(program(&lab.root.join(place).join(tool)));
        let config = lab.load(&lab.file(vec![a, b])).unwrap();
        let ids: Vec<&str> = config.bots.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["b"], "{tool} in {place}: {:?}", config.refused);
        let reason = &config.refused[0].reason;
        assert!(
            config.refused[0].bot == "a" && reason.contains(tool) && reason.contains(place),
            "{reason}"
        );
    }
}

/// The credential in a folder a bot reads stops the node.
#[test]
fn a_credential_under_a_bots_read_only_path_stops_the_node() {
    let lab = Lab::new();
    let shown = lab.root.join("shown");
    private(&shown);
    std::fs::copy(lab.root.join("key"), shown.join("key")).unwrap();
    let mut file = lab.file(vec![lab.bot("a")]);
    file["upstream"]["credential"] = json!(shown.join("key"));
    lab.load(&file).expect("the control, shown to no bot");
    let mut b = lab.bot("b");
    b["launch"]["read_only"] = json!([shown]);
    file["bots"] = json!([lab.bot("a"), b]);
    let said = error(lab.load(&file));
    assert!(
        said.contains("credential") && said.contains("shown"),
        "{said}"
    );
}

/// The policy writable by others, in a bot's project, or below a bot's read-only path stops the
/// node.
#[test]
fn a_policy_others_write_or_a_bot_reaches_stops_the_node() {
    let lab = Lab::new();
    let policy = lab.root.join("policy.json");
    let mut file = lab.file(vec![lab.bot("a"), lab.bot("b")]);
    std::fs::set_permissions(&policy, PermissionsExt::from_mode(0o666)).unwrap();
    assert!(error(lab.load(&file)).contains("others can write"));
    std::fs::set_permissions(&policy, PermissionsExt::from_mode(0o640)).unwrap();
    lab.load(&file).expect("the control");
    std::fs::set_permissions(&policy, PermissionsExt::from_mode(0o755)).unwrap();
    assert!(error(lab.load(&file)).contains("at most mode 0644"));

    let planted = lab.root.join("b-project/policy.json");
    std::fs::write(&planted, "{}").unwrap();
    std::fs::set_permissions(&planted, PermissionsExt::from_mode(0o644)).unwrap();
    file["policy"] = json!(planted);
    assert!(error(lab.load(&file)).contains("b-project"));

    let shown = lab.root.join("shown");
    private(&shown);
    std::fs::write(shown.join("policy.json"), "{}").unwrap();
    std::fs::set_permissions(shown.join("policy.json"), PermissionsExt::from_mode(0o644)).unwrap();
    file["policy"] = json!(shown.join("policy.json"));
    lab.load(&file).expect("the control, shown to no bot");
    let mut b = lab.bot("b");
    b["launch"]["read_only"] = json!([shown]);
    file["bots"] = json!([lab.bot("a"), b]);
    assert!(error(lab.load(&file)).contains("shown"));
}

/// The configuration file in a place a bot writes stops the node.
#[test]
fn the_configuration_inside_a_bots_place_stops_the_node() {
    let lab = Lab::new();
    let file = lab.file(vec![lab.bot("a")]);
    let path = lab.root.join("a-state/node.json");
    std::fs::write(&path, file.to_string()).unwrap();
    std::fs::set_permissions(&path, PermissionsExt::from_mode(0o600)).unwrap();
    let said = error(Config::load(&path));
    assert!(
        said.contains("configuration") && said.contains("a-state"),
        "{said}"
    );
}

/// A place named through a link is refused: the probe's link from a's state to a's project,
/// which a can later point at b's project.
#[test]
fn a_bots_places_are_named_as_they_resolve() {
    let lab = Lab::new();
    let mut a = lab.bot("a");
    let link = lab.root.join("a-state/proj-link");
    std::os::unix::fs::symlink(lab.root.join("a-project"), &link).unwrap();
    a["launch"]["project"] = json!(link);
    let config = lab.load(&lab.file(vec![a, lab.bot("b")])).unwrap();
    assert_eq!(config.bots.len(), 1, "{:?}", config.refused);
    assert!(
        config.refused[0].reason.contains("named as it resolves"),
        "{:?}",
        config.refused
    );
}

/// One bot's places are apart from each other: its project inside its own state is refused.
/// Two of its read-only paths may meet.
#[test]
fn a_bots_own_places_are_apart_but_read_only_paths_may_meet() {
    let lab = Lab::new();
    let mut a = lab.bot("a");
    let install = lab.root.join("install");
    std::fs::create_dir_all(install.join("bin")).unwrap();
    a["launch"]["read_only"] = json!([install, install.join("bin")]);
    lab.load(&lab.file(vec![a.clone()]))
        .expect("read-only paths meet");
    let inner = lab.root.join("a-state/proj");
    std::fs::create_dir(&inner).unwrap();
    a["launch"]["project"] = json!(inner);
    let config = lab.load(&lab.file(vec![a])).unwrap();
    assert!(config.bots.is_empty());
    assert!(
        config.refused[0].reason.contains("one inside the other"),
        "{:?}",
        config.refused
    );
}
