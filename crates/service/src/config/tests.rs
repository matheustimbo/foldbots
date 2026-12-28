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
        std::fs::create_dir_all(self.root.join("home")).unwrap();
        private(&at("private"));
        json!({
            "id": id,
            "provider": "claude-code",
            "socket_dir": at("exit"),
            "launch": {
                "project": at("project"),
                "private": at("private"),
                "state": at("state"),
                "home": self.root.join("home"),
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
    for mode in [0o750, 0o1700, 0o2700, 0o4700] {
        std::fs::set_permissions(lab.root.join("run"), PermissionsExt::from_mode(mode)).unwrap();
        assert!(error(lab.load(&good)).contains("mode 0700"), "{mode:o}");
    }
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

/// A provider that would receive the engine's token in a form the launcher does not know is
/// refused, saying why, and the other bots still load.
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
        reason.contains("whose arguments and standard input the launcher knows"),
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

/// Each reason a bot is refused alone, as a change to its entry, with words of the refusal.
fn refusals(lab: &Lab) -> Vec<(&'static str, Value, &'static str)> {
    let link = lab.root.join("b-link");
    if !link.exists() {
        std::fs::create_dir_all(lab.root.join("b-linked")).unwrap();
        std::os::unix::fs::symlink(lab.root.join("b-linked"), &link).unwrap();
    }
    vec![
        ("/launch/env", json!([["TZ", "a\nb"]]), "line break"),
        ("/launch/inside", json!("/work//b"), "launch.inside"),
        ("/launch/provider", json!("/usr/./b"), "launch.provider"),
        ("/launch/path", json!(["/home"]), "launch.path"),
        ("/launch/label", json!("a\nb"), "launch.label"),
        ("/launch/tools", Value::Null, "name no tools"),
        ("/launch/surprise", json!(1), "unknown field"),
        ("/provider", json!("codex"), "is not supported"),
        ("/launch/private", json!(link), "named as it resolves"),
        (
            "/socket_dir",
            json!(link.join("exit")),
            "named as it resolves",
        ),
        (
            "/launch/read_only",
            json!([lab.root.join("gone")]),
            "cannot resolve",
        ),
    ]
}

/// `bot` with `value` at `pointer`; null removes the field.
fn changed(mut bot: Value, pointer: &str, value: &Value) -> Value {
    let (at, field) = pointer.rsplit_once('/').unwrap();
    let at = bot.pointer_mut(at).unwrap().as_object_mut().unwrap();
    if value.is_null() {
        at.remove(field);
    } else {
        at.insert(field.into(), value.clone());
    }
    bot
}

/// A bot refused for a reason of its own still keeps its places: its provider of an earlier run
/// may be alive. A good bot that shares one refuses the whole file, whatever refused the other,
/// in either order. The control: the same bot, sharing nothing, is refused alone.
#[test]
fn a_refused_bots_places_are_still_compared() {
    let lab = Lab::new();
    let mut wrong = Vec::new();
    for (pointer, value, said) in refusals(&lab) {
        let b = changed(lab.bot("b"), pointer, &value);
        let config = lab.load(&lab.file(vec![lab.bot("a"), b.clone()])).unwrap();
        assert_eq!(config.bots.len(), 1, "{pointer}: {:?}", config.refused);
        assert!(
            config.refused[0].bot == "b" && config.refused[0].reason.contains(said),
            "{pointer}: {:?}",
            config.refused
        );
        for field in ["state", "project"] {
            let mut a = lab.bot("a");
            a["launch"][field] = b["launch"][field].clone();
            for bots in [vec![a.clone(), b.clone()], vec![b.clone(), a.clone()]] {
                let got = lab
                    .load(&lab.file(bots))
                    .map(|c| format!("loaded, refused {:?}", c.refused))
                    .unwrap_or_else(|e| e.0);
                if !got.contains("share a place") {
                    wrong.push(format!("{pointer}, {field}: {got}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The place a refused bot names through a link is the one it leads to, and one that does not
/// exist yet is where it would be: a good bot there refuses the whole file.
#[test]
fn a_refused_bots_place_is_compared_where_it_leads() {
    let lab = Lab::new();
    std::os::unix::fs::symlink(lab.root.join("a-state"), lab.root.join("alias")).unwrap();
    for place in ["alias", "alias/not-made/yet", "a-state/not-made/yet"] {
        let mut b = lab.bot("b");
        b["launch"]["state"] = json!(lab.root.join(place));
        let said = error(lab.load(&lab.file(vec![lab.bot("a"), b])));
        assert!(
            said.contains("bots a and b share a place"),
            "{place}: {said}"
        );
    }
}

/// A place that cannot be compared refuses the whole file: one missing, one that is no path, a
/// relative one, a link that leads nowhere, and `..` below a folder that does not exist.
#[test]
fn a_place_that_cannot_be_compared_refuses_the_whole_file() {
    let lab = Lab::new();
    std::os::unix::fs::symlink(lab.root.join("gone"), lab.root.join("dangling")).unwrap();
    for (pointer, value) in [
        ("/launch/state", Value::Null),
        ("/launch/project", json!(7)),
        ("/launch/private", json!("b-private")),
        // There, below the folder the tests run in.
        ("/launch/private", json!("src")),
        ("/launch/read_only", json!("/usr")),
        ("/launch/read_only", json!([7])),
        ("/launch/state", json!(lab.root.join("dangling"))),
        ("/launch/state", json!(lab.root.join("dangling/below"))),
        ("/launch/state", json!(lab.root.join("gone/../a-state"))),
    ] {
        let b = changed(lab.bot("b"), pointer, &value);
        let said = error(lab.load(&lab.file(vec![lab.bot("a"), b])));
        assert!(
            said.contains("bot b") && said.contains("cannot be compared"),
            "{pointer} {value}: {said}"
        );
    }
}

/// A good bot's home or tool, and a path of the engine's, at or below a place of a bot refused
/// for a reason of its own are refused as they are with any other bot's place.
#[test]
fn an_owners_path_in_a_refused_bots_place_is_refused() {
    let lab = Lab::new();
    let mut wrong = Vec::new();
    lab.bot("b");
    let home = lab.root.join("b-state/home");
    std::fs::create_dir_all(&home).unwrap();
    let git = program(&lab.root.join("b-project/git"));
    for (pointer, value, _) in refusals(&lab) {
        let b = changed(lab.bot("b"), pointer, &value);
        for (field, path) in [("/launch/home", &home), ("/launch/tools/git", &git)] {
            let a = changed(lab.bot("a"), field, &json!(path));
            let config = lab.load(&lab.file(vec![a, b.clone()])).unwrap();
            let refused: Vec<&str> = config.refused.iter().map(|r| r.bot.as_str()).collect();
            if !config.bots.is_empty() || !refused.contains(&"a") {
                wrong.push(format!("{pointer}, {field}: refused {refused:?}"));
            }
        }
        let config = lab.load(&lab.file(vec![lab.bot("a"), b])).unwrap();
        let engine = config.owner.check("engine.cli", &git, OwnerKind::Program);
        if !engine.is_err_and(|e| e.contains("b-project")) {
            wrong.push(format!("{pointer}: the engine's program passes"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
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

/// A place named through a link refuses that bot alone when no bot can change the link, also one
/// both bots' places go through.
#[test]
fn a_bots_places_are_named_as_they_resolve() {
    let lab = Lab::new();
    std::os::unix::fs::symlink(&lab.root, lab.root.join("via")).unwrap();
    let mut a = lab.bot("a");
    a["launch"]["project"] = json!(lab.root.join("via/a-project"));
    let mut c = lab.bot("c");
    c["launch"]["project"] = json!(lab.root.join("via/c-project"));
    let config = lab.load(&lab.file(vec![a, lab.bot("b"), c])).unwrap();
    assert_eq!(config.bots.len(), 1, "{:?}", config.refused);
    for refusal in &config.refused {
        assert!(
            refusal.reason.contains("named as it resolves"),
            "{refusal:?}"
        );
    }
}

/// A place named through a link that sits where a bot writes refuses the whole file from the
/// first start, wherever the link leads: that bot could point it at another bot's place later, and
/// then the whole file would be refused by its doing. The link in one of the bot's own places
/// counts, and so does one met on the way, or behind another link.
#[test]
fn a_place_named_through_a_link_a_bot_can_change_refuses_the_whole_file() {
    let lab = Lab::new();
    let (a, b) = (lab.bot("a"), lab.bot("b"));
    std::fs::create_dir_all(lab.root.join("apart/deep")).unwrap();
    let link = |name: &str, to: &str| {
        std::os::unix::fs::symlink(lab.root.join(to), lab.root.join(name)).unwrap();
    };
    link("a-state/leaf", "apart");
    link("a-project/way", "apart");
    link("a-private/kept", "apart");
    link("outside", "a-state/leaf");
    for (name, holder) in [
        ("a-state/leaf", "state folder"),
        ("a-project/way/deep", "project"),
        ("a-project/way/not-made", "project"),
        ("a-private/kept", "launcher folder"),
        ("outside", "state folder"),
        ("outside/deep", "state folder"),
    ] {
        for id in ["b", "a"] {
            let mut bots = vec![a.clone(), b.clone()];
            let bot = usize::from(id == "b");
            bots[bot]["launch"]["read_only"] = json!([lab.root.join(name)]);
            let said = error(lab.load(&lab.file(bots)));
            assert!(
                said.contains(&format!("bot {id}: "))
                    && said.contains(&format!("a link in bot a's {holder}")),
                "{name} of {id}: {said}"
            );
        }
    }
    // No bot writes in a read-only path, so a link there refuses the bot it names alone.
    link("shown-leaf", "apart");
    let shown = lab.root.join("shown");
    std::fs::create_dir(&shown).unwrap();
    std::fs::rename(lab.root.join("shown-leaf"), shown.join("leaf")).unwrap();
    let mut bots = vec![a.clone(), b.clone()];
    bots[0]["launch"]["read_only"] = json!([shown]);
    bots[1]["launch"]["project"] = json!(shown.join("leaf"));
    let config = lab.load(&lab.file(bots)).unwrap();
    assert_eq!(config.bots.len(), 1, "{:?}", config.refused);
    assert_eq!(config.refused[0].bot, "b");
    // The control: the same folders with no link of a bot's on the way.
    let mut b = b;
    b["launch"]["project"] = json!(lab.root.join("apart"));
    assert_eq!(lab.load(&lab.file(vec![a, b])).unwrap().bots.len(), 2);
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

/// The field names a type's derived `Deserialize` reads, as serde hands them to the format.
fn fields<T: serde::de::DeserializeOwned>() -> Vec<&'static str> {
    use serde::de::{Error, Visitor};
    struct Probe<'a>(&'a mut Vec<&'static str>);
    impl<'de> serde::Deserializer<'de> for Probe<'_> {
        type Error = serde::de::value::Error;
        fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
            Err(Self::Error::custom("not a struct"))
        }
        fn deserialize_struct<V: Visitor<'de>>(
            self,
            _: &'static str,
            fields: &'static [&'static str],
            _: V,
        ) -> Result<V::Value, Self::Error> {
            self.0.extend(fields);
            Err(Self::Error::custom("probed"))
        }
        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf
            option unit unit_struct newtype_struct seq tuple tuple_struct map enum identifier
            ignored_any
        }
    }
    let mut found = Vec::new();
    let _ = T::deserialize(Probe(&mut found));
    assert!(
        !found.is_empty(),
        "{} is not a struct",
        std::any::type_name::<T>()
    );
    found.sort_unstable();
    found
}

/// Every field of the launcher's settings is one the service reads into its own type, or one
/// it writes itself: a field the launcher gains fails this until the service reads it. The
/// same for the launcher's tools.
#[test]
fn the_service_reads_every_field_of_the_launchers_settings() {
    let mut read = fields::<LaunchFile>();
    read.extend(SERVICE_OWNED);
    read.sort_unstable();
    assert_eq!(read, fields::<launch::settings::Settings>());
    let mut tools = TOOLS.to_vec();
    tools.sort_unstable();
    assert_eq!(tools, fields::<launch::settings::Tools>());
}

/// A made-up login in `folder`, made private.
fn sign_in(folder: &Path) -> PathBuf {
    private(folder);
    let login = folder.join(claude_login::FILE);
    std::fs::write(&login, r#"{"claudeAiOauth":{"accessToken":"made-up"}}"#).unwrap();
    std::fs::set_permissions(&login, PermissionsExt::from_mode(0o600)).unwrap();
    login
}

/// The owner's login goes to the model API or stays on this machine: with one bot on it, another
/// origin refuses the file.
#[test]
fn a_bot_on_the_login_and_another_origin_stop_the_node() {
    let lab = Lab::new();
    sign_in(&lab.root.join("home/.claude"));
    let mut a = lab.bot("a");
    a["model_credential"] = json!(CLAUDE_LOGIN);
    let mut file = lab.file(vec![lab.bot("b"), a]);
    lab.load(&file).expect("a loopback origin");
    file["upstream"]["origin"] = json!("https://api.anthropic.com");
    lab.load(&file).expect("the model API");
    file["upstream"]["origin"] = json!("https://gateway.example");
    let said = error(lab.load(&file));
    for word in ["bot a", CLAUDE_LOGIN, "https://api.anthropic.com"] {
        assert!(said.contains(word), "{word}: {said}");
    }
    file["bots"] = json!([lab.bot("b")]);
    lab.load(&file).expect("no bot on the login");
}

/// A bot that is shown the owner's login could read all of it, the refresh token too, whatever
/// pays for its own calls. The bot is refused, by its home's login or by another bot's. A folder
/// beside the login may be shown.
#[test]
fn a_bot_shown_a_claude_login_is_refused() {
    let lab = Lab::new();
    let home = lab.root.join("home/.claude");
    std::fs::create_dir_all(home.join("skills")).unwrap();
    let work = lab.root.join("work-account");
    let refused = |a: &Value, b: &Value| {
        let config = lab.load(&lab.file(vec![a.clone(), b.clone()])).unwrap();
        let said: Vec<(String, String)> = config
            .refused
            .into_iter()
            .map(|r| (r.bot, r.reason))
            .collect();
        said
    };
    let shows = |path: &Path| {
        let mut b = lab.bot("b");
        b["launch"]["read_only"] = json!([path]);
        b
    };
    let plain = lab.bot("a");
    let (home_login, work_login) = (sign_in(&home), sign_in(&work));
    for shown in [&home, &home_login] {
        let said = refused(&plain, &shows(shown));
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].0 == "b" && said[0].1.contains("a Claude Code login"),
            "{said:?}"
        );
        assert!(said[0].1.contains("a folder below it"), "{said:?}");
    }
    assert_eq!(refused(&plain, &shows(&home.join("skills"))), []);
    // Nothing names the other folder as a login until a bot does.
    assert_eq!(refused(&plain, &shows(&work)), []);
    let mut a = plain.clone();
    a["model_credential"] = json!(CLAUDE_LOGIN);
    a["claude_config_dir"] = json!(work);
    assert_eq!(refused(&a, &lab.bot("b")), []);
    for shown in [&work, &work_login] {
        let mut bots: Vec<String> = refused(&a, &shows(shown))
            .into_iter()
            .map(|r| r.0)
            .collect();
        bots.sort_unstable();
        assert_eq!(bots, ["a", "b"], "{}", shown.display());
    }
}

/// Not only a read-only path shows a login: each place the bot writes in is judged too.
#[test]
fn a_login_in_a_place_the_bot_writes_is_refused() {
    let lab = Lab::new();
    let work = lab.root.join("work-account");
    sign_in(&work);
    let mut a = lab.bot("a");
    a["model_credential"] = json!(CLAUDE_LOGIN);
    a["claude_config_dir"] = json!(work);
    for (field, name) in [("project", "project"), ("state", "state folder")] {
        let mut b = lab.bot("b");
        b["launch"][field] = json!(work);
        let config = lab.load(&lab.file(vec![a.clone(), b])).unwrap();
        let said = |bot: &str| {
            let refused = config.refused.iter().find(|r| r.bot == bot);
            refused.map(|r| r.reason.clone()).unwrap_or_default()
        };
        let why = said("b");
        assert!(
            why.starts_with(&format!("its {name} ")) && why.contains("a Claude Code login"),
            "{field}: {why}"
        );
    }
}

/// The settings the service writes carry every field of the launcher's settings, each from the
/// checked value, when the owner sets every optional one, the login's aside for a bot that is not
/// on it; and the launcher's own checks of the settings, `protect` among them, pass.
#[test]
fn the_written_settings_carry_every_field_checked() {
    let lab = Lab::new();
    let mut a = lab.bot("a");
    let shown = lab.root.join("shown");
    std::fs::create_dir(&shown).unwrap();
    let login = sign_in(&lab.root.join("home/.claude"));
    a["launch"]["inside"] = json!("/work/a");
    a["launch"]["read_only"] = json!([shown]);
    a["launch"]["env"] = json!([["TZ", "UTC"]]);
    a["launch"]["protect"] = json!(["engine.json"]);
    a["launch"]["path"] = json!(["/usr/bin", "/bin"]);
    a["launch"]["label"] = json!("lab-a");
    a["launch"]["tools"]["fusermount"] = json!("/usr/bin/true");
    let written = |a: &Value| {
        let config = lab.load(&lab.file(vec![a.clone()])).unwrap();
        let bot = &config.bots[0];
        crate::bot::written(&bot.launch, &bot.socket_dir, &bot.credential)
    };
    let keys = |written: &Value| {
        let mut keys: Vec<String> = written.as_object().unwrap().keys().cloned().collect();
        keys.sort_unstable();
        keys
    };
    let mut every = fields::<launch::settings::Settings>();
    let on_the_host = keys(&written(&a));
    a["model_credential"] = json!(CLAUDE_LOGIN);
    let written = written(&a);
    assert_eq!(keys(&written), every);
    every.retain(|field| *field != "claude_login");
    assert_eq!(on_the_host, every);
    let tools: Vec<&str> = written["tools"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(tools.len(), TOOLS.len(), "{tools:?}");
    assert_eq!(written["home"], json!(lab.root.join("home")));
    assert_eq!(written["label"], json!("lab-a"));
    assert_eq!(written["claude_login"], json!(login));
}

/// A bot's home at, below or bound from a place of any bot, its own included, refuses that bot:
/// the owner's git reads its settings from there, outside every jail. Places below a home load.
#[test]
fn a_home_at_or_below_a_bots_place_refuses_that_bot() {
    let lab = Lab::new();
    let b = lab.bot("b");
    let below = lab.root.join("b-state/home");
    std::fs::create_dir(&below).unwrap();
    for home in [
        lab.root.join("b-state"),
        below,
        lab.root.join("a-state"),
        lab.root.join("b-project"),
    ] {
        let mut a = lab.bot("a");
        a["launch"]["home"] = json!(home);
        let config = lab.load(&lab.file(vec![a, b.clone()])).unwrap();
        let ids: Vec<&str> = config.bots.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["b"], "{}: {:?}", home.display(), config.refused);
        let reason = &config.refused[0].reason;
        assert!(
            reason.contains("launch.home") && reason.contains("is or is held by"),
            "{reason}"
        );
    }
    // The places of a bot below its home.
    let home = lab.root.join("owner");
    std::fs::create_dir(&home).unwrap();
    let mut c = lab.bot("c");
    for (field, name) in [("project", "c-project"), ("state", "c-state")] {
        std::fs::create_dir(home.join(name)).unwrap();
        c["launch"][field] = json!(home.join(name));
    }
    c["launch"]["home"] = json!(home);
    let config = lab.load(&lab.file(vec![c])).unwrap();
    assert!(config.refused.is_empty(), "{:?}", config.refused);
}

/// The system's temporary folder: root's, sticky, and open to all. It is asked for by name, since
/// `TMPDIR` can name a folder that is none of that.
fn sticky_folder() -> PathBuf {
    let tmp = Path::new("/tmp").canonicalize().unwrap();
    let meta = std::fs::metadata(&tmp).unwrap();
    assert!(
        meta.mode() & 0o1002 == 0o1002 && meta.uid() == 0,
        "this test needs {} to be root's, sticky and open to all",
        tmp.display()
    );
    tmp
}

/// An owner's path whose own folder others can write is refused even when that folder has the
/// sticky bit: a program, a policy or a home there can be removed by its owner and replaced
/// later by another user's file of the same name, which no check after load sees. The same
/// path in a folder of the owner's loads.
#[test]
fn an_owner_path_in_a_folder_others_write_is_refused_even_sticky() {
    let lab = Lab::new();
    let tools = lab.root.join("tools");
    private(&tools);
    let mut file = lab.file(vec![lab.bot("a")]);
    file["launcher"] = json!(program(&tools.join("launcher")));
    lab.load(&file).expect("the control");

    // One of this user's, and one of root's, whose sticky bit is trusted elsewhere.
    let own = open_folder(&lab.root.join("sticky"));
    std::fs::set_permissions(&own, PermissionsExt::from_mode(0o1777)).unwrap();
    for sticky in [own, sticky_folder()] {
        let planted = tempfile::Builder::new().tempfile_in(&sticky).unwrap();
        std::fs::copy("/usr/bin/true", planted.path()).unwrap();
        std::fs::set_permissions(planted.path(), PermissionsExt::from_mode(0o700)).unwrap();
        file["launcher"] = json!(planted.path());
        let said = error(lab.load(&file));
        assert!(said.contains("the sticky bit or not"), "{said}");

        // A home that sits there is refused too.
        let home = tempfile::tempdir_in(&sticky).unwrap();
        let mut a = lab.bot("a");
        a["launch"]["home"] = json!(home.path());
        let config = lab.load(&lab.file(vec![a])).unwrap();
        assert!(
            config.refused[0].reason.contains("the sticky bit or not"),
            "{:?}",
            config.refused
        );
    }
}

/// Paths are compared as bytes: a doubled slash, a `.` part or a trailing slash is refused, in a
/// place that exists and in a socket folder not made yet, and in an owner's path, which the
/// operating system would all read as the plain spelling.
#[test]
fn paths_are_judged_as_bytes() {
    let lab = Lab::new();
    let spelled = |path: &Path, how: &str| -> Value {
        let text = path.to_str().unwrap();
        let (head, leaf) = text.rsplit_once('/').unwrap();
        json!(match how {
            "double" => format!("{head}//{leaf}"),
            "dot" => format!("{head}/./{leaf}"),
            _ => format!("{text}/"),
        })
    };
    for how in ["double", "dot", "trailing"] {
        for pointer in ["/launch/state", "/launch/project", "/socket_dir"] {
            let mut a = lab.bot("a");
            let plain = PathBuf::from(a.pointer(pointer).unwrap().as_str().unwrap());
            let plain = if pointer == "/socket_dir" {
                plain.join("not-made-yet")
            } else {
                plain
            };
            *a.pointer_mut(pointer).unwrap() = spelled(&plain, how);
            let config = lab.load(&lab.file(vec![a])).unwrap();
            assert!(config.bots.is_empty(), "{how} {pointer}");
            let reason = &config.refused[0].reason;
            assert!(
                reason.contains("byte for byte") || reason.contains("repeated `/`"),
                "{how} {pointer}: {reason}"
            );
        }
        let mut file = lab.file(vec![lab.bot("a")]);
        file["policy"] = spelled(&lab.root.join("policy.json"), how);
        let said = error(lab.load(&file));
        assert!(said.contains("byte for byte"), "{how} policy: {said}");
    }
}

/// `launch.env` holds what the jail takes, refused at load: a name given twice, a value with a
/// NUL or a line break, and a value past the bound. A value at the bound loads.
#[test]
fn launch_env_is_judged_at_load_as_the_jail_judges_it() {
    let lab = Lab::new();
    let at_bound = "x".repeat(MAX_ENV_VALUE);
    let past = "x".repeat(MAX_ENV_VALUE + 1);
    for (env, said) in [
        (json!([["TZ", "UTC"], ["TZ", "UTC"]]), "TZ"),
        (json!([["TZ", "U\u{0}TC"]]), "NUL"),
        (json!([["TZ", "UTC\nLD_PRELOAD=/x"]]), "line break"),
        (json!([["TZ", "UTC\r"]]), "line break"),
        (json!([["TZ", past]]), "past 4096"),
    ] {
        let mut a = lab.bot("a");
        a["launch"]["env"] = env.clone();
        let config = lab.load(&lab.file(vec![a])).unwrap();
        assert!(config.bots.is_empty(), "{env}");
        assert!(
            config.refused[0].reason.contains(said),
            "{env}: {:?}",
            config.refused
        );
    }
    let mut a = lab.bot("a");
    a["launch"]["env"] = json!([["TZ", at_bound]]);
    let config = lab.load(&lab.file(vec![a])).unwrap();
    assert!(config.refused.is_empty(), "{:?}", config.refused);
}

/// The paths inside the jail are spelled plainly, the search path is the launcher's rule, and
/// the label holds no line break: each refused at load, never at the first provider start.
#[test]
fn the_other_launcher_fields_are_judged_at_load() {
    let lab = Lab::new();
    for (pointer, value, said) in [
        ("inside", json!("/work//a"), "repeated `/`"),
        ("provider", json!("/usr/bin/./true"), "with no `.`"),
        ("path", json!(["/home"]), "search path"),
        ("label", json!("a\nb"), "line break"),
    ] {
        let mut a = lab.bot("a");
        a["launch"][pointer] = value.clone();
        let config = lab.load(&lab.file(vec![a])).unwrap();
        assert!(config.bots.is_empty(), "{pointer} {value}");
        assert!(
            config.refused[0].reason.contains(said),
            "{pointer} {value}: {:?}",
            config.refused
        );
    }
}

/// The policy is judged again at each read, by its open descriptor: a mode others may write, a
/// second name, or another file in its place with another mode is refused; the same file as at
/// load opens.
#[test]
fn the_policy_is_judged_again_by_its_descriptor() {
    let lab = Lab::new();
    let config = lab.load(&lab.file(vec![lab.bot("a")])).unwrap();
    let policy = lab.root.join("policy.json");
    config.policy.open().expect("the file checked at load");
    std::fs::set_permissions(&policy, PermissionsExt::from_mode(0o666)).unwrap();
    let said = config.policy.open().unwrap_err();
    assert!(said.contains("not the file checked at start"), "{said}");
    std::fs::set_permissions(&policy, PermissionsExt::from_mode(0o644)).unwrap();
    config.policy.open().expect("as at load again");
    std::fs::hard_link(&policy, lab.root.join("second-name")).unwrap();
    assert!(config.policy.open().is_err(), "a second name");
    std::fs::remove_file(lab.root.join("second-name")).unwrap();
    std::fs::remove_file(&policy).unwrap();
    std::fs::write(&policy, "{}").unwrap();
    std::fs::set_permissions(&policy, PermissionsExt::from_mode(0o600)).unwrap();
    assert!(config.policy.open().is_err(), "another file, another mode");
    std::fs::remove_file(&policy).unwrap();
    std::os::unix::fs::symlink(lab.root.join("key"), &policy).unwrap();
    assert!(config.policy.open().is_err(), "a link");
}

/// An overlay or FUSE mount at a path, or below it, is found, and no other type is taken for
/// one. The mounts themselves are made in the node suite (`e2e/bound.rs`), all but the FUSE one.
#[test]
fn a_mount_another_folder_or_a_program_supplies_is_found_at_or_below() {
    for (kind, found) in [
        ("overlay", true),
        ("fuse", true),
        ("fuse.sshfs", true),
        ("fuseblk", true),
        ("btrfs", false),
        ("tmpfs", false),
        ("fusectl", false),
    ] {
        let info = format!(
            "26 1 0:32 / / rw - ext4 /dev/sda rw\n40 26 0:77 / /a/b rw - {kind} source rw\n"
        );
        let at = |path: &str| {
            super::layered_at_or_below(info.as_bytes(), Path::new(path)).map(|(at, _)| at)
        };
        let expected = found.then(|| PathBuf::from("/a/b"));
        assert_eq!(at("/a"), expected, "{kind}, below");
        assert_eq!(at("/a/b"), expected, "{kind}, at");
        assert_eq!(at("/a/b/c").is_some(), found, "{kind}, on it");
        assert_eq!(at("/a/other"), None, "{kind}, beside");
    }
}

/// A socket folder not made yet lives on its parent's mount: a parent another folder or a program
/// supplies refuses the bot, one mounted beside it does not.
#[test]
fn a_socket_folder_not_made_yet_is_judged_by_the_mount_that_will_hold_it() {
    let lab = Lab::new();
    let exits = lab.root.join("exits");
    std::fs::create_dir_all(exits.join("other")).unwrap();
    let mut bot = lab.bot("a");
    bot["socket_dir"] = json!(exits.join("a"));
    let root = "26 1 0:32 / / rw - ext4 /dev/sda rw\n";
    let on = |point: &Path| {
        let info = format!(
            "{root}40 26 0:77 / {} rw - fuse.sshfs source rw\n",
            point.display()
        );
        let bot = serde_json::from_value(bot.clone()).unwrap();
        super::place(info.as_bytes(), bot, Wall::Jail)
            .map(|_| ())
            .map_err(|refusal| refusal.reason)
    };
    let said = on(&exits).unwrap_err();
    assert!(
        said.contains("its socket folder") && said.contains("fuse.sshfs"),
        "{said}"
    );
    on(&exits.join("other")).expect("a mount beside it");
    assert!(!exits.join("a").exists());
}

/// A project in one of the engine's work trees, by `mountinfo`: no mount on the way to it, at it or
/// in it, and none elsewhere in the base that shows it or a folder above it. One beside it is
/// nothing to it.
#[test]
fn a_mount_in_the_engines_base_that_touches_a_work_tree_is_found() {
    let lab = Lab::new();
    let base = lab.root.join("base");
    let tree = base.join("worktrees/repo/tree");
    for folder in ["worktrees/repo/tree/sub", "worktrees/repo/other", "caches"] {
        std::fs::create_dir_all(base.join(folder)).unwrap();
    }
    std::fs::write(tree.join(".git"), "gitdir: /elsewhere\n").unwrap();
    let place = Place {
        bot: "a".into(),
        role: Role::Project,
        path: tree.clone(),
    };
    let trees = WorkTrees {
        folder: "worktrees",
        depth: 2,
    };
    // A bind mount at `point` of the folder `shown`, on the one disk of the text.
    let judged = |point: &Path, shown: &Path| {
        let info = format!(
            "26 1 0:32 / / rw - ext4 /dev/sda rw\n40 26 0:32 {} {} rw - ext4 /dev/sda rw\n",
            shown.display(),
            point.display()
        );
        super::work_tree(info.as_bytes(), &base, &place, trees)
    };
    let apart = Path::new("/nowhere");
    judged(&base, &base).expect("the base itself mounted");
    judged(&base.join("caches"), apart).expect("a mount beside it");
    judged(&base.join("worktrees/repo/other"), apart).expect("a mount on another tree");
    judged(&lab.root.join("out"), &tree).expect("a mount out of the base");
    for (point, shown) in [
        ("worktrees", apart),
        ("worktrees/repo", apart),
        ("worktrees/repo/tree", apart),
        ("worktrees/repo/tree/sub", apart),
        ("caches", tree.as_path()),
        ("caches", &tree.join("sub")),
        ("caches", &base.join("worktrees")),
    ] {
        let said = judged(&base.join(point), shown).expect_err(point);
        assert!(said.contains("a mount at"), "{point}: {said}");
    }
}

/// A mode that is no text is not one bot's mistake: the whole file does not read.
#[test]
fn a_mode_that_is_not_text_refuses_the_whole_file() {
    let lab = Lab::new();
    for mode in [json!(1), json!(true), json!([CLAUDE_LOGIN])] {
        let mut a = lab.bot("a");
        a["model_credential"] = mode.clone();
        let error = lab.load(&lab.file(vec![a, lab.bot("b")])).unwrap_err();
        assert!(
            error.to_string().contains("is not valid"),
            "{mode}: {error}"
        );
    }
}

/// A program that is a plain file everywhere: `/usr/bin/true` is a link on some systems.
const PROGRAM: &str = "/usr/bin/git";

/// The file of a node with its walls, whose launcher passes here too.
fn walled(lab: &Lab, bots: Vec<Value>) -> Value {
    let mut file = lab.file(bots);
    file["launcher"] = json!(PROGRAM);
    file
}

/// `file` of a node with no wall: nothing of the jail's or the exit's is in it.
fn no_wall(mut file: Value) -> Value {
    file["wall"] = json!("none");
    file["launcher"] = json!(PROGRAM);
    file.as_object_mut().unwrap().remove("upstream");
    for bot in file["bots"].as_array_mut().unwrap() {
        bot["launch"].as_object_mut().unwrap().remove("tools");
        bot["launch"]["provider"] = json!(PROGRAM);
    }
    file
}

/// Only the owner's word for the whole node takes the wall away, and no other word passes for it.
#[test]
fn the_wall_is_there_unless_the_file_says_none() {
    let lab = Lab::new();
    let mut file = walled(&lab, vec![lab.bot("a")]);
    assert_eq!(lab.load(&file).unwrap().wall, Wall::Jail);
    file["wall"] = json!("jail");
    assert_eq!(lab.load(&file).unwrap().wall, Wall::Jail);
    for word in [
        json!("None"),
        json!("off"),
        json!(""),
        json!(false),
        json!(null),
    ] {
        file["wall"] = word.clone();
        assert!(error(lab.load(&file)).contains("is not valid"), "{word}");
    }
    let config = lab.load(&no_wall(lab.file(vec![lab.bot("a")]))).unwrap();
    assert_eq!(config.wall, Wall::None);
    assert!(config.refused.is_empty(), "{:?}", config.refused);
    assert_eq!(config.bots.len(), 1);
}

/// No bot chooses for itself, in either kind of node.
#[test]
fn a_node_is_all_with_a_wall_or_all_without() {
    let lab = Lab::new();
    for at in ["/bots/0", "/bots/0/launch"] {
        let mut file = walled(&lab, vec![lab.bot("a")]);
        file.pointer_mut(at).unwrap()["wall"] = json!("none");
        let refused = match lab.load(&file) {
            Err(e) => e.0,
            Ok(config) => config.refused[0].reason.clone(),
        };
        assert!(refused.contains("unknown field `wall`"), "{at}: {refused}");
    }
    // Without its tools a walled bot does not run, and does not run open either.
    for tools in [None, Some(json!(null))] {
        let mut file = walled(&lab, vec![lab.bot("a")]);
        let launch = file["bots"][0]["launch"].as_object_mut().unwrap();
        launch.remove("tools");
        launch.extend(tools.map(|tools| ("tools".to_owned(), tools)));
        let config = lab.load(&file).unwrap();
        assert!(config.bots.is_empty());
        assert!(config.refused[0].reason.contains("name no tools"));
    }
}

/// What only a wall gives a meaning to is refused, not passed over: the owner may count on it.
#[test]
fn with_no_wall_what_is_the_jails_is_refused() {
    let lab = Lab::new();
    let plain = no_wall(lab.file(vec![lab.bot("a")]));
    let mut upstream = plain.clone();
    upstream["upstream"] = json!({"origin": "http://127.0.0.1:9"});
    assert!(error(lab.load(&upstream)).contains("upstream"));
    for (field, value) in [
        ("tools", json!({})),
        ("inside", json!("/srv/x")),
        ("read_only", json!([])),
        ("protect", json!([])),
        ("path", json!(["/usr/bin"])),
    ] {
        let mut file = plain.clone();
        file["bots"][0]["launch"][field] = value;
        let reason = &lab.load(&file).unwrap().refused[0].reason;
        assert!(
            reason.contains(field) && reason.contains("no wall"),
            "{reason}"
        );
    }
    let mut login = plain.clone();
    login["bots"][0]["model_credential"] = json!(CLAUDE_LOGIN);
    let reason = &lab.load(&login).unwrap().refused[0].reason;
    assert!(reason.contains("model_credential"), "{reason}");
}

/// The owner's own surroundings pass, and nothing that would move the provider's calls, load code in it or
/// carry a key.
#[test]
fn with_no_wall_a_closed_list_of_variables_passes() {
    let lab = Lab::new();
    let load = |name: &str| {
        let mut file = no_wall(lab.file(vec![lab.bot("a")]));
        file["bots"][0]["launch"]["env"] = json!([[name, "x"]]);
        lab.load(&file).unwrap()
    };
    for name in ["PATH", "LANG", "XDG_RUNTIME_DIR", "SSH_AUTH_SOCK"] {
        assert_eq!(load(name).bots.len(), 1, "{name}");
    }
    for name in [
        "HOME",
        "ANTHROPIC_BASE_URL",
        "ANTHROPIC_API_KEY",
        "LD_PRELOAD",
        "NODE_OPTIONS",
        "ENGINE_HOME",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "FOLDBOTS_X",
    ] {
        let config = load(name);
        assert!(config.bots.is_empty(), "{name}");
        assert!(config.refused[0].reason.contains(name), "{name}");
    }
}

/// The settings the service writes for `open` are all that command reads, and none of the jail's.
#[test]
fn with_no_wall_the_service_writes_every_field_of_open() {
    let lab = Lab::new();
    let mut file = no_wall(lab.file(vec![lab.bot("a")]));
    file["bots"][0]["launch"]["label"] = json!("lab");
    let work = lab.root.join("work-account");
    private(&work);
    file["bots"][0]["claude_config_dir"] = json!(work);
    let config = lab.load(&file).unwrap();
    let written = crate::bot::written_open(&config.bots[0]);
    let mut names: Vec<&str> = written
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    names.sort_unstable();
    assert_eq!(names, fields::<launch::open::Settings>());
    assert_eq!(written["env"], json!([["CLAUDE_CONFIG_DIR", work]]));
    // No login was opened: there is none, and the bot runs.
    assert!(config.asks_for_login.is_empty());
}
