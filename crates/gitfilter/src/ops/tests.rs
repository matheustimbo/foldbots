//! The operations on real folders, without FUSE: what the kernel never sends, or sends in ways a
//! test through the mount cannot pick.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use rustix::fs::OFlags;
use rustix::io::Errno;

use super::files::{Changes, OpenRequest};
use super::{Filter, Res};
use crate::backing::{Backing, Root, STORED_HEAD};
use crate::policy::{Policy, ProjectPath, Side};
use crate::table::{GIT_ROOT, NodeId, ROOT};

mod bounds;
mod locked;

struct Lab {
    dir: tempfile::TempDir,
    filter: Filter,
}

impl Lab {
    fn new() -> Lab {
        Lab::with_umask(0o022)
    }

    fn with_umask(umask: u32) -> Lab {
        let dir = tempfile::tempdir().unwrap();
        let (project, git) = (dir.path().join("p"), dir.path().join("g"));
        fs::create_dir_all(project.join(".git")).unwrap();
        fs::write(project.join(".git/config"), "owner\n").unwrap();
        fs::create_dir(&git).unwrap();
        fs::write(git.join("config"), "bot\n").unwrap();
        let backing = Backing::new(
            Root::new(&project, Side::Project).unwrap(),
            Root::new(&git, Side::BotGit).unwrap(),
        );
        let policy = Policy::new(vec![ProjectPath::parse(OsStr::new("t3.json")).unwrap()]);
        let filter = Filter::new(backing, policy, umask).unwrap();
        Lab { dir, filter }
    }

    fn project(&self) -> std::path::PathBuf {
        self.dir.path().join("p")
    }

    fn git(&self) -> std::path::PathBuf {
        self.dir.path().join("g")
    }

    fn look(&self, parent: NodeId, name: &str) -> Res<NodeId> {
        Ok(self.filter.lookup(parent, OsStr::new(name))?.node)
    }

    fn create(&self, parent: NodeId, name: &str) -> Res<(NodeId, u64)> {
        let flags = (OFlags::RDWR.bits()) as i32;
        let (reply, fh) = self.filter.create(parent, OsStr::new(name), 0o666, flags)?;
        Ok((reply.node, fh))
    }

    fn paths(&self, node: NodeId) -> Vec<ProjectPath> {
        let st = self.filter.state().unwrap();
        let mut paths = st.table.paths(node).unwrap();
        paths.sort_by_key(ProjectPath::to_os_string);
        paths
    }
}

fn p(path: &str) -> ProjectPath {
    ProjectPath::parse(OsStr::new(path)).unwrap()
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().mode() & 0o7777
}

/// M6: `create` on an existing folder answers as the kernel would.
#[test]
fn create_on_an_existing_folder_answers_eisdir() {
    let lab = Lab::new();
    fs::create_dir(lab.project().join("d")).unwrap();
    assert_eq!(lab.create(ROOT, "d").err(), Some(Errno::ISDIR));
    assert_eq!(lab.create(ROOT, ".git").err(), Some(Errno::ISDIR));
}

/// M6: `O_DIRECT` does not reach the real file.
#[test]
fn o_direct_is_not_passed_on() {
    let flags = (OFlags::WRONLY | OFlags::DIRECT | OFlags::APPEND).bits() as i32;
    let request = OpenRequest::parse(flags).unwrap();
    assert!(!request.flags.contains(OFlags::DIRECT));
    assert!(request.flags.contains(OFlags::APPEND));
}

/// M3: a rename between two names of one file changes nothing on disk, and nothing in the table.
#[test]
fn a_rename_between_names_of_one_file_keeps_both_paths() {
    let lab = Lab::new();
    let (file, _) = lab.create(ROOT, "a").unwrap();
    lab.filter.link(file, ROOT, OsStr::new("b")).unwrap();
    for (from, to) in [("a", "b"), ("b", "a"), ("a", "a")] {
        lab.filter
            .rename(ROOT, OsStr::new(from), ROOT, OsStr::new(to), false, false)
            .unwrap();
        assert_eq!(lab.paths(file), [p("a"), p("b")], "{from} -> {to}");
    }
    assert!(lab.project().join("a").exists() && lab.project().join("b").exists());
}

/// M5: the owner's umask applies to every create and mode change, and the roots keep their mode.
#[test]
fn modes_lose_the_owner_s_umask() {
    let lab = Lab::with_umask(0o027);
    let (file, _) = lab.create(ROOT, "f").unwrap();
    let dir = lab.filter.mkdir(ROOT, OsStr::new("d"), 0o777).unwrap().node;
    lab.filter
        .mknod(ROOT, OsStr::new("n"), 0o100_777, 0)
        .unwrap();
    let chmod = |node, bits| {
        lab.filter.setattr(
            node,
            &Changes {
                mode: Some(bits),
                ..Changes::default()
            },
            None,
        )
    };
    assert_eq!(mode(&lab.project().join("f")), 0o640);
    assert_eq!(mode(&lab.project().join("d")), 0o750);
    assert_eq!(mode(&lab.project().join("n")), 0o750);
    chmod(file, 0o777).unwrap();
    assert_eq!(mode(&lab.project().join("f")), 0o750);
    assert_eq!(chmod(file, 0o4755).err(), Some(Errno::PERM), "set-user-ID");
    assert_eq!(
        chmod(file, 0o2755).err(),
        Some(Errno::PERM),
        "set-group-ID on a file"
    );
    chmod(dir, 0o2775).unwrap();
    assert_eq!(mode(&lab.project().join("d")), 0o2750);
    let before = (mode(&lab.project()), mode(&lab.git()));
    assert_eq!(chmod(ROOT, 0o700).err(), Some(Errno::PERM));
    assert_eq!(chmod(GIT_ROOT, 0o700).err(), Some(Errno::PERM));
    assert_eq!((mode(&lab.project()), mode(&lab.git())), before);
}

/// M4: a file unlinked while open still takes changes through its handle, judged by where it
/// last was.
#[test]
fn an_unlinked_file_takes_changes_through_its_handle() {
    let lab = Lab::new();
    let (file, fh) = lab.create(ROOT, "tmp").unwrap();
    lab.filter.write(fh, 0, b"abcdef").unwrap();
    lab.filter.unlink(ROOT, OsStr::new("tmp"), false).unwrap();
    let changes = Changes {
        mode: Some(0o600),
        size: Some(2),
        ..Changes::default()
    };
    let attr = lab.filter.setattr(file, &changes, None).unwrap();
    assert_eq!((attr.stat.st_size, attr.stat.st_mode & 0o777), (2, 0o600));
    assert_eq!(lab.filter.getattr(file, None).unwrap().stat.st_size, 2);
    assert_eq!(lab.paths(file), [p("tmp")]);
}

#[test]
fn an_unlinked_protected_file_stays_refused() {
    let lab = Lab::new();
    fs::write(lab.project().join("t3.json"), "{}").unwrap();
    let file = lab.look(ROOT, "t3.json").unwrap();
    let fh = lab.filter.open(file, OFlags::RDONLY.bits() as i32).unwrap();
    fs::remove_file(lab.project().join("t3.json")).unwrap();
    let changes = Changes {
        mode: Some(0o777),
        ..Changes::default()
    };
    assert_eq!(
        lab.filter.setattr(file, &changes, None).err(),
        Some(Errno::PERM)
    );
    assert_eq!(
        lab.filter.setattr(file, &changes, Some(fh)).err(),
        Some(Errno::PERM)
    );
}

/// The mount's `.git` is the bot's git directory; the project's is never reached.
#[test]
fn the_root_git_is_the_bot_s() {
    let lab = Lab::new();
    assert_eq!(lab.look(ROOT, ".git").unwrap(), GIT_ROOT);
    let config = lab.look(GIT_ROOT, "config").unwrap();
    let fh = lab.filter.open(config, OFlags::RDWR.bits() as i32).unwrap();
    assert_eq!(lab.filter.read(fh, 0, 64).unwrap(), b"bot\n");
    lab.filter.write(fh, 0, b"BOT\n").unwrap();
    assert_eq!(fs::read(lab.git().join("config")).unwrap(), b"BOT\n");
    assert_eq!(
        fs::read(lab.project().join(".git/config")).unwrap(),
        b"owner\n"
    );
    for refused in [
        lab.filter.unlink(ROOT, OsStr::new(".git"), true),
        lab.filter.mkdir(ROOT, OsStr::new(".git"), 0o755).map(drop),
        lab.filter.rename(
            ROOT,
            OsStr::new(".git"),
            ROOT,
            OsStr::new("x"),
            false,
            false,
        ),
        lab.filter
            .symlink(ROOT, OsStr::new(".git"), Path::new("/"))
            .map(drop),
    ] {
        assert_eq!(refused, Err(Errno::PERM));
    }
}

#[test]
fn a_move_between_the_two_folders_is_refused_as_another_filesystem() {
    let lab = Lab::new();
    lab.create(ROOT, "f").unwrap();
    assert_eq!(
        lab.filter.rename(
            ROOT,
            OsStr::new("f"),
            GIT_ROOT,
            OsStr::new("f"),
            false,
            false
        ),
        Err(Errno::XDEV)
    );
    let config = lab.look(GIT_ROOT, "config").unwrap();
    assert_eq!(
        lab.filter.link(config, ROOT, OsStr::new("c")).map(drop),
        Err(Errno::XDEV)
    );
}

/// The policy's view of plain-folder repositories, from the disk: the entry that completes one is
/// refused, and nothing inside an existing one changes.
#[test]
fn a_plain_folder_repository_is_judged_from_the_disk() {
    let lab = Lab::new();
    let store = lab.project().join("store");
    for dir in ["objects", "refs"] {
        fs::create_dir_all(store.join(dir)).unwrap();
    }
    let s = lab.look(ROOT, "store").unwrap();
    assert_eq!(lab.create(s, "HEAD").err(), Some(Errno::PERM));
    assert_eq!(lab.create(s, "head").err(), Some(Errno::PERM));
    lab.create(s, "HEAD.lock").unwrap();
    fs::rename(store.join("HEAD.lock"), store.join("HEAD")).unwrap();
    assert_eq!(lab.create(s, "config").err(), Some(Errno::PERM));
    let objects = lab.look(s, "objects").unwrap();
    assert_eq!(lab.create(objects, "x").err(), Some(Errno::PERM));
    assert_eq!(
        lab.filter.rename(
            ROOT,
            OsStr::new("store"),
            ROOT,
            OsStr::new("s2"),
            false,
            false
        ),
        Err(Errno::PERM)
    );
}

/// M2: the walk below a folder being moved stops at its bound.
#[test]
fn the_walk_below_a_moved_folder_fails_past_its_bound() {
    let lab = Lab::new();
    let big = lab.project().join("big/deep");
    fs::create_dir_all(&big).unwrap();
    for i in 0..crate::limits::WALK_ENTRIES {
        fs::write(big.join(i.to_string()), "").unwrap();
    }
    lab.look(ROOT, "big").unwrap();
    assert_eq!(
        lab.filter.rename(
            ROOT,
            OsStr::new("big"),
            ROOT,
            OsStr::new("big2"),
            false,
            false
        ),
        Err(Errno::XDEV),
        "the folder, its child and the entries below are one past the bound"
    );
    fs::remove_file(big.join("0")).unwrap();
    lab.filter
        .rename(
            ROOT,
            OsStr::new("big"),
            ROOT,
            OsStr::new("big2"),
            false,
            false,
        )
        .unwrap();
}

/// D4: the bot can undo a mode change it made on a folder. A folder no one can search is no
/// repository to git, which runs as the same user, so its own names count as absent then; once
/// it can be searched again, nothing inside a repository changes.
#[test]
fn a_folder_the_bot_locked_can_be_unlocked() {
    let lab = Lab::new();
    let chmod = |node, bits| {
        lab.filter.setattr(
            node,
            &Changes {
                mode: Some(bits),
                ..Changes::default()
            },
            None,
        )
    };
    let d = lab.filter.mkdir(ROOT, OsStr::new("d"), 0o755).unwrap().node;
    lab.create(d, "f").unwrap();
    chmod(d, 0o000).unwrap();
    let unlocked = chmod(d, 0o755).map(drop);
    if unlocked.is_err() {
        fs::set_permissions(lab.project().join("d"), fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert_eq!(unlocked, Ok(()));
    lab.filter.unlink(d, OsStr::new("f"), false).unwrap();
    lab.filter.unlink(ROOT, OsStr::new("d"), true).unwrap();
    assert!(!lab.project().join("d").exists());

    // A folder first met while locked counts as casefold, so read-only; unlocked, it is plain.
    let locked = lab.project().join("locked");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let l = lab.look(ROOT, "locked").unwrap();
    let unlocked = chmod(l, 0o755).map(drop);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(unlocked, Ok(()));
    assert_eq!(lab.create(l, "f").err(), None);

    // A repository the owner hid the same way: the mode change shows it again, and nothing
    // inside it changes then.
    let store = lab.project().join("store");
    for dir in ["objects", "refs"] {
        fs::create_dir_all(store.join(dir)).unwrap();
    }
    fs::write(store.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    let s = lab.look(ROOT, "store").unwrap();
    fs::set_permissions(&store, fs::Permissions::from_mode(0o000)).unwrap();
    let shown = chmod(s, 0o755).map(drop);
    fs::set_permissions(&store, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(shown, Ok(()));
    assert_eq!(lab.create(s, "config").err(), Some(Errno::PERM));
    assert_eq!(chmod(s, 0o700).err(), Some(Errno::PERM));
}

/// D3: in the root, `.git` in any other letter case does not exist for the bot. On a filesystem
/// that ignores case without the casefold flag (XFS made with `-n version=ci`), `.GIT` would reach
/// the project's own `.git`; here it is an owner's folder of that name.
#[test]
fn other_cases_of_git_in_the_root_do_not_exist() {
    let lab = Lab::new();
    fs::create_dir(lab.project().join(".GIT")).unwrap();
    fs::write(lab.project().join(".GIT/config"), "owner\n").unwrap();
    lab.create(ROOT, "a").unwrap();
    for name in [".GIT", ".Git", ".gIT"] {
        assert_eq!(lab.look(ROOT, name).err(), Some(Errno::NOENT), "{name}");
        assert!(lab.create(ROOT, name).is_err(), "{name}");
        assert!(
            lab.filter.mkdir(ROOT, OsStr::new(name), 0o755).is_err(),
            "{name}"
        );
        assert!(
            lab.filter
                .rename(ROOT, OsStr::new("a"), ROOT, OsStr::new(name), false, false)
                .is_err(),
            "{name}"
        );
        assert!(
            lab.filter.unlink(ROOT, OsStr::new(name), true).is_err(),
            "{name}"
        );
    }
    assert_eq!(listed(&lab, ROOT), [".git", "a"]);
    assert!(lab.project().join(".GIT/config").is_file());
    // Below the root, such a name is judged by the policy as before.
    let d = lab.filter.mkdir(ROOT, OsStr::new("d"), 0o755).unwrap().node;
    assert_eq!(
        lab.filter.mkdir(d, OsStr::new(".GIT"), 0o755).err(),
        Some(Errno::PERM)
    );
}

/// D2: a folder whose flags the daemon cannot read when it first meets it may ignore letter
/// case, so its names do not change through the mount.
#[test]
fn a_folder_whose_flags_cannot_be_read_counts_as_casefold() {
    let lab = Lab::new();
    let d = lab.project().join("d");
    fs::create_dir(&d).unwrap();
    fs::set_permissions(&d, fs::Permissions::from_mode(0o300)).unwrap();
    let node = lab.look(ROOT, "d").unwrap();
    let made = lab.create(node, "f").map(drop);
    fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(made, Err(Errno::ROFS));
    assert!(!d.join("f").exists());
}

/// D1: `HEAD` in the bot's git directory is stored under [`STORED_HEAD`] at every depth, the mount
/// shows it as `HEAD`, and the stored name does not exist for the bot.
#[test]
fn head_in_the_bot_s_git_is_stored_under_another_name() {
    let lab = Lab::new();
    let (head, fh) = lab.create(GIT_ROOT, "HEAD").unwrap();
    lab.filter.write(fh, 0, b"ref: refs/heads/main\n").unwrap();
    let x = lab
        .filter
        .mkdir(GIT_ROOT, OsStr::new("x"), 0o755)
        .unwrap()
        .node;
    lab.create(x, "HEAD.lock").unwrap();
    lab.filter
        .rename(
            x,
            OsStr::new("HEAD.lock"),
            x,
            OsStr::new("HEAD"),
            false,
            false,
        )
        .unwrap();
    let g = lab.git();
    assert!(!g.join("HEAD").exists() && !g.join("x/HEAD").exists());
    assert_eq!(
        fs::read(g.join(STORED_HEAD)).unwrap(),
        b"ref: refs/heads/main\n"
    );
    assert!(g.join("x").join(STORED_HEAD).is_file());
    assert_eq!(lab.look(GIT_ROOT, "HEAD").unwrap(), head);
    assert_eq!(lab.paths(head), [p("HEAD")]);

    let stored = OsStr::new(STORED_HEAD);
    assert_eq!(lab.look(GIT_ROOT, STORED_HEAD).err(), Some(Errno::NOENT));
    assert!(lab.create(x, STORED_HEAD).is_err());
    assert!(lab.filter.mkdir(GIT_ROOT, stored, 0o755).is_err());
    assert!(
        lab.filter
            .rename(GIT_ROOT, OsStr::new("HEAD"), GIT_ROOT, stored, false, false)
            .is_err()
    );
    let config = lab.look(GIT_ROOT, "config").unwrap();
    assert!(lab.filter.link(config, x, stored).is_err());
    assert_eq!(listed(&lab, GIT_ROOT), ["HEAD", "config", "x"]);
    assert_eq!(listed(&lab, x), ["HEAD"]);

    lab.filter.unlink(x, OsStr::new("HEAD"), false).unwrap();
    assert!(!g.join("x").join(STORED_HEAD).exists());
    // A folder named `HEAD`, and what is below it.
    let folder = lab.filter.mkdir(x, OsStr::new("HEAD"), 0o755).unwrap().node;
    let (file, fh) = lab.create(folder, "f").unwrap();
    lab.filter.write(fh, 0, b"f").unwrap();
    assert_eq!(lab.paths(file), [p("x/HEAD/f")]);
    assert_eq!(
        fs::read(g.join("x").join(STORED_HEAD).join("f")).unwrap(),
        b"f"
    );
    // In the project, `HEAD` is a name like any other.
    lab.create(ROOT, "HEAD").unwrap();
    assert!(lab.project().join("HEAD").is_file());
}

/// The names a folder node lists, without `.` and `..`, sorted.
fn listed(lab: &Lab, node: NodeId) -> Vec<String> {
    let fh = lab.filter.opendir(node).unwrap();
    let mut names = Vec::new();
    lab.filter
        .readdir(fh, 0, |entry, _, _| {
            names.push(entry.name.to_string_lossy().into_owned());
            false
        })
        .unwrap();
    lab.filter.release(fh);
    names.retain(|n| n != "." && n != "..");
    names.sort();
    names
}
