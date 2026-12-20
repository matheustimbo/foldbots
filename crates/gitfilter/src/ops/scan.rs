//! What the policy needs to know about the disk, read beneath the project root.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

use rustix::fs::{Dir, FileType, Mode, OFlags, Stat};
use rustix::io::Errno;

use crate::backing::{
    Root, casefolded, is_repository, is_repository_to_a_mode_change, open_in, repo_names, stat_in,
};
use crate::limits::WALK_ENTRIES;
use crate::policy::{Found, Name, ProjectPath, RepoNames};

/// Whether a folder on the way to `path`, the root included, or `path` itself when it is a
/// folder, is a repository to git; and which of git's names the folder holding `path` has. A
/// folder on the way that is gone ends the walk: a folder that is not there is no repository.
/// `mode_alone`: the request changes `path`'s mode and nothing else
/// ([`is_repository_to_a_mode_change`]).
pub fn found(root: &Root, path: &ProjectPath, mode_alone: bool) -> Result<Found, Errno> {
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
        Ok(entry) if mode_alone => found.in_repository |= is_repository_to_a_mode_change(&entry),
        Ok(entry) => found.in_repository |= is_repository(&entry),
        Err(Errno::NOENT | Errno::NOTDIR | Errno::LOOP) => {}
        Err(err) => return Err(err),
    }
    Ok(found)
}

/// Whether the folder at `path` holds, at any depth, an entry named `.git`, a folder git takes as
/// a repository, or a non-ASCII name in a case-insensitive folder. Symlinks are not followed. A
/// folder's repository names are read from its listing, in any ASCII letter case, so a folder that
/// can be read but not searched still shows them.
/// Past [`WALK_ENTRIES`] entries, or below [`crate::limits::PATH_DEPTH`] folders, the answer is
/// `EXDEV`, as is a folder on another filesystem; a folder that cannot be read, or an entry the
/// listing gives no type for and that cannot be looked at, fails the walk.
pub fn holds_repository(root: &Root, path: &ProjectPath) -> Result<bool, Errno> {
    let mut pending = vec![path.clone()];
    let mut seen = 0usize;
    while let Some(path) = pending.pop() {
        let fd = root.open(
            &path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NONBLOCK,
            Mode::empty(),
        )?;
        let fold = casefolded(&fd);
        let mut names = RepoNames::default();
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
            names = names.with(&name);
            if is_folder(entry.file_type(), || stat_in(&dir.fd()?, &name))? {
                let below = path.join(&name);
                if !below.fits() {
                    return Err(Errno::XDEV);
                }
                pending.push(below);
            }
        }
        if names.is_repository() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a listed entry of type `kind` is a folder, asking `stat` when the listing does not
/// say.
fn is_folder(kind: FileType, stat: impl FnOnce() -> Result<Stat, Errno>) -> Result<bool, Errno> {
    Ok(match kind {
        FileType::Directory => true,
        FileType::Unknown => FileType::from_raw_mode(stat()?.st_mode) == FileType::Directory,
        _ => false,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// D6: an entry the listing gives no type for, and that cannot be looked at, fails the walk
    /// rather than counting as no folder.
    #[test]
    fn an_entry_of_unknown_type_that_cannot_be_looked_at_fails_the_walk() {
        assert_eq!(
            is_folder(FileType::Unknown, || Err(Errno::ACCESS)),
            Err(Errno::ACCESS)
        );
        assert_eq!(
            is_folder(FileType::Directory, || Err(Errno::ACCESS)),
            Ok(true)
        );
        assert_eq!(
            is_folder(FileType::RegularFile, || Err(Errno::ACCESS)),
            Ok(false)
        );
        let dir = tempfile::tempdir().unwrap();
        let stat = || rustix::fs::stat(dir.path());
        assert_eq!(is_folder(FileType::Unknown, stat), Ok(true));
    }
}
