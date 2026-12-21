//! Paths the config reaches through links: a hook file that is a link, names that are not
//! UTF-8, and a hook that is no regular file.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;

use super::{Owner, protected_paths, reported_keys};

fn bytes(name: &[u8]) -> &OsStr {
    OsStr::from_bytes(name)
}

/// A hook file that links out of the hooks folder protects the link and its target: the bot
/// would otherwise rewrite `scripts/pre-commit.sh`, which a commit runs.
#[test]
fn a_hook_file_that_is_a_link_protects_its_target() {
    let owner = Owner::new();
    owner.file("scripts/pre-commit.sh", "#!/bin/sh\n./scripts/check\n");
    owner.file("hooks/.keep", "");
    symlink(
        "../scripts/pre-commit.sh",
        owner.project.join("hooks/pre-commit"),
    )
    .unwrap();
    owner.git(&["config", "core.hooksPath", "hooks"]);
    let report = owner.find();
    assert_eq!(
        protected_paths(&report),
        [
            "hooks",
            "hooks/pre-commit",
            "scripts/check",
            "scripts/pre-commit.sh"
        ]
    );
    assert_eq!(reported_keys(&report), ["core.hookspath"]);
}

/// A link whose name is not UTF-8 is never dropped: the folder that holds it is protected, and
/// the value is reported, since the filter takes UTF-8 paths only.
#[test]
fn a_link_named_in_bytes_that_are_not_utf8_protects_its_folder() {
    let owner = Owner::new();
    std::fs::create_dir_all(owner.project.join("real-hooks")).unwrap();
    std::fs::create_dir_all(owner.project.join("sub")).unwrap();
    symlink(
        "../real-hooks",
        owner.project.join("sub").join(bytes(b"\xff")),
    )
    .unwrap();
    symlink(bytes(b"sub/\xff"), owner.project.join("hooks")).unwrap();
    owner.git(&["config", "core.hooksPath", "hooks"]);
    let report = owner.find();
    assert_eq!(protected_paths(&report), ["hooks", "real-hooks", "sub"]);
    assert_eq!(reported_keys(&report), ["core.hookspath"]);
}

/// A link whose target is not UTF-8 never ends outside: here the target sits at the project
/// root, which cannot be protected, so the value is reported and the link protected.
#[test]
fn a_link_target_that_is_not_utf8_is_reported() {
    let owner = Owner::new();
    symlink(bytes(b"\xffdir/run"), owner.project.join("tool")).unwrap();
    owner.config("[filter \"x\"]\n\tclean = ./tool %f\n");
    let report = owner.find();
    assert_eq!(protected_paths(&report), ["%f", "tool"]);
    assert_eq!(reported_keys(&report), ["filter.x.clean"]);
}

/// A hook longer than the launcher reads is not read in part; one line shorter, it is read. The
/// folder is reported either way.
#[test]
fn a_hook_past_the_reading_limit_is_not_read() {
    let owner = Owner::new();
    let padding = format!("#{}\n", "x".repeat(1 << 20));
    owner.file("hooks/pre-commit", &format!("{padding}./x\n"));
    owner.file("hooks/pre-push", "./y\n");
    owner.git(&["config", "core.hooksPath", "hooks"]);
    let report = owner.find();
    assert_eq!(
        protected_paths(&report),
        ["hooks", "hooks/pre-commit", "hooks/pre-push", "y"]
    );
    assert_eq!(reported_keys(&report), ["core.hookspath"]);
}

/// A hook that is a FIFO is not read, and reading it does not wait for a writer.
#[test]
fn a_hook_that_is_no_regular_file_is_skipped_without_blocking() {
    let owner = Owner::new();
    std::fs::create_dir_all(owner.project.join("hooks")).unwrap();
    let fifo = owner.project.join("hooks/pre-commit");
    let made = std::process::Command::new("/usr/bin/mkfifo")
        .env_clear()
        .arg(&fifo)
        .status()
        .unwrap();
    assert!(made.success());
    owner.git(&["config", "core.hooksPath", "hooks"]);
    let (done, wait) = std::sync::mpsc::channel();
    let finder = std::thread::spawn(move || {
        let report = owner.find();
        done.send(()).unwrap();
        (owner, report)
    });
    if wait
        .recv_timeout(std::time::Duration::from_secs(20))
        .is_err()
    {
        // Unblock the reader so the test ends, then fail.
        let _ = std::fs::OpenOptions::new().write(true).open(&fifo);
        panic!("reading a FIFO hook blocked");
    }
    let (_owner, report) = finder.join().unwrap();
    assert_eq!(protected_paths(&report), ["hooks", "hooks/pre-commit"]);
    assert_eq!(reported_keys(&report), ["core.hookspath"]);
}

/// An absolute path that ends outside the project but passes through a link inside it is
/// reported: what it reaches is only as fixed as that link.
#[test]
fn a_path_through_a_link_in_the_project_is_reported() {
    let owner = Owner::new();
    std::fs::create_dir_all(owner.home.join("hooks")).unwrap();
    symlink(&owner.home, owner.project.join("out")).unwrap();
    let through = owner.project.join("out/hooks");
    owner.git(&["config", "core.hooksPath", through.to_str().unwrap()]);
    let report = owner.find();
    assert_eq!(reported_keys(&report), ["core.hookspath"]);
    assert_eq!(protected_paths(&report), ["out"]);
}

/// A hook that sources a file reads that file too, one file deep, for what it runs.
#[test]
fn a_file_a_hook_sources_is_read_for_what_it_runs() {
    let owner = Owner::new();
    owner.file("hooks/pre-commit", "#!/bin/sh\n. ./lib/common.sh\n");
    owner.file("lib/common.sh", "./tools/deep-check\n");
    owner.git(&["config", "core.hooksPath", "hooks"]);
    let report = owner.find();
    let protected = protected_paths(&report);
    // `tools` does not exist: the folder that would hold the file is protected.
    assert!(protected.iter().any(|p| p == "tools"), "{protected:?}");
}
