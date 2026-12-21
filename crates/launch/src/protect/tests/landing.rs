//! The third review's cases end to end in a lab: the owner's git, from a cleared environment,
//! runs a canary at a path in the project, and the report lists the value. On the earlier code
//! (`65a0034`) the reader called each value followed and listed none: the canary ran from a
//! file the bot could write, with no warning.

use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::Command;

use super::{Owner, Report};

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

/// The report tells the owner about `key`.
fn reported(report: &Report, key: &str) -> bool {
    report.reported.iter().any(|r| r.key == key)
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
