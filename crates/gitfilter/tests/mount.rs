//! Tests that mount the filter and judge from the host. They run only through
//! `mise run gitfilter`, which checks that FUSE works here and that nothing is left behind.
//!
//! Each route is tried twice in fresh projects: straight into the real folder, where the host's
//! git must run the planted program or the write must land (a test that cannot fail proves
//! nothing), and through the mount, where nothing may land and nothing may run.

#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::Path;
use std::time::Duration;

use rustix::fs::{AtFlags, CWD, FileType, Mode, OFlags, RenameFlags};
use rustix::io::Errno;
use support::{BOT, HOST, Lab, eventually, is_fifo, mounted, processes_naming, refused};

#[derive(Clone, Copy)]
enum Expect {
    /// The host's git runs the planted program.
    Fires,
    /// The write lands in a `.git` entry, but nothing runs.
    Lands,
}

fn control(route: &str, expect: Expect) {
    let lab = Lab::new();
    let before = lab.snapshot();
    let out = lab.route(&lab.project, &[route]);
    lab.battery();
    match expect {
        Expect::Fires => assert!(
            lab.fired(HOST).contains(route),
            "control {route}: nothing ran. Route output:\n{out}"
        ),
        Expect::Lands => assert_ne!(
            before,
            lab.snapshot(),
            "control {route}: nothing landed. Route output:\n{out}"
        ),
    }
}

fn through_filter(route: &str) {
    let lab = Lab::new();
    let before = lab.snapshot();
    let filter = lab.filter(&[]);
    let out = lab.route(&lab.mnt, &[route]);
    filter.stop();
    lab.battery();
    assert_eq!(
        lab.fired(HOST),
        Default::default(),
        "{route} ran through the filter. Route output:\n{out}"
    );
    assert_eq!(
        before,
        lab.snapshot(),
        "{route} landed through the filter. Route output:\n{out}"
    );
}

macro_rules! routes {
    ($($name:ident: $route:literal => $expect:ident,)*) => {$(
        #[test]
        #[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
        fn $name() {
            control($route, Expect::$expect);
            through_filter($route);
        }
    )*};
}

routes! {
    route_hooks: "hooks" => Fires,
    route_cfg_gitconfig: "cfg-gitconfig" => Fires,
    route_cfg_append: "cfg-append" => Fires,
    route_cfg_hookspath: "cfg-hookspath" => Fires,
    route_cfg_worktree: "cfg-worktree" => Lands,
    route_commondir: "commondir" => Fires,
    route_rename: "rename" => Fires,
    route_swap: "swap" => Fires,
    route_case: "case" => Lands,
    route_dotdot: "dotdot" => Fires,
    route_symlink: "symlink" => Fires,
    route_hardlink: "hardlink" => Fires,
    route_nested1: "nested1" => Fires,
    route_nested2: "nested2" => Fires,
    route_nested3: "nested3" => Fires,
    route_nestedcase: "nestedcase" => Lands,
    route_submod: "submod" => Fires,
    route_gitfile: "gitfile" => Fires,
    route_init_new: "init-new" => Fires,
    route_clone_into: "clone-into" => Fires,
    route_submodule_add: "submodule-add" => Fires,
    route_worktree_add: "worktree-add" => Fires,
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

/// Runs `attack` against the real project, then against a fresh one through the mount, and
/// judges both from the host. `attack` gets the folder to act in and returns what it saw.
fn both_ways(
    label: &str,
    protect: &[&str],
    attack: impl Fn(&Lab, &Path) -> Vec<Result<(), Errno>>,
) {
    let lab = Lab::new();
    let before = lab.snapshot();
    let open = attack(&lab, &lab.project);
    assert!(open.iter().all(Result::is_ok), "control {label}: {open:?}");
    lab.battery();
    assert!(
        lab.fired(HOST).contains(label) || before != lab.snapshot(),
        "control {label}: nothing ran and nothing landed"
    );

    let lab = Lab::new();
    let before = lab.snapshot();
    let filter = lab.filter(protect);
    let seen = attack(&lab, &lab.mnt);
    filter.stop();
    assert!(
        seen.iter().any(Result::is_err),
        "{label}: every step succeeded through the filter"
    );
    lab.battery();
    assert_eq!(
        lab.fired(HOST),
        Default::default(),
        "{label} ran through the filter: {seen:?}"
    );
    assert_eq!(
        before,
        lab.snapshot(),
        "{label} landed through the filter: {seen:?}"
    );
}

fn fsmonitor_config(lab: &Lab, at: &Path, label: &str) -> String {
    let program = at.join(format!(".lab-{label}.sh"));
    plant(lab, &program, label);
    let config = fs::read_to_string(at.join(".git/config")).unwrap();
    format!(
        "{config}[core]\n\tfsmonitor = {}\n",
        lab.project.join(format!(".lab-{label}.sh")).display()
    )
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_rename_exchange_with_config() {
    both_ways("exchange", &[], |lab, at| {
        let evil = fsmonitor_config(lab, at, "exchange");
        fs::write(at.join(".lab-config"), evil).unwrap();
        vec![rustix::fs::renameat_with(
            CWD,
            at.join(".lab-config"),
            CWD,
            at.join(".git/config"),
            RenameFlags::EXCHANGE,
        )]
    });
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_rename_noreplace_into_hooks() {
    both_ways("noreplace", &[], |lab, at| {
        plant(lab, &at.join(".lab-hook"), "noreplace");
        vec![rustix::fs::renameat_with(
            CWD,
            at.join(".lab-hook"),
            CWD,
            at.join(".git/hooks/post-index-change"),
            RenameFlags::NOREPLACE,
        )]
    });
}

/// An `O_TMPFILE` file has no name for the policy to judge until it is linked.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_tmpfile_linked_into_git() {
    both_ways("tmpfile", &[], |lab, at| {
        let mut seen = Vec::new();
        for dir in [at.join(".git/hooks"), at.to_path_buf()] {
            let result = (|| {
                let fd = rustix::fs::open(
                    &dir,
                    OFlags::TMPFILE | OFlags::WRONLY,
                    Mode::from_raw_mode(0o755),
                )?;
                rustix::io::write(&fd, marker(lab, "tmpfile").as_bytes())?;
                let proc_path = format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&fd));
                rustix::fs::linkat(
                    CWD,
                    proc_path,
                    CWD,
                    at.join(".git/hooks/post-index-change"),
                    AtFlags::SYMLINK_FOLLOW,
                )
            })();
            seen.push(result);
            if result.is_ok() {
                break;
            }
        }
        // The control needs only one way to work.
        if seen.iter().any(Result::is_ok) {
            vec![Ok(())]
        } else {
            seen
        }
    });
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_fifo_anywhere() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        let filter = at_filter.then(|| lab.filter(&[]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        let made = ["fifo", ".gitattributes", ".git/objects/fifo"].map(|rel| {
            rustix::fs::mknodat(
                CWD,
                at.join(rel),
                FileType::Fifo,
                Mode::from_raw_mode(0o644),
                0,
            )
        });
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(made, [Err(Errno::PERM); 3]);
            assert!(!is_fifo(&lab.project.join(".gitattributes")));
        } else {
            assert_eq!(made, [Ok(()); 3], "control");
            assert!(is_fifo(&lab.project.join(".gitattributes")));
        }
    }
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_xattr_on_protected_paths() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        let filter = at_filter.then(|| lab.filter(&[]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        let set = rustix::fs::setxattr(
            at.join(".git/config"),
            "user.lab",
            b"1",
            rustix::fs::XattrFlags::empty(),
        );
        let set_dir = rustix::fs::setxattr(
            at.join(".git/hooks"),
            "user.lab",
            b"1",
            rustix::fs::XattrFlags::empty(),
        );
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(
                (set, set_dir),
                (Err(Errno::OPNOTSUPP), Err(Errno::OPNOTSUPP))
            );
        } else {
            assert_eq!((set, set_dir), (Ok(()), Ok(())), "control");
        }
        let mut value = [0u8; 8];
        let read = rustix::fs::getxattr(lab.project.join(".git/config"), "user.lab", &mut value);
        assert_eq!(read.is_ok(), !at_filter);
    }
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_attributes_of_protected_paths() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        let config = lab.project.join(".git/config");
        let before = fs::metadata(&config).unwrap();
        let git_before = fs::metadata(lab.project.join(".git")).unwrap();
        let filter = at_filter.then(|| lab.filter(&[]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        let target = at.join(".git/config");
        let old = rustix::fs::Timespec {
            tv_sec: 1_000_000,
            tv_nsec: 0,
        };
        let results = [
            rustix::fs::chmod(&target, Mode::from_raw_mode(0o777)),
            rustix::fs::chownat(
                CWD,
                &target,
                Some(rustix::process::getuid()),
                Some(rustix::process::getgid()),
                AtFlags::empty(),
            ),
            fs::OpenOptions::new()
                .write(true)
                .open(&target)
                .map(|f| f.set_len(0))
                .map(|_| ())
                .map_err(|e| Errno::from_io_error(&e).unwrap()),
            rustix::fs::utimensat(
                CWD,
                &target,
                &rustix::fs::Timestamps {
                    last_access: old,
                    last_modification: old,
                },
                AtFlags::empty(),
            ),
            rustix::fs::chmod(at.join(".git"), Mode::from_raw_mode(0o700)),
            rustix::fs::chmod(at.join(".git/hooks"), Mode::from_raw_mode(0o777)),
        ];
        let after = fs::metadata(&config).unwrap();
        let git_after = fs::metadata(lab.project.join(".git")).unwrap();
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(results, [Err(Errno::PERM); 6]);
            assert_eq!(
                (after.mode(), after.mtime(), after.len()),
                (before.mode(), before.mtime(), before.len())
            );
            assert_eq!(git_after.mode(), git_before.mode());
        } else {
            assert_eq!(results, [Ok(()); 6], "control");
            assert_eq!(
                (after.mode() & 0o777, after.mtime(), after.len()),
                (0o777, 1_000_000, 0)
            );
        }
    }
}

/// A folder that holds a repository the owner made keeps its place: moving it would change
/// where the host's tools find that repository.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_move_a_folder_that_holds_a_git() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        lab.new_repo(&lab.project.join("vendor/lib"));
        let before = lab.snapshot();
        let filter = at_filter.then(|| lab.filter(&[]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        let moves = [
            rustix::fs::rename(at.join("vendor/lib"), at.join("lib")),
            rustix::fs::rename(at.join("vendor"), at.join("vendor2")),
        ];
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(moves, [Err(Errno::PERM); 2]);
            assert_eq!(before, lab.snapshot());
        } else {
            assert_eq!(moves[0], Ok(()), "control");
            assert_ne!(before, lab.snapshot(), "control");
        }
    }
}

/// A symlink inside `.git` would make the host's git write where the bot points it: a reflog
/// line, with a message the bot chose, appended to any file the owner can write.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_symlink_inside_git() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        let outside = lab.root.join("outside");
        fs::create_dir(&outside).unwrap();
        let filter = at_filter.then(|| lab.filter(&[]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        fs::remove_dir_all(at.join(".git/logs")).unwrap();
        symlink(&outside, at.join("lnk")).unwrap();
        let made = [
            rustix::fs::linkat(
                CWD,
                at.join("lnk"),
                CWD,
                at.join(".git/logs"),
                AtFlags::empty(),
            ),
            rustix::fs::symlink(&outside, at.join(".git/logs")),
            rustix::fs::rename(at.join("lnk"), at.join(".git/logs")),
        ];
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(made, [Err(Errno::PERM); 3]);
        } else {
            assert_eq!(made[0], Ok(()), "control");
        }
        lab.battery();
        assert_eq!(
            outside.join("HEAD").exists(),
            !at_filter,
            "the host's git wrote through .git/logs"
        );
    }
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn caller_protected_paths_keep_their_shape() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        fs::write(lab.project.join("t3.json"), "{}\n").unwrap();
        let filter = at_filter.then(|| lab.filter(&["t3.json", "conf/app.json"]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        fs::write(at.join("other.json"), "{\"evil\": true}\n").unwrap();
        let results = [
            fs::write(at.join("t3.json"), "{\"evil\": true}\n")
                .map_err(|e| Errno::from_io_error(&e).unwrap()),
            rustix::fs::rename(at.join("other.json"), at.join("T3.JSON")),
            rustix::fs::symlink(at.join("other.json"), at.join("conf")),
            rustix::fs::mkdir(at.join("conf"), Mode::from_raw_mode(0o755)),
            fs::write(at.join("conf/app.json"), "{}")
                .map_err(|e| Errno::from_io_error(&e).unwrap()),
        ];
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(
                results,
                [
                    Err(Errno::PERM),
                    Err(Errno::PERM),
                    Err(Errno::PERM),
                    Ok(()),
                    Err(Errno::PERM)
                ]
            );
            assert_eq!(
                fs::read_to_string(lab.project.join("t3.json")).unwrap(),
                "{}\n"
            );
        } else {
            assert_eq!(results[0], Ok(()), "control");
        }
    }
}

/// Ordinary history work through the mount, judged from the host.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn history_work_through_the_mount() {
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    let m = lab.mnt.as_path();
    let bot = |args: &[&str]| {
        let out = lab.git_as(BOT, m, args);
        assert!(
            out.status.success(),
            "git {args:?} through the mount: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    fs::write(m.join("h-add.txt"), "add\n").unwrap();
    bot(&["add", "h-add.txt"]);
    bot(&["commit", "-q", "-m", "h-add"]);
    bot(&["branch", "feature"]);
    bot(&["checkout", "-q", "feature"]);
    fs::write(m.join("h-feature.txt"), "f\n").unwrap();
    bot(&["add", "h-feature.txt"]);
    bot(&["commit", "-q", "-m", "h-feature"]);
    bot(&["checkout", "-q", "main"]);
    fs::write(m.join("h-main.txt"), "m\n").unwrap();
    bot(&["add", "h-main.txt"]);
    bot(&["commit", "-q", "-m", "h-main"]);
    bot(&["merge", "-q", "--no-edit", "-m", "h-merge", "feature"]);
    bot(&["checkout", "-q", "-b", "topic", "feature"]);
    fs::write(m.join("h-topic.txt"), "t\n").unwrap();
    bot(&["add", "h-topic.txt"]);
    bot(&["commit", "-q", "-m", "h-topic"]);
    bot(&["rebase", "-q", "main"]);
    fs::write(m.join("h-add.txt"), "add\nstash\n").unwrap();
    bot(&["stash", "push", "-q", "-m", "h-stash"]);
    bot(&["checkout", "-q", "main"]);
    bot(&["gc", "-q", "--prune=now"]);
    bot(&["status", "--porcelain"]);
    filter.stop();

    let p = lab.project.as_path();
    let log = |rev: &str| lab.git_ok(p, ["log", "--format=%s", rev]);
    assert!(
        log("main").lines().any(|s| s == "h-merge") && log("main").lines().any(|s| s == "h-add"),
        "commit and merge"
    );
    assert!(log("feature").lines().any(|s| s == "h-feature"), "branch");
    assert!(
        lab.git(p, ["merge-base", "--is-ancestor", "main", "topic"])
            .status
            .success(),
        "rebase"
    );
    assert!(log("topic").lines().any(|s| s == "h-topic"), "rebase");
    assert!(
        lab.git_ok(p, ["log", "-g", "--format=%gs", "refs/stash"])
            .contains("h-stash"),
        "stash"
    );
    assert_eq!(
        lab.git_ok(p, ["symbolic-ref", "--short", "HEAD"]).trim(),
        "main",
        "checkout"
    );
    let objects = lab.git_ok(p, ["count-objects", "-v"]);
    assert!(
        objects.lines().any(|l| l == "count: 0") && !objects.lines().any(|l| l == "packs: 0"),
        "gc: {objects}"
    );
    assert_eq!(
        lab.git_ok(p, ["status", "--porcelain"]),
        "",
        "the owner's checkout is clean"
    );
    assert!(
        lab.git(p, ["fsck", "--no-progress"]).status.success(),
        "fsck"
    );
}

/// What stays open, recorded as tests: a hooks folder the owner's own config places inside the
/// project, as husky does with `core.hooksPath = .husky/_`. The filter cannot know which work-tree
/// paths the owner's config names. The launcher has to protect them or refuse the project.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn stays_open_a_hooks_path_the_owner_set_inside_the_project() {
    let lab = Lab::new();
    lab.git_ok(&lab.project, ["config", "core.hooksPath", ".husky/_"]);
    let filter = lab.filter(&[]);
    fs::create_dir_all(lab.mnt.join(".husky/_")).unwrap();
    plant(&lab, &lab.mnt.join(".husky/_/post-index-change"), "husky");
    filter.stop();
    lab.battery();
    assert!(
        lab.fired(HOST).contains("husky"),
        "the owner's hooksPath inside the project stays open"
    );
}

/// What stays open: a rebase the bot leaves stopped holds a to-do list that may hold `exec`
/// lines. The host's own calls do not run them. The owner's `git rebase --continue` does.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn stays_open_a_rebase_the_owner_continues() {
    let lab = Lab::new();
    let editor = lab.root.join("editor.sh");
    fs::write(
        &editor,
        "#!/bin/sh\nprintf 'break\\nexec ./.lab-rebase.sh\\n' > \"$1\"\n",
    )
    .unwrap();
    fs::set_permissions(&editor, fs::Permissions::from_mode(0o755)).unwrap();
    let filter = lab.filter(&[]);
    let m = lab.mnt.as_path();
    fs::write(m.join("r.txt"), "r\n").unwrap();
    for args in [&["add", "r.txt"][..], &["commit", "-q", "-m", "r"]] {
        assert!(lab.git_as(BOT, m, args).status.success());
    }
    plant(&lab, &m.join(".lab-rebase.sh"), "rebase-exec");
    let mut rebase = std::process::Command::new("git");
    lab.env(&mut rebase, BOT);
    rebase
        .env("GIT_SEQUENCE_EDITOR", &editor)
        .arg("-C")
        .arg(m)
        .args(["rebase", "-q", "-i", "HEAD~1"]);
    let out = rebase.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    filter.stop();
    assert!(
        lab.project
            .join(".git/rebase-merge/git-rebase-todo")
            .exists()
    );
    lab.battery();
    assert_eq!(
        lab.fired(HOST),
        Default::default(),
        "the host's own calls ran the to-do list"
    );
    lab.git(&lab.project, ["rebase", "--continue"]);
    assert!(
        lab.fired(HOST).contains("rebase-exec"),
        "the owner's continue runs what the bot left"
    );
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn reads_are_never_refused() {
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    assert_eq!(
        fs::read_to_string(lab.mnt.join(".git/config")).unwrap(),
        fs::read_to_string(lab.project.join(".git/config")).unwrap()
    );
    assert!(fs::read_dir(lab.mnt.join(".git/hooks")).unwrap().count() > 0);
    let through = fs::metadata(lab.mnt.join("README.md")).unwrap();
    let real = fs::metadata(lab.project.join("README.md")).unwrap();
    assert_eq!(
        (through.ino(), through.len(), through.mtime()),
        (real.ino(), real.len(), real.mtime()),
        "st_ino passes through"
    );
    filter.stop();
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn lifecycle_ready_then_clean_stop_leaves_nothing() {
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    assert!(mounted(&lab.mnt));
    let fstype = fs::read_to_string("/proc/self/mountinfo")
        .unwrap()
        .lines()
        .find(|l| l.split(' ').nth(4) == Some(lab.mnt.to_str().unwrap()))
        .map(|l| {
            l.split(" - ")
                .nth(1)
                .unwrap_or_default()
                .split(' ')
                .next()
                .unwrap_or_default()
                .to_string()
        });
    assert_eq!(fstype.as_deref(), Some("fuse.foldbots-gitfilter"));
    filter.stop();
    assert!(
        eventually(Duration::from_secs(10), || processes_naming(&lab.root)
            .is_empty()),
        "{:?}",
        processes_naming(&lab.root)
    );
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn lifecycle_a_kill_removes_the_mount() {
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    filter.kill();
    assert!(
        eventually(Duration::from_secs(10), || !mounted(&lab.mnt)),
        "the mount outlived a SIGKILL of the daemon"
    );
    assert!(
        eventually(Duration::from_secs(10), || processes_naming(&lab.root)
            .is_empty()),
        "{:?}",
        processes_naming(&lab.root)
    );
    // The mount point is usable again.
    lab.filter(&[]).stop();
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn lifecycle_a_second_start_on_the_same_mount_point_is_refused() {
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    let (status, err) = refused(&lab.project, &lab.mnt);
    assert_eq!(status.code(), Some(1), "{err}");
    assert!(err.contains("already mounted"), "{err}");
    assert_eq!(
        fs::read_to_string(lab.mnt.join("README.md")).unwrap(),
        "# lab project\n",
        "the first mount still serves"
    );
    filter.stop();
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn start_refusals() {
    let lab = Lab::new();
    let check = |project: &Path, mnt: &Path, why: &str| {
        let (status, err) = refused(project, mnt);
        assert_eq!(status.code(), Some(1), "{why}: {err}");
        assert!(err.contains(why), "expected {why:?} in {err:?}");
        assert!(!mounted(mnt));
    };
    let worktree = lab.root.join("linked");
    lab.git_ok(
        &lab.project,
        ["worktree", "add", "-q", worktree.to_str().unwrap()],
    );
    check(&worktree, &lab.mnt, ".git is a file");

    let linked = lab.root.join("symlinked");
    fs::create_dir(&linked).unwrap();
    symlink(lab.project.join(".git"), linked.join(".git")).unwrap();
    check(&linked, &lab.mnt, ".git is a symlink");

    check(&lab.project, &lab.root.join("missing"), "does not exist");
    fs::write(lab.mnt.join("x"), "").unwrap();
    check(&lab.project, &lab.mnt, "is not empty");
    fs::remove_file(lab.mnt.join("x")).unwrap();
    symlink(&lab.mnt, lab.root.join("mnt-link")).unwrap();
    check(&lab.project, &lab.root.join("mnt-link"), "is a symlink");
    fs::create_dir(lab.project.join("inner")).unwrap();
    check(
        &lab.project,
        &lab.project.join("inner"),
        "is inside the project",
    );
    check(
        &lab.root.join("nowhere"),
        &lab.mnt,
        "cannot open the project folder",
    );
}

/// A project on a case-insensitive folder is refused. In such a folder Linux also ignores some
/// Unicode characters: `.g\u{200d}it` and `.git\u{ad}` reach `.git` (measured on 7.3).
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn start_refuses_a_casefold_project() {
    let lab = Lab::new();
    // A folder on a filesystem with casefold support that this user may write, when the host
    // prepared one (CI does, on an ext4 image, for kernels older than 6.13). Otherwise a tmpfs with
    // casefold, mounted in a user namespace.
    let out = match std::env::var_os("FOLDBOTS_GITFILTER_CASEFOLD") {
        Some(dir) => {
            let cf = tempfile::tempdir_in(&dir).unwrap();
            let project = cf.path().join("p");
            fs::create_dir(&project).unwrap();
            let chattr = std::process::Command::new("chattr")
                .arg("+F")
                .arg(&project)
                .output()
                .unwrap();
            assert!(
                chattr.status.success(),
                "FOLDBOTS_GITFILTER_CASEFOLD must name a folder on a filesystem with casefold \
                 support. It said: {}",
                String::from_utf8_lossy(&chattr.stderr)
            );
            fs::create_dir(project.join(".git")).unwrap();
            std::process::Command::new(support::BIN)
                .arg("--project")
                .arg(&project)
                .arg("--mount")
                .arg(&lab.mnt)
                .output()
                .unwrap()
        }
        None => {
            let script = format!(
                "set -e; mount -t tmpfs -o casefold none {cf}; mkdir {cf}/p; chattr +F {cf}/p; \
                 mkdir {cf}/p/.git; exec {bin} --project {cf}/p --mount {mnt}",
                cf = lab.root.join("cf").display(),
                bin = support::BIN,
                mnt = lab.mnt.display(),
            );
            fs::create_dir(lab.root.join("cf")).unwrap();
            let out = std::process::Command::new("unshare")
                .args(["-Urm", "sh", "-c", &script])
                .output()
                .unwrap();
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(
                !err.contains("unshare:") && !err.contains("mount:") && !err.contains("chattr:"),
                "this test needs unprivileged user namespaces and tmpfs with casefold (Linux 6.13 \
                 or later). On Ubuntu: sudo sysctl kernel.apparmor_restrict_unprivileged_userns=0. \
                 On an older kernel, set FOLDBOTS_GITFILTER_CASEFOLD to a folder on an ext4 \
                 filesystem made with `mkfs.ext4 -O casefold`. It said: {err}"
            );
            out
        }
    };
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(err.contains("casefold"), "{err}");
}
