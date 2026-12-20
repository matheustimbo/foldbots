//! What the policy needs to know about the disk, read beneath the project root.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

use rustix::fs::{Dir, FileType, Mode, OFlags};
use rustix::io::Errno;

use crate::backing::{Root, casefolded, is_repository, open_in, repo_names, stat_in};
use crate::limits::WALK_ENTRIES;
use crate::policy::{Found, Name, ProjectPath};

/// Whether a folder on the way to `path`, the root included, or `path` itself when it is a
/// folder, is a repository to git; and which of git's names the folder holding `path` has. A
/// folder on the way that is gone ends the walk: a folder that is not there is no repository.
pub fn found(root: &Root, path: &ProjectPath) -> Result<Found, Errno> {
    let mut dir = root.open(
        &ProjectPath::root(),
        OFlags::PATH | OFlags::DIRECTORY,
        Mode::empty(),
    )?;
    let mut found = Found {
        in_repository: is_repository(&dir),
        siblings: Default::default(),
    };
    let Some((parent, name)) = path.split_last() else {
        return Ok(found);
    };
    for component in parent.components() {
        dir = match open_in(
            &dir,
            component,
            OFlags::PATH | OFlags::DIRECTORY,
            Mode::empty(),
        ) {
            Ok(next) => next,
            Err(Errno::NOENT | Errno::NOTDIR) => return Ok(found),
            Err(err) => return Err(err),
        };
        found.in_repository |= is_repository(&dir);
    }
    found.siblings = repo_names(&dir);
    match open_in(&dir, name, OFlags::PATH | OFlags::DIRECTORY, Mode::empty()) {
        Ok(entry) => found.in_repository |= is_repository(&entry),
        Err(Errno::NOENT | Errno::NOTDIR | Errno::LOOP) => {}
        Err(err) => return Err(err),
    }
    Ok(found)
}

/// Whether the folder at `path` holds, at any depth, an entry named `.git`, a folder git takes as
/// a repository, or a non-ASCII name in a case-insensitive folder. Symlinks are not followed.
/// Past [`WALK_ENTRIES`] entries the answer is `EXDEV`, as is a folder on another filesystem;
/// a folder that cannot be read fails the walk.
pub fn holds_repository(root: &Root, path: &ProjectPath) -> Result<bool, Errno> {
    let mut pending = vec![path.clone()];
    let mut seen = 0usize;
    while let Some(path) = pending.pop() {
        let fd = root.open(
            &path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NONBLOCK,
            Mode::empty(),
        )?;
        if is_repository(&fd) {
            return Ok(true);
        }
        let fold = casefolded(&fd);
        let mut dir = Dir::new(fd)?;
        while let Some(entry) = dir.read() {
            let entry = entry?;
            let bytes = entry.file_name().to_bytes();
            if bytes == b"." || bytes == b".." {
                continue;
            }
            seen += 1;
            if seen > WALK_ENTRIES {
                return Err(Errno::XDEV);
            }
            let name = Name::new(OsStr::from_bytes(bytes)).ok_or(Errno::IO)?;
            if name.is_git() || (fold && !name.is_ascii()) {
                return Ok(true);
            }
            let folder = match entry.file_type() {
                FileType::Directory => true,
                FileType::Unknown => stat_in(&dir.fd()?, &name)
                    .is_ok_and(|stat| FileType::from_raw_mode(stat.st_mode) == FileType::Directory),
                _ => false,
            };
            if folder {
                pending.push(path.join(&name));
            }
        }
    }
    Ok(false)
}
