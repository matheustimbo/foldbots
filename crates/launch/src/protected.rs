//! The settings' `protect` paths as the project holds them at the start. The filter judges a
//! write by the path the bot names and follows no link, while the kernel inside the jail follows
//! every link the owner left: a protected name that is a symbolic link, a folder above one that
//! is, or a protected file with a second hard link, leads the bot's write to a file the filter
//! does not protect. So the start stops when any of them is present.
//!
//! The walk opens the project once, through no link on the way to it, and goes down one name at a time from that descriptor
//! (`openat` with `O_PATH | O_NOFOLLOW`, then `fstat` on what it opened), so no other process on
//! the host can swap a folder for a link between two names. A path that does not exist yet
//! passes: the filter refuses to create it. What changes after the walk, by anything other than
//! the bot, is the caller's.

use std::os::fd::{AsFd, OwnedFd};
use std::path::Path;

use rustix::fs::{CWD, Dir, FileType, Mode, OFlags, ResolveFlags, fstat, openat, openat2};
use rustix::io::Errno;

use crate::owner::{Error, error};

/// How many entries the walk reads below protected folders, all of them together. An engine's
/// folder holds its settings, commands and a few caches: tens of files, a few hundred at most.
/// Past this the start stops rather than leave the rest unchecked.
pub const ENTRIES: usize = 10_000;

/// How many folders deep the walk goes, the protected path's own included: the filter judges no
/// deeper path.
pub const DEPTH: usize = gitfilter::limits::PATH_DEPTH;

/// Stops the start when a `protect` path of `project`, a folder on its way, or anything below a
/// protected folder is a symbolic link, or a file there that is not a folder has more than one hard link.
pub fn check(project: &Path, protect: &[String]) -> Result<(), Error> {
    let root = openat2(
        CWD,
        project,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS,
    )
    .map_err(|e| error!("cannot open the project {}: {e}", project.display()))?;
    let mut walk = Walk { seen: 0 };
    for path in protect {
        walk.path(&root, path)?;
    }
    Ok(())
}

struct Walk {
    seen: usize,
}

impl Walk {
    fn path(&mut self, root: &OwnedFd, path: &str) -> Result<(), Error> {
        let mut folder: Option<OwnedFd> = None;
        let mut shown = String::new();
        let mut names = path.split('/').peekable();
        let mut depth = 0;
        while let Some(name) = names.next() {
            if !shown.is_empty() {
                shown.push('/');
            }
            shown.push_str(name);
            depth += 1;
            let at = folder.as_ref().unwrap_or(root);
            let Some(node) = node(at, name, path, &shown)? else {
                return Ok(());
            };
            match node {
                Node::Folder(fd) if names.peek().is_none() => {
                    return self.below(&fd, path, &shown, depth);
                }
                Node::Folder(fd) => folder = Some(fd),
                // Nothing can be below a file: the path cannot exist.
                Node::Other => return Ok(()),
            }
        }
        Ok(())
    }

    /// Everything below the protected folder `fd`, at `shown` in the project.
    fn below(&mut self, fd: &OwnedFd, path: &str, shown: &str, depth: usize) -> Result<(), Error> {
        if depth >= DEPTH {
            return Err(error!(
                "protect names {path:?}, and {shown:?} in the project is {DEPTH} folders deep or \
                 more, past what the launcher checks for links. Protect a shorter path"
            ));
        }
        let mut entries =
            Dir::read_from(fd).map_err(|e| error!("cannot list {shown:?} in the project: {e}"))?;
        while let Some(entry) = entries.read() {
            let entry = entry.map_err(|e| error!("cannot list {shown:?} in the project: {e}"))?;
            let name = entry.file_name().to_string_lossy();
            if name == "." || name == ".." {
                continue;
            }
            self.seen += 1;
            if self.seen > ENTRIES {
                return Err(error!(
                    "protect names {path:?}: the protected folders hold more than {ENTRIES} \
                     entries, past what the launcher checks for links. Protect narrower paths"
                ));
            }
            let inner = format!("{shown}/{name}");
            let dir = entries
                .fd()
                .map_err(|e| error!("cannot list {shown:?} in the project: {e}"))?;
            if let Some(Node::Folder(child)) = node(&dir, entry.file_name(), path, &inner)? {
                self.below(&child, path, &inner, depth + 1)?;
            }
        }
        Ok(())
    }
}

/// Opens `name` in the folder `at` without following it. `None` when it does not exist.
fn node<P: rustix::path::Arg>(
    at: &impl AsFd,
    name: P,
    path: &str,
    shown: &str,
) -> Result<Option<Node>, Error> {
    let cannot = |e: Errno| error!("cannot check {shown:?} in the project: {e}");
    let fd = match openat(
        at,
        name,
        OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return Ok(None),
        Err(e) => return Err(cannot(e)),
    };
    let stat = fstat(&fd).map_err(cannot)?;
    match FileType::from_raw_mode(stat.st_mode) {
        FileType::Symlink => Err(error!(
            "protect names {path:?}, and {shown:?} in the project is a symbolic link: the \
                 filter judges the path and the kernel follows the link, so the bot would write \
                 what it leads to. Replace the link with what it leads to, or protect that"
        )),
        // Any file that is not a folder: a second name of a FIFO or a device also lets the bot
        // change its times through that name.
        kind if kind != FileType::Directory && stat.st_nlink > 1 => Err(error!(
            "protect names {path:?}, and {shown:?} in the project is a file with {} hard \
                 links: the bot would write it through another name. Give it one name",
            stat.st_nlink
        )),
        FileType::Directory => openat(
            &fd,
            ".",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map(|fd| Some(Node::Folder(fd)))
        .map_err(cannot),
        _ => Ok(Some(Node::Other)),
    }
}

enum Node {
    Folder(OwnedFd),
    Other,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    use super::{ENTRIES, check};

    fn protect(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|p| (*p).to_owned()).collect()
    }

    fn refused(project: &Path, paths: &[&str]) -> String {
        check(project, &protect(paths)).unwrap_err().0
    }

    /// An engine's file and folder with plain files, and paths that do not exist yet, pass.
    #[test]
    fn plain_files_folders_and_missing_paths_pass() {
        let lab = tempfile::tempdir().unwrap();
        let p = lab.path();
        fs::write(p.join("t3.json"), "{}").unwrap();
        fs::create_dir_all(p.join(".engine/deep")).unwrap();
        fs::write(p.join(".engine/deep/settings.json"), "{}").unwrap();
        // A link elsewhere in the project, apart from every protected path, is the bot's to use.
        symlink("t3.json", p.join("other.json")).unwrap();
        let paths = [
            "t3.json",
            ".engine",
            "missing.json",
            "missing/below",
            "t3.json/below",
        ];
        check(p, &protect(&paths)).unwrap();
    }

    #[test]
    fn a_symbolic_link_at_a_protected_path_stops_the_start() {
        let lab = tempfile::tempdir().unwrap();
        let p = lab.path();
        fs::write(p.join("target.json"), "{}").unwrap();
        symlink("target.json", p.join("t3.json")).unwrap();
        let error = refused(p, &["t3.json"]);
        assert!(
            error.contains("\"t3.json\" in the project is a symbolic link"),
            "{error}"
        );
        // A link that leads nowhere is a link all the same: the bot could create its target.
        symlink("nowhere", p.join("dangling")).unwrap();
        assert!(refused(p, &["dangling"]).contains("symbolic link"));
    }

    /// The project is walked where its path says, and not where a link put on its way leads.
    #[test]
    fn a_symbolic_link_above_the_project_stops_the_start() {
        let lab = tempfile::tempdir().unwrap();
        let p = lab.path().canonicalize().unwrap();
        fs::create_dir_all(p.join("real/project")).unwrap();
        symlink("real", p.join("above")).unwrap();
        check(&p.join("real/project"), &protect(&["t3.json"])).unwrap();
        let error = refused(&p.join("above/project"), &["t3.json"]);
        assert!(error.contains("cannot open the project"), "{error}");
    }

    #[test]
    fn a_symbolic_link_above_a_protected_path_stops_the_start() {
        let lab = tempfile::tempdir().unwrap();
        let p = lab.path();
        fs::create_dir_all(p.join("real/cfg")).unwrap();
        fs::write(p.join("real/cfg/t3.json"), "{}").unwrap();
        symlink("real", p.join("a")).unwrap();
        let error = refused(p, &["a/cfg/t3.json"]);
        assert!(
            error.contains("\"a\" in the project is a symbolic link"),
            "{error}"
        );
        fs::create_dir(p.join("b")).unwrap();
        symlink("../real/cfg", p.join("b/cfg")).unwrap();
        let error = refused(p, &["b/cfg/t3.json"]);
        assert!(
            error.contains("\"b/cfg\" in the project is a symbolic link"),
            "{error}"
        );
    }

    #[test]
    fn a_symbolic_link_below_a_protected_folder_stops_the_start() {
        let lab = tempfile::tempdir().unwrap();
        let p = lab.path();
        fs::create_dir_all(p.join(".engine/a/b")).unwrap();
        fs::write(p.join("elsewhere.json"), "{}").unwrap();
        symlink(
            "../../../elsewhere.json",
            p.join(".engine/a/b/settings.json"),
        )
        .unwrap();
        let error = refused(p, &[".engine"]);
        assert!(
            error.contains("\".engine/a/b/settings.json\" in the project is a symbolic link"),
            "{error}"
        );
    }

    #[test]
    fn a_protected_file_with_a_second_hard_link_stops_the_start() {
        let lab = tempfile::tempdir().unwrap();
        let p = lab.path();
        fs::write(p.join("t3.json"), "{}").unwrap();
        fs::hard_link(p.join("t3.json"), p.join("alias.json")).unwrap();
        let error = refused(p, &["t3.json"]);
        assert!(
            error.contains("\"t3.json\" in the project is a file with 2 hard links"),
            "{error}"
        );
        fs::create_dir(p.join(".engine")).unwrap();
        fs::write(p.join(".engine/settings.json"), "{}").unwrap();
        fs::hard_link(p.join(".engine/settings.json"), p.join("alias2.json")).unwrap();
        let error = refused(p, &[".engine"]);
        assert!(
            error.contains("\".engine/settings.json\" in the project is a file with 2 hard links"),
            "{error}"
        );
    }

    /// A second name counts for a file that is not a regular one too: the bot could change a
    /// protected FIFO's times through the other name.
    #[test]
    fn a_protected_fifo_with_a_second_hard_link_stops_the_start() {
        let lab = tempfile::tempdir().unwrap();
        let p = lab.path();
        let made = std::process::Command::new("mkfifo")
            .arg(p.join("t3.json"))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .status()
            .unwrap();
        assert!(made.success());
        check(p, &["t3.json".to_owned()]).unwrap();
        fs::hard_link(p.join("t3.json"), p.join("alias.fifo")).unwrap();
        let error = refused(p, &["t3.json"]);
        assert!(
            error.contains("\"t3.json\" in the project is a file with 2 hard links"),
            "{error}"
        );
    }

    /// Past [`ENTRIES`] entries below the protected folders, all of them together, the start
    /// stops; at the bound it goes on.
    #[test]
    fn protected_folders_past_the_bound_stop_the_start() {
        let lab = tempfile::tempdir().unwrap();
        let p = lab.path();
        for (folder, count) in [("a", ENTRIES / 2), ("b", ENTRIES - ENTRIES / 2)] {
            fs::create_dir(p.join(folder)).unwrap();
            for i in 0..count {
                fs::write(p.join(folder).join(i.to_string()), "").unwrap();
            }
        }
        check(p, &protect(&["a", "b"])).unwrap();
        fs::write(p.join("b/one-more"), "").unwrap();
        let error = refused(p, &["a", "b"]);
        assert!(
            error.contains(&format!("more than {ENTRIES} entries")),
            "{error}"
        );
    }

    #[test]
    fn a_protected_folder_too_deep_stops_the_start() {
        let lab = tempfile::tempdir().unwrap();
        let p = lab.path();
        let mut deep = p.to_path_buf();
        for _ in 0..super::DEPTH {
            deep.push("d");
        }
        fs::create_dir_all(&deep).unwrap();
        let error = refused(p, &["d"]);
        assert!(error.contains("folders deep"), "{error}");
    }
}
