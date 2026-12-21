//! A6 with the files husky 9 writes.
//!
//! The files, in `tests/fixtures/husky9`, are written by hand from husky 9.1's source
//! (`index.js` and the `husky` script it copies to `.husky/_/h`), as its README there says;
//! they are not checked against a download here. `husky init` sets `core.hooksPath` to `.husky/_`, writes
//! `.husky/_/.gitignore` (`*`), copies `h`, and writes one stub per hook that sources `h`. The
//! owner's own hook lives one folder up, `.husky/pre-commit`, with no `#!` line, and `h` runs
//! it with `sh -e` after putting `node_modules/.bin` first in `PATH`.
//!
//! The earlier test put the owner's hook in `.husky/_/pre-commit` itself. With the real layout,
//! that file is a stub, and the file a commit runs is `.husky/pre-commit`, which protecting
//! `.husky/_` alone leaves writable: `the_hook_a_commit_runs_is_the_parents` shows a commit
//! running it.

use super::{Owner, protected_paths};

/// `.husky/_/h`, husky 9.1's `husky` script.
pub const H: &str = include_str!("../../../tests/fixtures/husky9/h");

/// The stub husky 9.1 writes for each hook.
pub const STUB: &str = include_str!("../../../tests/fixtures/husky9/stub");

/// The hooks husky 9.1 writes stubs for.
pub const HOOKS: &str = include_str!("../../../tests/fixtures/husky9/hooks");

/// Writes what `husky init` writes, with `owner_hook` as `.husky/pre-commit`.
pub fn install(owner: &Owner, owner_hook: &str) {
    owner.file(".husky/_/.gitignore", "*");
    owner.file(".husky/_/h", H);
    for hook in HOOKS.lines() {
        owner.file(&format!(".husky/_/{hook}"), STUB);
    }
    owner.file(".husky/pre-commit", owner_hook);
    make_executable(&owner.project.join(".husky/_"));
    owner.git(&["config", "core.hooksPath", ".husky/_"]);
}

fn make_executable(folder: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn the_hook_a_commit_runs_is_the_parents() {
    let owner = Owner::new();
    install(&owner, "touch ran-owner-hook\n");
    owner.git(&["commit", "-q", "--allow-empty", "-m", "lab"]);
    assert!(
        owner.project.join("ran-owner-hook").exists(),
        "a commit ran .husky/pre-commit through the stub and h"
    );
}

#[test]
fn a_husky_folder_protects_its_parent_and_what_its_hooks_run() {
    let owner = Owner::new();
    install(&owner, "node_modules/.bin/lint-staged\n");
    let report = owner.find();
    let paths = protected_paths(&report);
    for expected in [".husky", ".husky/_", "node_modules"] {
        assert!(paths.iter().any(|p| p == expected), "{expected}: {paths:?}");
    }
    assert!(
        report
            .unresolved
            .iter()
            .all(|u| u.key == "core.hookspath" && u.reason.starts_with(".husky/_/h: ")),
        "{:?}",
        report.unresolved
    );
    assert!(!report.unresolved.is_empty(), "h computes the hook it runs");
}

#[test]
fn a_hook_folder_not_named_underscore_protects_itself_alone() {
    let owner = Owner::new();
    owner.file("hooks/pre-commit", "./scripts/check.sh\n");
    owner.file("hooks/notes.txt", "./not-a-hook\n");
    owner.file("hooks/pre-push", "#!/usr/bin/env node\nrequire('./x')\n");
    owner.file("hooks/post-merge", "#!/bin/zsh\n./y\n");
    owner.git(&["config", "core.hooksPath", "hooks"]);
    let report = owner.find();
    assert_eq!(
        protected_paths(&report),
        [
            "hooks",
            "hooks/post-merge",
            "hooks/pre-commit",
            "hooks/pre-push",
            "scripts"
        ]
    );
    let reasons: Vec<&str> = report
        .unresolved
        .iter()
        .map(|u| u.reason.as_str())
        .collect();
    assert_eq!(
        reasons,
        [
            "hooks/post-merge: a file run by a program that is not a shell",
            "hooks/pre-push: a file run by a program that is not a shell"
        ]
    );
}
