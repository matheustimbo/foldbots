//! Six of the review's cases end to end in a lab: the owner's git, from a cleared environment,
//! runs a canary at a path in the project, and the report either protects that path (or a
//! folder above it) or lists the value as unresolved. On the earlier code each report did
//! neither: the canary ran from a file the bot could write, with no warning.

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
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

/// The report keeps the bot from `rel`, or warns.
fn covered(report: &Report, key: &str, rel: &str) -> bool {
    let protected = report.protected.iter().any(|p| {
        Path::new(rel).starts_with(&p.path)
            && matches!(&p.why, super::Why::Config { key: k, .. } if k == key)
    });
    protected || report.unresolved.iter().any(|u| u.key == key)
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
        covered(&report, key, canary_at),
        "{value}: {canary_at} is writable and nothing is unresolved: {report:?}"
    );
}

#[test]
fn an_editor_run_through_sh_c() {
    lands(
        "core.editor",
        r#"/bin/sh -c "./tool --x""#,
        "tool",
        &["commit", "--allow-empty"],
    );
}

#[test]
fn a_search_path_set_by_env() {
    lands(
        "alias.x",
        "!env PATH=./bin:/usr/bin evil",
        "bin/evil",
        &["x"],
    );
}

#[test]
fn a_search_path_exported_in_quotes() {
    lands(
        "alias.x",
        "!export 'PATH=./bin:/usr/bin'; evil",
        "bin/evil",
        &["x"],
    );
}

#[test]
fn an_ansi_c_quoted_program() {
    lands("alias.x", r"!$'\x2e/tool'", "tool", &["x"]);
}

#[test]
fn a_monitor_set_by_a_nested_git_c() {
    lands(
        "alias.x",
        "!/usr/bin/git -c 'core.fsmonitor=./evil arg' status",
        "evil",
        &["x"],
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
    assert!(
        covered(&report, "core.hookspath", "scripts/pre-commit.sh"),
        "{report:?}"
    );
}
