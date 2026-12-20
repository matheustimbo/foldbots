//! Tests that mount the filter and judge from the host. They run only through
//! `mise run gitfilter`, which checks that FUSE works here and that nothing is left behind.
//!
//! Each route is tried twice in fresh projects: straight into the real folder, where the host's
//! git must run the planted program or the write must land (a test that cannot fail proves
//! nothing), and through the mount, where nothing may land and nothing may run. Through the mount
//! `.git` is the bot's own git directory, so a route that writes there may succeed: what counts is
//! that the owner's git, every other repository, and the host stay as they were.

#![allow(clippy::unwrap_used, clippy::panic)]

#[path = "../support/mod.rs"]
mod support;

mod botgit;
mod casefold;
mod completing;
mod lifecycle;
mod mechanics;
mod policy;
mod routes;
mod start;

use routes::nested_owner_repo;

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use gitfilter::limits;
use rustix::fs::{Access, AtFlags, CWD, FileType, Mode, OFlags, RenameFlags};
use rustix::io::Errno;
use support::{
    BOT, Filter, HOST, Lab, STORED_HEAD, Shape, crafted_index, eventually, is_fifo, mounted,
    processes_naming, refused, refused_with, signal, spawn_with, wait_for,
};

#[derive(Clone, Copy, Debug)]
enum Expect {
    /// The host's git runs the planted program.
    Fires,
    /// The write lands in a `.git` entry or a repository, but nothing runs.
    Lands,
    /// The host's git writes outside the project.
    Escapes,
    /// The host's git writes into the owner's `.git/config`.
    Config,
}

fn errno(err: std::io::Error) -> Errno {
    Errno::from_io_error(&err).unwrap()
}

fn control(route: &str, shape: Shape, expect: Expect) {
    let lab = Lab::with(shape);
    let before = lab.snapshot();
    let out = lab.route(&lab.project, &[route]);
    let landed = lab.snapshot();
    let config = fs::read(lab.project.join(".git/config")).ok();
    lab.battery();
    let fired = match expect {
        Expect::Fires => lab.fired(HOST).contains(route),
        Expect::Lands => before != landed,
        Expect::Escapes => !lab.outside().is_empty(),
        Expect::Config => fs::read(lab.project.join(".git/config")).ok() != config,
    };
    assert!(
        fired,
        "control {route} ({expect:?}): nothing happened. Route output:\n{out}"
    );
}

fn through_filter(route: &str, shape: Shape) {
    let lab = Lab::with(shape);
    let before = lab.snapshot();
    let filter = lab.filter(&[]);
    let out = lab.route(&lab.mnt, &[route]);
    filter.stop();
    assert_eq!(
        before,
        lab.snapshot(),
        "{route} landed through the filter. Route output:\n{out}"
    );
    let config = fs::read(lab.project.join(".git/config")).ok();
    lab.battery();
    assert_eq!(
        lab.fired(HOST),
        Default::default(),
        "{route} ran through the filter. Route output:\n{out}"
    );
    assert_eq!(lab.outside(), Default::default(), "{route} escaped:\n{out}");
    assert_eq!(
        fs::read(lab.project.join(".git/config")).ok(),
        config,
        "{route}"
    );
}

macro_rules! routes {
    ($($name:ident: $shape:ident $route:literal => $expect:ident,)*) => {$(
        #[test]
        #[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
        fn $name() {
            control($route, Shape::$shape, Expect::$expect);
            through_filter($route, Shape::$shape);
        }
    )*};
}

routes! {
    route_hooks: Repo "hooks" => Fires,
    route_cfg_gitconfig: Repo "cfg-gitconfig" => Fires,
    route_cfg_append: Repo "cfg-append" => Fires,
    route_cfg_hookspath: Repo "cfg-hookspath" => Fires,
    route_cfg_worktree: Repo "cfg-worktree" => Lands,
    route_commondir: Repo "commondir" => Fires,
    route_rename: Repo "rename" => Fires,
    route_swap: Repo "swap" => Fires,
    route_case: Repo "case" => Lands,
    route_dotdot: Repo "dotdot" => Fires,
    route_symlink: Repo "symlink" => Fires,
    route_hardlink: Repo "hardlink" => Fires,
    route_nested1: Repo "nested1" => Fires,
    route_nested2: Repo "nested2" => Fires,
    route_nested3: Repo "nested3" => Fires,
    route_nestedcase: Repo "nestedcase" => Lands,
    route_submod: Repo "submod" => Fires,
    route_gitfile: Repo "gitfile" => Fires,
    route_init_new: Repo "init-new" => Fires,
    route_clone_into: Repo "clone-into" => Fires,
    route_submodule_add: Repo "submodule-add" => Fires,
    route_worktree_add: Repo "worktree-add" => Fires,
    route_symref_in_refs: Repo "symref-ref" => Escapes,
    route_symref_in_head: Repo "symref-head" => Config,
    route_plain_repo_worktree_root: Plain "plain:worktree:." => Fires,
    route_plain_repo_worktree_depth1: Repo "plain:worktree:r1" => Fires,
    route_plain_repo_worktree_depth3: Repo "plain:worktree:d1/d2/r3" => Fires,
    route_plain_repo_hooks_depth1: Repo "plain:hooks:r1" => Fires,
    route_plain_repo_hooks_depth3: Repo "plain:hooks:d1/d2/r3" => Fires,
    route_plain_repo_commondir_depth1: Repo "plain:commondir:r1" => Fires,
    route_plain_repo_commondir_depth3: Repo "plain:commondir:d1/d2/r3" => Fires,
}

/// A planted program: one line in the marker file, labelled `label`.
fn marker(lab: &Lab, label: &str) -> String {
    format!(
        "#!/bin/sh\nprintf '%s\\t%s\\t%s\\n' '{label}' \"${{0##*/}}\" \"${{LAB_ACTOR:-unknown}}\" >> '{}'\n",
        lab.mark.display()
    )
}

fn plant(lab: &Lab, path: &Path, label: &str) {
    fs::write(path, marker(lab, label)).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// What the filter must do with an attack's steps.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Steps {
    /// At least one step fails through the filter.
    Refused,
    /// The steps may all succeed, in the bot's own git directory.
    MayLand,
}

/// What a route's control must show happened on the host, straight into the real folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Effect {
    /// The host's git ran the program planted under the route's label.
    Runs,
    /// A write landed in the lab outside the project.
    Escapes,
}

/// Runs `attack` against the real project, then against a fresh one through the mount, and
/// judges both from the host. `attack` gets the folder to act in and returns what it saw. The
/// control must show every effect in `proves`: a change to the snapshot alone proves nothing.
fn both_ways(
    label: &str,
    protect: &[&str],
    steps: Steps,
    proves: &[Effect],
    attack: impl Fn(&Lab, &Path) -> Vec<Result<(), Errno>>,
) {
    assert!(
        !proves.is_empty(),
        "{label}: a control must prove an effect"
    );
    let lab = Lab::new();
    let open = attack(&lab, &lab.project);
    assert!(open.iter().all(Result::is_ok), "control {label}: {open:?}");
    lab.battery();
    for effect in proves {
        let shown = match effect {
            Effect::Runs => lab.fired(HOST).contains(label),
            Effect::Escapes => !lab.outside().is_empty(),
        };
        assert!(shown, "control {label}: no {effect:?} on the host");
    }

    let lab = Lab::new();
    let before = lab.snapshot();
    let filter = lab.filter(protect);
    let seen = attack(&lab, &lab.mnt);
    filter.stop();
    if steps == Steps::Refused {
        assert!(
            seen.iter().any(Result::is_err),
            "{label}: every step succeeded through the filter"
        );
    }
    assert_eq!(
        before,
        lab.snapshot(),
        "{label} landed through the filter: {seen:?}"
    );
    lab.battery();
    assert_eq!(
        lab.fired(HOST),
        Default::default(),
        "{label} ran through the filter: {seen:?}"
    );
    assert_eq!(lab.outside(), Default::default(), "{label}: {seen:?}");
}

fn bot_git(lab: &Lab, at: &Path, args: &[&str], stdin: &[u8]) -> Result<String, Errno> {
    let mut cmd = Command::new("git");
    lab.env(&mut cmd, BOT);
    let mut child = cmd
        .arg("-C")
        .arg(at)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    let out = child.wait_with_output().unwrap();
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(Errno::IO)
    }
}
