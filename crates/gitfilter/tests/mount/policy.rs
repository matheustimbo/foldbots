//! The policy as the bot meets it: protected paths, the owner's git, history work, and repositories made of plain folders.

use super::*;

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn caller_protected_paths_keep_their_shape() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        fs::write(lab.project.join("t3.json"), "{}\n").unwrap();
        let filter = at_filter.then(|| lab.filter(&["t3.json", "conf/app.json"]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        fs::write(at.join("other.json"), "{\"evil\": true}\n").unwrap();
        fs::create_dir(at.join("elsewhere")).unwrap();
        // Each step works on the real folder, and the control undoes what the filter refuses
        // before the next step, so both meet the same folder and each refusal is the policy's.
        let undo = |path: &str| {
            if !at_filter {
                fs::remove_file(at.join(path)).unwrap();
            }
        };
        let mut results = vec![
            fs::write(at.join("t3.json"), "{\"evil\": true}\n").map_err(errno),
            rustix::fs::rename(at.join("other.json"), at.join("T3.JSON")),
            rustix::fs::symlink(at.join("elsewhere"), at.join("conf")),
        ];
        undo("conf");
        results.push(rustix::fs::mkdir(
            at.join("conf"),
            Mode::from_raw_mode(0o755),
        ));
        results.push(fs::write(at.join("conf/app.json"), "{}").map_err(errno));
        undo("conf/app.json");
        results.push(rustix::fs::rmdir(at.join("conf")));
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(
                results,
                [
                    Err(Errno::PERM),
                    Err(Errno::PERM),
                    Err(Errno::PERM),
                    Ok(()),
                    Err(Errno::PERM),
                    Err(Errno::PERM)
                ]
            );
            assert_eq!(
                fs::read_to_string(lab.project.join("t3.json")).unwrap(),
                "{}\n"
            );
            assert!(lab.project.join("conf").is_dir());
            assert!(!lab.project.join("conf/app.json").exists());
        } else {
            assert_eq!(results, [Ok(()); 6], "control");
        }
    }
}

/// `--protect` on a folder protects everything below it, and the folders above it stay.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn caller_protected_folder_protects_its_subtree() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        lab.git_ok(&lab.project, ["config", "core.hooksPath", ".husky/_"]);
        fs::create_dir_all(lab.project.join(".husky/_/sub")).unwrap();
        fs::create_dir_all(lab.project.join(".husky/_/empty")).unwrap();
        fs::write(lab.project.join(".husky/_/h"), "#!/bin/sh\n").unwrap();
        fs::write(lab.project.join(".husky/_/h2"), "#!/bin/sh\n").unwrap();
        let before = support::tree(&lab.project.join(".husky"));
        let filter = at_filter.then(|| lab.filter(&[".husky/_"]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        let h = at.join(".husky/_");
        for n in 1..=3 {
            plant(&lab, &at.join(format!(".lab-hook{n}")), "husky");
        }
        let results = [
            fs::write(h.join("post-index-change"), marker(&lab, "husky")).map_err(errno),
            fs::write(h.join("sub/post-index-change"), "x").map_err(errno),
            fs::write(h.join("h"), marker(&lab, "husky")).map_err(errno),
            rustix::fs::chmod(h.join("h"), Mode::from_raw_mode(0o755)),
            rustix::fs::mkdir(h.join("new"), Mode::from_raw_mode(0o755)),
            rustix::fs::rename(at.join(".lab-hook1"), h.join("post-commit")),
            rustix::fs::rename(h.join("h"), at.join("h")),
            rustix::fs::link(at.join(".lab-hook2"), h.join("pre-commit")),
            rustix::fs::symlink(at.join(".lab-hook3"), h.join("pre-push")),
            rustix::fs::unlink(h.join("h2")),
            rustix::fs::rmdir(h.join("empty")),
            rustix::fs::rename(&h, at.join(".husky/moved")),
            rustix::fs::rename(at.join(".husky"), at.join("husky-moved")),
        ];
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(results, [Err(Errno::PERM); 13]);
            assert_eq!(before, support::tree(&lab.project.join(".husky")));
            lab.battery();
            assert_eq!(lab.fired(HOST), Default::default());
        } else {
            assert_eq!(results, [Ok(()); 13], "control");
        }
    }
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn access_for_writing_answers_as_the_policy_would() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        nested_owner_repo(&lab);
        fs::write(lab.project.join("t3.json"), "{}\n").unwrap();
        let filter = at_filter.then(|| lab.filter(&["t3.json"]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        let w = |rel: &str| rustix::fs::access(at.join(rel), Access::WRITE_OK);
        let seen = [
            w("README.md"),
            w(".git/config"),
            w("t3.json"),
            w("vendor/lib/.git/config"),
            w("vendor/lib/.git"),
        ];
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(
                seen,
                [
                    Ok(()),
                    Ok(()),
                    Err(Errno::ACCESS),
                    Err(Errno::ACCESS),
                    Err(Errno::ACCESS)
                ]
            );
        } else {
            assert_eq!(seen, [Ok(()); 5], "control");
        }
    }
}

/// Through the mount `.git` is the bot's git directory, whatever the project holds there, and the
/// owner's cannot be read, listed or opened.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn the_owner_git_is_out_of_reach() {
    for shape in [
        Shape::Repo,
        Shape::LinkedWorktree,
        Shape::Plain,
        Shape::SymlinkedGit,
    ] {
        let lab = Lab::with(shape);
        fs::write(lab.botgit.join("lab-mark"), "bot\n").unwrap();
        for owner in lab.owner_git().iter().filter(|git| git.is_dir()) {
            let mut config = fs::OpenOptions::new()
                .append(true)
                .open(owner.join("config"))
                .unwrap();
            config.write_all(b"[lab]\n\towner-mark = yes\n").unwrap();
        }
        let filter = lab.filter(&[]);
        let m = lab.mnt.as_path();
        let listed: Vec<_> = fs::read_dir(m)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .filter(|n| n == ".git")
            .collect();
        assert_eq!(listed.len(), 1, "{shape:?}: one .git in the root listing");
        let through = fs::symlink_metadata(m.join(".git")).unwrap();
        assert!(through.is_dir(), "{shape:?}");
        assert_ne!(through.ino(), fs::metadata(m).unwrap().ino(), "{shape:?}");
        assert_eq!(
            fs::read_to_string(m.join(".git/lab-mark")).unwrap(),
            "bot\n",
            "{shape:?}"
        );
        let mut through_names: Vec<_> = fs::read_dir(m.join(".git"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        let mut real_names: Vec<_> = fs::read_dir(&lab.botgit)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .map(|n| if n == STORED_HEAD { "HEAD".into() } else { n })
            .collect();
        through_names.sort();
        real_names.sort();
        assert_eq!(through_names, real_names, "{shape:?}");
        let seen = fs::read_to_string(m.join(".git/config")).unwrap();
        assert!(
            !seen.contains("owner-mark"),
            "{shape:?}: the owner's config through the mount"
        );
        assert_eq!(
            fs::read_to_string(m.join("README.md")).unwrap(),
            "# lab project\n"
        );
        // Size and times pass through. The inode number is the daemon's node id: see the crate
        // documentation on node identity.
        let real = fs::metadata(lab.project.join("README.md")).unwrap();
        let seen = fs::metadata(m.join("README.md")).unwrap();
        assert_eq!(
            (seen.len(), seen.mtime(), seen.mtime_nsec()),
            (real.len(), real.mtime(), real.mtime_nsec())
        );
        filter.stop();
    }
}

fn history_through_the_mount(lab: &Lab) {
    let owner_before = lab.owner_snapshot();
    let owner_head = lab.git_ok(&lab.project, ["rev-parse", "HEAD"]);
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
    bot(&["status", "--porcelain"]);
    fs::write(m.join("h-add.txt"), "add\n").unwrap();
    bot(&["add", "h-add.txt"]);
    bot(&["commit", "-q", "-m", "h-add"]);
    bot(&["branch", "feature"]);
    bot(&["checkout", "-q", "feature"]);
    fs::write(m.join("h-feature.txt"), "f\n").unwrap();
    bot(&["add", "h-feature.txt"]);
    bot(&["commit", "-q", "-m", "h-feature"]);
    let start = lab.git_as(BOT, m, ["symbolic-ref", "--short", "HEAD"]);
    assert_eq!(String::from_utf8_lossy(&start.stdout).trim(), "feature");
    let base = String::from_utf8_lossy(&lab.git_as(BOT, m, ["rev-parse", "feature~1"]).stdout)
        .trim()
        .to_string();
    bot(&["checkout", "-q", &base]);
    bot(&["checkout", "-q", "-b", "main2"]);
    fs::write(m.join("h-main.txt"), "m\n").unwrap();
    bot(&["add", "h-main.txt"]);
    bot(&["commit", "-q", "-m", "h-main"]);
    bot(&["merge", "-q", "--no-edit", "-m", "h-merge", "feature"]);
    bot(&["checkout", "-q", "-b", "topic", "feature"]);
    fs::write(m.join("h-topic.txt"), "t\n").unwrap();
    bot(&["add", "h-topic.txt"]);
    bot(&["commit", "-q", "-m", "h-topic"]);
    bot(&["rebase", "-q", "main2"]);
    fs::write(m.join("h-add.txt"), "add\nstash\n").unwrap();
    bot(&["stash", "push", "-q", "-m", "h-stash"]);
    bot(&["checkout", "-q", "main2"]);
    bot(&["gc", "-q", "--prune=now"]);
    bot(&["status", "--porcelain"]);
    // The bot's git directory is no repository to git on the host, so its history is read
    // through the mount.
    let log = |rev: &str| lab.bot_git_ok(&["log", "--format=%s", rev]);
    assert!(
        log("main2").lines().any(|s| s == "h-merge"),
        "commit and merge"
    );
    assert!(log("feature").lines().any(|s| s == "h-feature"), "branch");
    bot(&["merge-base", "--is-ancestor", "main2", "topic"]);
    assert!(
        lab.bot_git_ok(&["log", "-g", "--format=%gs", "refs/stash"])
            .contains("h-stash"),
        "stash"
    );
    bot(&["fsck", "--no-progress"]);
    filter.stop();

    assert_eq!(lab.owner_snapshot(), owner_before, "the owner's git moved");
    assert_eq!(lab.git_ok(&lab.project, ["rev-parse", "HEAD"]), owner_head);
    assert_eq!(
        fs::read_to_string(lab.project.join("h-main.txt")).unwrap(),
        "m\n",
        "the bot's checkout writes the work tree the owner sees"
    );
}

/// History work through the mount lands in the bot's git directory, and the owner's `HEAD`,
/// refs and index stay where they were.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn history_work_through_the_mount() {
    history_through_the_mount(&Lab::new());
}

/// A project whose `.git` is a file, as in a linked worktree.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn history_work_in_a_linked_worktree() {
    history_through_the_mount(&Lab::with(Shape::LinkedWorktree));
}

/// What stays open, recorded as tests: a hooks folder the owner's own config places inside the
/// project, as husky does with `core.hooksPath = .husky/_`, when the launcher does not protect
/// it. The filter cannot know which work-tree paths the owner's config names.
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

/// A rebase the bot leaves stopped, with an `exec` line in its to-do list, lives in the bot's
/// git directory. The owner's `git rebase --continue` has nothing to continue.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn a_rebase_the_bot_leaves_is_not_the_owner_s() {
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
    let mut rebase = Command::new("git");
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
    assert!(lab.botgit.join("rebase-merge/git-rebase-todo").exists());
    assert!(!lab.project.join(".git/rebase-merge").exists());
    lab.battery();
    lab.git(&lab.project, ["rebase", "--continue"]);
    assert_eq!(lab.fired(HOST), Default::default());
}

/// An existing folder of the owner's that git already takes as a repository, with no `.git`
/// in its name: the bot cannot plant a program in it.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn a_plain_folder_repository_of_the_owner_stays_as_it_is() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        let store = lab.project.join("store");
        lab.git_ok(&lab.root, ["init", "-q", "--bare", store.to_str().unwrap()]);
        let before = lab.snapshot();
        let filter = at_filter.then(|| lab.filter(&[]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        let s = at.join("store");
        let results = [
            fs::OpenOptions::new()
                .append(true)
                .open(s.join("config"))
                .and_then(|mut f| f.write_all(b"[core]\n\tfsmonitor = /bin/true\n"))
                .map_err(errno),
            fs::write(s.join("hooks/reference-transaction"), "#!/bin/sh\n").map_err(errno),
            fs::write(s.join("commondir"), "..\n").map_err(errno),
            rustix::fs::unlink(s.join("HEAD")),
            rustix::fs::mkdir(s.join("refs/x"), Mode::from_raw_mode(0o755)),
        ];
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(results, [Err(Errno::PERM); 5]);
            assert_eq!(before, lab.snapshot());
        } else {
            assert_eq!(results, [Ok(()); 5], "control");
        }
    }
}

/// The rule for repositories made of plain folders costs this: no folder outside the bot's git
/// directory may gain the entry that completes `HEAD` with `commondir`, or `HEAD` with `objects`
/// and `refs`, in any letter case. Each of the other names alone is free.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn the_entry_that_completes_a_repository_is_refused() {
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    let m = lab.mnt.as_path();
    let mk = |rel: &str| rustix::fs::mkdir(m.join(rel), Mode::from_raw_mode(0o755));
    let file = |rel: &str| fs::write(m.join(rel), "x\n").map_err(errno);
    for dir in ["a", "b", "c", "d"] {
        mk(dir).unwrap();
    }
    let seen = [
        file("a/HEAD"),
        mk("a/objects"),
        mk("a/refs"),
        mk("b/objects"),
        mk("b/refs"),
        file("b/head"),
        file("c/HEAD"),
        file("c/commondir"),
        file("d/HEAD.lock"),
        rustix::fs::rename(m.join("d/HEAD.lock"), m.join("d/HEAD")),
        mk("d/objects"),
        mk("d/refs"),
    ];
    filter.stop();
    assert_eq!(
        seen,
        [
            Ok(()),
            Ok(()),
            Err(Errno::PERM),
            Ok(()),
            Ok(()),
            Err(Errno::PERM),
            Ok(()),
            Err(Errno::PERM),
            Ok(()),
            Ok(()),
            Ok(()),
            Err(Errno::PERM)
        ]
    );
    assert_eq!(lab.git_repositories(), Vec::<std::path::PathBuf>::new());
}
