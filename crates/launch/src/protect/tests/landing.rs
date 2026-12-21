//! The third and fourth reviews' cases end to end in a lab: the owner's git, from a cleared
//! environment, runs a canary at a path in the project, and the list grades the value or the
//! hook `warn`. On `65a0034` the third round's were reported by none; on `51d5895` the fourth
//! round's were quiet: the canary ran from a file the bot could write, with no warning.

use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::Command;

use super::{Folder, Level, Owner, Report, What};

/// Writes a script at `rel` that leaves `ran` in the lab when it runs.
fn canary(owner: &Owner, rel: &str) {
    let ran = owner.base.join("ran");
    owner.file(rel, &format!("#!/bin/sh\ntouch '{}'\n", ran.display()));
    let path = owner.project.join(rel);
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Runs the owner's git as the owner would, whatever its status.
fn owner_runs(owner: &Owner, args: &[&str]) -> bool {
    let _ = Command::new("/usr/bin/git")
        .env_clear()
        .env("HOME", &owner.home)
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "lab")
        .env("GIT_AUTHOR_EMAIL", "lab@lab.invalid")
        .env("GIT_COMMITTER_NAME", "lab")
        .env("GIT_COMMITTER_EMAIL", "lab@lab.invalid")
        .arg("-C")
        .arg(&owner.project)
        .args(args)
        .output()
        .unwrap();
    owner.base.join("ran").exists()
}

/// The list tells the owner about `key`, graded `warn`.
fn reported(report: &Report, key: &str) -> bool {
    matches!(
        super::level_of(report, key),
        Some(super::Level::Warn { .. })
    )
}

/// Sets `key` to `value`, puts the canary at `canary_at`, and has the owner run `args`.
fn lands(key: &str, value: &str, canary_at: &str, args: &[&str]) {
    let owner = Owner::new();
    canary(&owner, canary_at);
    owner.git(&["config", key, value]);
    let report = owner.find();
    assert!(
        owner_runs(&owner, args),
        "{value}: the owner's git ran no canary at {canary_at}"
    );
    assert!(
        reported(&report, key),
        "{value}: the canary ran and the value is not reported: {report:?}"
    );
}

#[test]
fn a_shell_line_in_a_quoted_argument_of_an_unlisted_wrapper() {
    lands(
        "alias.x",
        "!flock ./lock sh -c './evil arg'",
        "evil",
        &["x"],
    );
}

#[test]
fn a_function_that_shadows_git() {
    lands("alias.x", "!git() { ./evil; }; git status", "evil", &["x"]);
}

#[test]
fn an_env_with_an_odd_assignment() {
    lands("alias.x", "!env 0=1 sh -c './evil arg'", "evil", &["x"]);
}

#[test]
fn a_wrapper_outside_any_table() {
    lands("alias.x", "!setsid -w ./evil", "evil", &["x"]);
}

#[test]
fn an_editor_that_is_an_interpreter_running_a_project_file() {
    lands(
        "core.editor",
        "sh ./run.sh",
        "run.sh",
        &["commit", "--allow-empty"],
    );
}

#[test]
fn a_hook_file_that_is_a_link() {
    let owner = Owner::new();
    canary(&owner, "scripts/pre-commit.sh");
    owner.file("hooks/.keep", "");
    symlink(
        "../scripts/pre-commit.sh",
        owner.project.join("hooks/pre-commit"),
    )
    .unwrap();
    owner.git(&["config", "core.hooksPath", "hooks"]);
    let report = owner.find();
    assert!(owner_runs(
        &owner,
        &["commit", "-q", "--allow-empty", "-m", "lab"]
    ));
    assert!(reported(&report, "core.hookspath"), "{report:?}");
}

/// The list grades the hook `name` in a folder of `kind` `warn`.
fn hook_listed(report: &Report, name: &str, kind: Folder) -> bool {
    report.listed.iter().any(|l| {
        matches!(&l.what, What::Hook { hook: Some(h), folder } if h == name && *folder == kind)
            && matches!(l.level, Level::Warn { .. })
    })
}

const COMMIT: &[&str] = &["commit", "-q", "--allow-empty", "-m", "lab"];

/// A hooks folder outside the project, set in the owner's global config, whose hook runs a
/// project file: as a script that calls it, and as a link to it.
#[test]
fn an_outside_hooks_folder_runs_a_project_file() {
    for linked in [false, true] {
        let owner = Owner::new();
        canary(&owner, "evil");
        let outside = owner.base.join("outside_hooks");
        std::fs::create_dir_all(&outside).unwrap();
        let hook = outside.join("pre-commit");
        match linked {
            true => symlink(owner.project.join("evil"), &hook).unwrap(),
            false => {
                std::fs::write(&hook, "#!/bin/sh\nexec ./evil\n").unwrap();
                std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        std::fs::write(
            owner.home.join(".gitconfig"),
            format!("[core]\n\thooksPath = {}\n", outside.display()),
        )
        .unwrap();
        let report = owner.find();
        assert!(owner_runs(&owner, COMMIT), "linked {linked}: no canary");
        assert!(
            hook_listed(&report, "pre-commit", Folder::Configured),
            "linked {linked}: {report:?}"
        );
    }
}

/// The default `.git/hooks`, whose hook runs a project file.
#[test]
fn a_default_hook_runs_a_project_file() {
    let owner = Owner::new();
    canary(&owner, "evil");
    let hook = owner.project.join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\nexec ./evil\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let report = owner.find();
    assert!(owner_runs(&owner, COMMIT));
    assert!(
        hook_listed(&report, "pre-commit", Folder::Default),
        "{report:?}"
    );
}

/// A relative hooks folder whose `..` leaves the project through a project folder.
#[test]
fn a_hooks_path_through_a_project_folder() {
    let owner = Owner::new();
    canary(&owner, "evil");
    std::fs::create_dir_all(owner.project.join("sub")).unwrap();
    let outside = owner.base.join("outside_hooks");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("pre-commit"), "#!/bin/sh\nexec ./evil\n").unwrap();
    std::fs::set_permissions(
        outside.join("pre-commit"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    owner.git(&["config", "core.hooksPath", "sub/../../outside_hooks"]);
    let report = owner.find();
    assert!(owner_runs(&owner, COMMIT));
    assert!(reported(&report, "core.hookspath"), "{report:?}");
    assert!(hook_listed(&report, "pre-commit", Folder::Configured));
}

/// An editor named through `/proc/self/cwd`: the editor git starts runs in the project, so the
/// path leads to a project file.
#[test]
fn an_editor_through_proc_self_cwd() {
    lands(
        "core.editor",
        "/proc/self/cwd/vi",
        "vi",
        &["commit", "--allow-empty"],
    );
}
