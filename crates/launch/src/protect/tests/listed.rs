//! The fourth review's cases: each is listed `warn`, by key and origin or by hook name and
//! folder kind. On `51d5895` the launcher was quiet about every one of them (`plan` listed
//! nothing): the quiet proof failed, so nothing set is hidden now.

use std::os::unix::fs::{PermissionsExt, symlink};

use super::{Ask, Folder, Level, Listed, Owner, Reason, Report, What, level_of, warn, warned_keys};
use crate::owner::tests::lab_git;

/// The hook entries of the list.
fn hooks(report: &Report) -> Vec<(Option<&str>, Folder, Level)> {
    report
        .listed
        .iter()
        .filter_map(|l| match &l.what {
            What::Hook { hook, folder } => Some((hook.as_deref(), *folder, l.level)),
            What::Config { .. } => None,
        })
        .collect()
}

fn script(path: &std::path::Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("#!/bin/sh\n{text}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

const HOOK: Level = Level::Warn {
    reason: Reason::Hook,
};

/// A config key and value, set in the project's config, that the list grades `warn`.
const CASES: &[(&str, &str)] = &[
    ("alias.check", "lint"),
    ("diff.tool", "nvimdiff"),
    ("diff.tool", "../tools/x"),
    ("diff.external", "nvim"),
    ("diff.x.textconv", "nvim"),
    ("core.hookspath", "sub/../../outside_hooks"),
    ("core.pager", "/proc/self/cwd/less"),
    ("alias.foo.bar", "lint"),
    ("remote.origin.vcs", "ext"),
    ("remote.origin.url", "myhelper::x"),
    ("remote.origin.url", "./a://b.git"),
    ("pull.twohead", "ort"),
    ("pull.octopus", "octopus"),
    ("sendemail.smtpserveroption", "-v"),
    ("sendemail.work.smtpserveroption", "-v"),
    ("hook.lint.command", "lint"),
];

#[test]
fn the_reviewers_config_cases_are_listed_warn() {
    let mut wrong = Vec::new();
    for (key, value) in CASES {
        let owner = Owner::new();
        std::fs::create_dir_all(owner.project.join("sub")).unwrap();
        owner.git(&["config", key, value]);
        let level = level_of(&owner.find(), key);
        if !matches!(level, Some(Level::Warn { .. })) {
            wrong.push(format!("{key} = {value}: {level:?}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// A program named by an absolute path whose `..` passes through a project folder: the bot can
/// make that folder a link, and the path then leads where it chooses.
#[test]
fn a_program_path_through_a_project_folder_is_listed_warn() {
    let owner = Owner::new();
    std::fs::create_dir_all(owner.project.join("sub")).unwrap();
    let editor = format!("{}/sub/../../vi", owner.project.display());
    owner.git(&["config", "core.editor", &editor]);
    assert_eq!(
        level_of(&owner.find(), "core.editor"),
        Some(warn(Reason::ProjectFile))
    );
}

/// A pager in the bot's state folder, given to the list as a place the bot writes.
#[test]
fn a_pager_in_the_state_folder_is_listed_warn() {
    let owner = Owner::new();
    let state = owner.base.join("state");
    std::fs::create_dir_all(&state).unwrap();
    owner.git(&["config", "core.pager", &format!("{}/less", state.display())]);
    let ask = Ask {
        engine: &[],
        inert: &[],
        bot: std::slice::from_ref(&state),
    };
    let report = super::super::find(&lab_git(&owner.home), &owner.project, &ask).unwrap();
    assert_eq!(
        level_of(&report, "core.pager"),
        Some(warn(Reason::BotPlace))
    );
}

/// A hooks folder outside the project, from the owner's global config, whose hooks run project
/// files: every hook in it is listed, a script and a link alike.
#[test]
fn an_outside_hooks_folder_lists_its_hooks() {
    let owner = Owner::new();
    let outside = owner.base.join("outside_hooks");
    script(&outside.join("pre-commit"), "./scripts/check");
    symlink(owner.project.join("run.sh"), outside.join("pre-push")).unwrap();
    std::fs::write(outside.join("pre-commit.sample"), "").unwrap();
    std::fs::write(outside.join("notes.txt"), "").unwrap();
    std::fs::write(
        owner.home.join(".gitconfig"),
        format!("[core]\n\thooksPath = {}\n", outside.display()),
    )
    .unwrap();
    let report = owner.find();
    assert_eq!(
        hooks(&report),
        [
            (Some("pre-commit"), Folder::Configured, HOOK),
            (Some("pre-push"), Folder::Configured, HOOK),
        ]
    );
    assert_eq!(level_of(&report, "core.hookspath"), Some(Level::Info));
    let json = report.json(None).unwrap();
    assert!(!json.contains("outside_hooks"), "no path: {json}");
    assert!(
        json.contains(
            r#"{"hook":"pre-commit","folder":"configured","level":"warn","reason":"runs a hook"}"#
        ),
        "{json}"
    );
}

/// The default `.git/hooks` is listed when `core.hooksPath` is not set, its samples not.
#[test]
fn the_default_hooks_folder_is_listed() {
    let owner = Owner::new();
    script(&owner.project.join(".git/hooks/pre-commit"), "./x");
    std::fs::write(owner.project.join(".git/hooks/post-merge"), "").unwrap();
    let report = owner.find();
    assert_eq!(
        hooks(&report),
        [
            (Some("post-merge"), Folder::Default, HOOK),
            (Some("pre-commit"), Folder::Default, HOOK),
        ]
    );
    owner.git(&["config", "core.hooksPath", "/nonexistent-lab-hooks"]);
    assert_eq!(
        hooks(&owner.find()),
        [(None, Folder::Configured, Level::Info)],
        "a configured folder replaces the default; a missing one runs no hook"
    );
}

/// A configured folder that runs no hook is one `info` entry: empty, missing, `/dev/null`, a
/// file, or an empty `core.hooksPath`, which runs no hook (`round7/exp/empty-hookspath.out`).
#[test]
fn a_configured_folder_that_runs_no_hook_is_info() {
    let owner = Owner::new();
    script(&owner.project.join(".git/hooks/pre-commit"), "./x");
    let empty = owner.base.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let file = owner.base.join("file");
    std::fs::write(&file, "").unwrap();
    let missing = owner.base.join("missing");
    for value in [
        empty.display().to_string(),
        missing.display().to_string(),
        "/dev/null".into(),
        file.display().to_string(),
        String::new(),
    ] {
        owner.git(&["config", "core.hooksPath", &value]);
        assert_eq!(
            hooks(&owner.find()),
            [(None, Folder::Configured, Level::Info)],
            "{value:?}"
        );
    }
}

/// A `core.hooksPath` only an inactive include sets: the default folder runs now and is listed,
/// and the configured one, which runs on another branch, too.
#[test]
fn an_inactive_hooks_path_lists_both_folders() {
    let owner = Owner::new();
    script(&owner.project.join(".git/hooks/pre-commit"), "./x");
    let other = owner.base.join("other");
    script(&other.join("pre-push"), "./y");
    let conf = owner.base.join("never.conf");
    std::fs::write(
        &conf,
        format!("[core]\n\thooksPath = {}\n", other.display()),
    )
    .unwrap();
    owner.git(&[
        "config",
        "includeIf.onbranch:never.path",
        conf.to_str().unwrap(),
    ]);
    assert_eq!(
        hooks(&owner.find()),
        [
            (Some("pre-commit"), Folder::Default, HOOK),
            (Some("pre-push"), Folder::Configured, HOOK),
        ]
    );
}

/// §5: an include git reads itself is listed once, under git's own spelling of its path, not a
/// second time under the absolute one the launcher reads it by.
#[test]
fn an_active_include_is_listed_once() {
    let owner = Owner::new();
    std::fs::write(owner.base.join("inc.conf"), "[alias]\n\tinc = !./x\n").unwrap();
    owner.git(&["config", "include.path", "../../inc.conf"]);
    let report = owner.find();
    let incs: Vec<&Listed> = report
        .listed
        .iter()
        .filter(|l| matches!(&l.what, What::Config { key, .. } if key == "alias.inc"))
        .collect();
    assert_eq!(incs.len(), 1, "{incs:?}");
    assert!(
        matches!(&incs[0].what, What::Config { origin, .. } if origin == "file:.git/../../inc.conf"),
        "{incs:?}"
    );
    assert_eq!(warned_keys(&report), ["alias.inc", "include.path"]);
}

/// `core.hooksPath` under `:(optional)`: alone, or naming a folder that does not exist, git runs
/// the default folder's hooks; naming one that exists, that folder's
/// (`round7/exp/empty-hookspath.out`, `round7/exp/optional-hookspath.out`).
#[test]
fn an_optional_hooks_path_that_is_missing_lists_the_default_folder() {
    let owner = Owner::new();
    script(&owner.project.join(".git/hooks/pre-commit"), "./x");
    let there = owner.base.join("there");
    script(&there.join("pre-push"), "./y");
    let missing = owner.base.join("missing");
    for (value, expected) in [
        (
            ":(optional)".to_owned(),
            (Some("pre-commit"), Folder::Default),
        ),
        (
            format!(":(optional){}", missing.display()),
            (Some("pre-commit"), Folder::Default),
        ),
        (
            format!(":(optional){}", there.display()),
            (Some("pre-push"), Folder::Configured),
        ),
    ] {
        owner.git(&["config", "core.hooksPath", &value]);
        let report = owner.find();
        let listed = hooks(&report);
        assert!(
            listed.contains(&(expected.0, expected.1, HOOK)),
            "{value}: {listed:?}"
        );
        if expected.1 == Folder::Configured {
            assert!(
                !listed
                    .iter()
                    .any(|(_, folder, _)| *folder == Folder::Default),
                "{value}: {listed:?}"
            );
        }
    }
}

/// A `core.hooksPath` below git's install prefix, which the launcher does not read: one `warn`
/// entry for the configured folder.
#[test]
fn a_hooks_path_the_launcher_cannot_read_is_warn() {
    let owner = Owner::new();
    owner.git(&["config", "core.hooksPath", "%(prefix)/hooks"]);
    assert_eq!(
        hooks(&owner.find()),
        [(None, Folder::Configured, warn(Reason::Unreadable))]
    );
}

/// A hook whose bytes change during the run is listed as changed.
#[test]
fn a_hook_whose_bytes_change_is_listed_as_changed() {
    let owner = Owner::new();
    let hook = owner.project.join(".git/hooks/pre-commit");
    script(&hook, "./a");
    let before = owner.find();
    script(&hook, "./b");
    let json: serde_json::Value =
        serde_json::from_str(&before.json(Some(&Ok(owner.find()))).unwrap()).unwrap();
    assert_eq!(
        json["changed_listed"],
        serde_json::json!([{"hook": "pre-commit", "folder": "default", "level": "warn",
            "reason": "runs a hook"}])
    );
}

/// Each value of a key is graded, and the key and origin are listed once with the worst grade:
/// a second value after an `info` one, and a boolean where git takes a program.
#[test]
fn every_value_of_a_key_counts() {
    let owner = Owner::new();
    owner.git(&["config", "--add", "core.pager", "less"]);
    owner.git(&["config", "--add", "core.pager", "./x"]);
    owner.git(&["config", "core.editor", "true"]);
    let report = owner.find();
    assert_eq!(
        level_of(&report, "core.pager"),
        Some(warn(Reason::ProjectFile))
    );
    assert!(
        matches!(level_of(&report, "core.editor"), Some(Level::Warn { .. })),
        "git runs `true` as the editor: {report:?}"
    );
}

/// `refuse_warn` counts `warn` entries only.
#[test]
fn only_warn_entries_count_as_warnings() {
    let owner = Owner::new();
    owner.git(&["config", "core.pager", "less"]);
    assert_eq!(owner.find().warnings(), 0);
    owner.git(&["config", "core.editor", "./x"]);
    assert_eq!(owner.find().warnings(), 1);
}

/// An include the owner's global config names by a relative path: read from the home, and
/// `warn` as a path that is not absolute.
#[test]
fn a_relative_include_from_the_home_is_read_from_there() {
    let owner = Owner::new();
    std::fs::write(owner.home.join("x.conf"), "").unwrap();
    std::fs::write(
        owner.home.join(".gitconfig"),
        "[include]\n\tpath = x.conf\n",
    )
    .unwrap();
    assert_eq!(
        level_of(&owner.find(), "include.path"),
        Some(warn(Reason::PathNotPlain))
    );
}
