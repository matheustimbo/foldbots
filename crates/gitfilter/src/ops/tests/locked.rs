//! Folders the daemon can read but not search, or not read at all.

use super::*;

/// Restores search and read on every folder below `dir`, so the lab can be removed.
fn unlock(dir: &Path) {
    let status = std::process::Command::new("chmod")
        .args(["-R", "u+rwx"])
        .arg(dir)
        .status()
        .unwrap();
    assert!(status.success());
}

/// E1: in a folder the owner left readable but not searchable, the walk below a folder being
/// moved still sees git's names, from the listing: a repository's shape there does not move, nor
/// does the folder above it.
#[test]
fn a_repository_the_walk_cannot_search_does_not_move() {
    let lab = Lab::new();
    let r = lab.project().join("a/r");
    fs::create_dir_all(&r).unwrap();
    fs::write(r.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(r.join("commondir"), "..\n").unwrap();
    fs::set_permissions(&r, fs::Permissions::from_mode(0o400)).unwrap();
    let a = lab.look(ROOT, "a").unwrap();
    lab.look(a, "r").unwrap();
    let rename = |parent, from: &str, to: &str| {
        lab.filter.rename(
            parent,
            OsStr::new(from),
            parent,
            OsStr::new(to),
            false,
            false,
        )
    };
    let moved = [rename(a, "r", "r2"), rename(ROOT, "a", "a2")];
    unlock(&lab.project());
    assert_eq!(moved, [Err(Errno::PERM); 2]);
    assert!(lab.project().join("a/r/HEAD").exists());
}

/// E1: only a mode change counts the names of a folder no one can search as absent, so the bot
/// can undo its own `chmod 000`. Times, owner and group of such a folder that holds a repository
/// do not change.
#[test]
fn only_a_mode_change_passes_a_folder_no_one_can_search() {
    let lab = Lab::new();
    let store = lab.project().join("store");
    for dir in ["objects", "refs"] {
        fs::create_dir_all(store.join(dir)).unwrap();
    }
    fs::write(store.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    let s = lab.look(ROOT, "store").unwrap();
    fs::set_permissions(&store, fs::Permissions::from_mode(0o000)).unwrap();
    let before = fs::symlink_metadata(&store).unwrap();
    let setattr = |changes: Changes| lab.filter.setattr(s, &changes, None).map(drop);
    let times = rustix::fs::Timestamps {
        last_access: super::super::special_time(true),
        last_modification: super::super::special_time(true),
    };
    let seen = [
        setattr(Changes {
            times: Some(times),
            ..Changes::default()
        }),
        setattr(Changes {
            uid: Some(before.uid()),
            gid: Some(before.gid()),
            ..Changes::default()
        }),
    ];
    let after = fs::symlink_metadata(&store).unwrap();
    let mode = setattr(Changes {
        mode: Some(0o700),
        ..Changes::default()
    });
    unlock(&lab.project());
    assert_eq!(seen, [Err(Errno::PERM); 2]);
    assert_eq!(after.mtime_nsec(), before.mtime_nsec());
    assert_eq!(after.ctime_nsec(), before.ctime_nsec());
    assert_eq!(mode, Ok(()));
}

/// E3: one setattr that changes a folder's mode with its times, owner or group works whole on a
/// folder the daemon can search but not read, and after the mode changed the casefold flag is
/// read again even when a later part fails. On a folder no one can search, such a request is
/// refused before anything changes.
#[test]
fn a_mode_change_with_more_works_whole_on_a_folder_that_cannot_be_read() {
    let lab = Lab::new();
    let d = lab.project().join("d");
    fs::create_dir(&d).unwrap();
    fs::set_permissions(&d, fs::Permissions::from_mode(0o300)).unwrap();
    let node = lab.look(ROOT, "d").unwrap();
    let setattr = |node, changes: Changes| lab.filter.setattr(node, &changes, None).map(drop);
    let epoch = rustix::fs::Timespec {
        tv_sec: 1_000_000_000,
        tv_nsec: 0,
    };
    let meta = fs::symlink_metadata(&d).unwrap();
    let whole = setattr(
        node,
        Changes {
            mode: Some(0o700),
            uid: Some(meta.uid()),
            gid: Some(meta.gid()),
            times: Some(rustix::fs::Timestamps {
                last_access: epoch,
                last_modification: epoch,
            }),
            ..Changes::default()
        },
    );
    let after = fs::symlink_metadata(&d).unwrap();
    unlock(&lab.project());
    assert_eq!(whole, Ok(()));
    assert_eq!((mode(&d), after.mtime()), (0o700, 1_000_000_000));

    // Met while it could not be read, the folder counts as casefold. A mode change whose owner
    // part fails still shows it plain once readable.
    let locked = lab.project().join("locked");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o100)).unwrap();
    let l = lab.look(ROOT, "locked").unwrap();
    let to_root = setattr(
        l,
        Changes {
            mode: Some(0o755),
            uid: Some(0),
            ..Changes::default()
        },
    );
    unlock(&lab.project());
    assert_eq!(to_root, Err(Errno::PERM));
    assert_eq!(mode(&locked), 0o755);
    assert_eq!(lab.create(l, "f").err(), None);

    // No one can search it: refused whole, the mode kept.
    let shut = lab.project().join("shut");
    fs::create_dir(&shut).unwrap();
    let s = lab.look(ROOT, "shut").unwrap();
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).unwrap();
    let refused = setattr(
        s,
        Changes {
            mode: Some(0o755),
            times: Some(rustix::fs::Timestamps {
                last_access: epoch,
                last_modification: epoch,
            }),
            ..Changes::default()
        },
    );
    let kept = mode(&shut);
    unlock(&lab.project());
    assert_eq!((refused, kept), (Err(Errno::PERM), 0o000));
}
