//! D5: the bot's git directory is never the project's own git directory, nor inside it, nor
//! around it, wherever the project's `.git` leads: a folder, a symlink, a `gitdir:` file, and the
//! `commondir` of the folder it names. Folders are compared by device and inode as well as by
//! path, so a bind mount is no way around.

use super::*;
use support::unshared;

fn refused_because(project: &Path, botgit: &Path, mnt: &Path, why: &str) {
    let (status, err) = refused(project, botgit, mnt);
    assert_eq!(status.code(), Some(1), "{}: {err}", botgit.display());
    assert!(
        err.contains(why),
        "{}: expected {why:?} in {err:?}",
        botgit.display()
    );
    assert!(!mounted(mnt));
}

/// A linked worktree: `.git` is a file naming `main/.git/worktrees/p`, whose `commondir` is
/// `main/.git`.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn start_refuses_the_git_directory_of_a_linked_worktree() {
    let lab = Lab::with(Shape::LinkedWorktree);
    let common = lab.main.join(".git");
    let own = common.join("worktrees/p");
    fs::create_dir(own.join("inner")).unwrap();
    let cases = [
        (common.clone(), "is the project's own git directory"),
        (own.clone(), "is the project's own git directory"),
        (
            common.join("refs"),
            "is inside the project's own git directory",
        ),
        (
            own.join("inner"),
            "is inside the project's own git directory",
        ),
        (lab.main.clone(), "holds the project's own git directory"),
    ];
    for (botgit, why) in cases {
        refused_because(&lab.project, &botgit, &lab.mnt, why);
    }
    // Nor may the mount cover a folder of it.
    fs::create_dir(common.join("empty")).unwrap();
    refused_because(
        &lab.project,
        &lab.botgit,
        &common.join("empty"),
        "is inside the project's own git directory",
    );
}

/// `.git` as a symlink to a folder elsewhere, and as a file with a relative `gitdir:`.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn start_follows_the_project_s_git_wherever_it_leads() {
    let lab = Lab::new();
    let elsewhere = lab.root.join("elsewhere");
    fs::rename(lab.project.join(".git"), &elsewhere).unwrap();
    symlink(&elsewhere, lab.project.join(".git")).unwrap();
    refused_because(
        &lab.project,
        &elsewhere.join("refs"),
        &lab.mnt,
        "is inside the project's own git directory",
    );

    fs::remove_file(lab.project.join(".git")).unwrap();
    fs::write(lab.project.join(".git"), "gitdir: ../elsewhere\n").unwrap();
    assert!(lab.git(&lab.project, ["rev-parse"]).status.success());
    refused_because(
        &lab.project,
        &elsewhere.join("objects"),
        &lab.mnt,
        "is inside the project's own git directory",
    );
}

/// A bind mount shows a folder under another path: the start still knows it by device and inode.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn start_knows_a_folder_under_another_path() {
    let lab = Lab::new();
    fs::create_dir(lab.project.join("inner")).unwrap();
    let cases = [
        (
            "$P/.git",
            "refs",
            "is inside the project's own git directory",
        ),
        ("$P", "inner", "is inside the project"),
        ("$P/.git", "", "is the project's own git directory"),
    ];
    for (shown, below, why) in cases {
        let out = unshared(
            &lab,
            &format!(
                r#"mkdir -p "$L/alias"; mount --bind "{shown}" "$L/alias"
exec timeout 20 "$BIN" --project "$P" --bot-git "$L/alias/{below}" --mount "$MNT""#
            ),
        );
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{shown}/{below}: {err}");
        assert!(
            err.contains(why),
            "{shown}/{below}: expected {why:?} in {err:?}"
        );
    }
    let out = unshared(
        &lab,
        r#"mkdir -p "$L/alias"; mount --bind "$P" "$L/alias"
exec timeout 20 "$BIN" --project "$P" --bot-git "$L/botgit" --mount "$L/alias/inner""#,
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(err.contains("is inside the project"), "{err}");
}

/// E4: an entry named `HEAD` at any depth of the bot's git directory refuses the start, and the
/// refusal names its path. The stored form the lab's helper makes, a folder named `HEAD` with a
/// `HEAD` inside included, starts.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn start_refuses_a_head_at_any_depth() {
    let lab = Lab::new();
    for (folder, head) in [("a", "a/HEAD"), ("a/b", "a/b/HEAD")] {
        fs::create_dir_all(lab.botgit.join(folder)).unwrap();
        fs::write(lab.botgit.join(head), "ref: refs/heads/main\n").unwrap();
        refused_because(
            &lab.project,
            &lab.botgit,
            &lab.mnt,
            "holds an entry named HEAD",
        );
        let (_, err) = refused(&lab.project, &lab.botgit, &lab.mnt);
        assert!(err.contains(head), "{head} not named in {err:?}");
        fs::remove_dir_all(lab.botgit.join("a")).unwrap();
    }
    fs::create_dir_all(lab.botgit.join("x/HEAD/y")).unwrap();
    fs::write(lab.botgit.join("x/HEAD/y/HEAD"), "").unwrap();
    support::store_heads(&lab.botgit);
    Filter::start(&lab.project, &lab.botgit, &lab.mnt, &[]).stop();
}
