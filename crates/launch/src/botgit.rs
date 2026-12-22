//! The bot's own git directory, made by the launcher in the filter's stored form.
//!
//! The launcher writes each file itself and never runs git on the folder: once the bot has had
//! the folder, its `config` may name any program, and git run there outside the jail would run
//! it. A folder that exists is the bot's and is left as it is.

use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

use gitfilter::STORED_HEAD;

use crate::owner::{Error, Head, Owner, error, plain_ref_name};

/// Where the jail shows the owner's `objects` folder, read-only. The bot's
/// `objects/info/alternates` names this path, which exists only inside the jail.
pub const OBJECTS_INSIDE: &str = "/run/foldbots/owner-objects";

/// Whether [`ensure`] made the folder or found it.
#[derive(Debug, PartialEq, Eq)]
pub enum Made {
    New,
    Kept,
}

/// Whether [`ensure`] would make the folder at `dir`, or why it would refuse. Makes nothing.
pub fn missing(dir: &Path, owner: Option<&Owner>) -> Result<bool, Error> {
    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.is_dir() => return Ok(false),
        Ok(_) => return Err(error!("{} is not a folder", dir.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(error!("cannot read {}: {e}", dir.display())),
    }
    if let Some(shared) = owner.and_then(|o| o.shared_index.as_ref()) {
        return Err(error!(
            "the owner's index is split (core.splitIndex), with its entries in {}. The bot's git \
             directory gets a copy of the index alone. Run `git update-index --no-split-index` \
             in the project first",
            shared.display()
        ));
    }
    Ok(true)
}

/// Makes the bot's git directory at `dir` unless it exists. From an owner's repository it holds
/// the owner's `HEAD` (as [`STORED_HEAD`]) and branch, a copy of the owner's index, and
/// alternates that name [`OBJECTS_INSIDE`]; for a project with no repository, an unborn `main`.
/// Its config sets `core.checkStat = minimal`, since the copied index holds the host's inode and
/// device numbers and the mount shows others. A split owner index is refused: its entries live in
/// a shared index that is not copied.
pub fn ensure(dir: &Path, owner: Option<&Owner>) -> Result<Made, Error> {
    if !missing(dir, owner)? {
        return Ok(Made::Kept);
    }
    let name = dir
        .file_name()
        .ok_or_else(|| error!("{} has no name", dir.display()))?;
    let building = dir.with_file_name(format!(".{}.building", name.to_string_lossy()));
    // A folder left by a launcher that died while building: the bot never had it.
    if fs::symlink_metadata(&building).is_ok() {
        fs::remove_dir_all(&building)
            .map_err(|e| error!("cannot remove {}: {e}", building.display()))?;
    }
    build(&building, owner).map_err(|e| error!("cannot make the bot's git directory: {e}"))?;
    fs::rename(&building, dir)
        .map_err(|e| error!("cannot move {} into place: {e}", building.display()))?;
    Ok(Made::New)
}

fn build(at: &Path, owner: Option<&Owner>) -> std::io::Result<()> {
    let mkdir = |path: &Path| DirBuilder::new().recursive(true).mode(0o700).create(path);
    mkdir(at)?;
    for folder in ["objects/info", "objects/pack", "refs/heads", "refs/tags"] {
        mkdir(&at.join(folder))?;
    }
    let sha256 = owner.is_some_and(|o| o.object_format == "sha256");
    let mut config = format!(
        "[core]\n\trepositoryformatversion = {}\n\tfilemode = true\n\tbare = false\n\tlogallrefupdates = true\n\tcheckStat = minimal\n",
        u8::from(sha256)
    );
    if sha256 {
        config.push_str("[extensions]\n\tobjectFormat = sha256\n");
    }
    fs::write(at.join("config"), config)?;
    let Some(owner) = owner else {
        return fs::write(at.join(STORED_HEAD), "ref: refs/heads/main\n");
    };
    fs::write(
        at.join("objects/info/alternates"),
        format!("{OBJECTS_INSIDE}\n"),
    )?;
    let head = match &owner.head {
        Head::Detached(commit) => format!("{commit}\n"),
        Head::Branch { name, commit } => {
            if !plain_ref_name(name) {
                return Err(std::io::Error::other(format!("the branch {name:?}")));
            }
            if let Some(commit) = commit {
                let file = at.join("refs/heads").join(name);
                if let Some(parent) = file.parent() {
                    mkdir(parent)?;
                }
                fs::write(file, format!("{commit}\n"))?;
            }
            format!("ref: refs/heads/{name}\n")
        }
    };
    fs::write(at.join(STORED_HEAD), head)?;
    if let Some(index) = &owner.index {
        fs::copy(index, at.join("index"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::fs;
    use std::path::PathBuf;

    use super::{Made, OBJECTS_INSIDE, ensure};
    use crate::owner::{Head, Owner};
    use gitfilter::STORED_HEAD;

    fn owner(lab: &std::path::Path, head: Head) -> Owner {
        let index = lab.join("owner-index");
        fs::write(&index, b"DIRC-bytes").unwrap();
        Owner {
            common_dir: lab.join("owner"),
            index: Some(index),
            head,
            object_format: "sha1".into(),
            shared_index: None,
        }
    }

    fn names(dir: &std::path::Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut pending = vec![dir.to_path_buf()];
        while let Some(at) = pending.pop() {
            for entry in fs::read_dir(&at).unwrap().flatten() {
                out.push(entry.path().strip_prefix(dir).unwrap().to_path_buf());
                if entry.file_type().unwrap().is_dir() {
                    pending.push(entry.path());
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn from_an_owner_it_holds_head_branch_index_and_alternates_in_stored_form() {
        let lab = tempfile::tempdir().unwrap();
        let dir = lab.path().join("git");
        let head = Head::Branch {
            name: "feat/x".into(),
            commit: Some("a".repeat(40)),
        };
        assert_eq!(
            ensure(&dir, Some(&owner(lab.path(), head))).unwrap(),
            Made::New
        );
        let read = |p: &str| fs::read_to_string(dir.join(p)).unwrap();
        assert_eq!(read(STORED_HEAD), "ref: refs/heads/feat/x\n");
        assert_eq!(read("refs/heads/feat/x"), format!("{}\n", "a".repeat(40)));
        assert_eq!(
            read("objects/info/alternates"),
            format!("{OBJECTS_INSIDE}\n")
        );
        assert_eq!(read("index"), "DIRC-bytes");
        assert!(read("config").contains("checkStat = minimal"));
        assert!(
            names(&dir).iter().all(|p| p.file_name().unwrap() != "HEAD"),
            "no HEAD at any depth: {:?}",
            names(&dir)
        );
    }

    #[test]
    fn without_an_owner_it_is_an_unborn_main() {
        let lab = tempfile::tempdir().unwrap();
        let dir = lab.path().join("git");
        ensure(&dir, None).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join(STORED_HEAD)).unwrap(),
            "ref: refs/heads/main\n"
        );
        assert!(!dir.join("objects/info/alternates").exists());
    }

    #[test]
    fn a_folder_that_exists_is_left_as_the_bot_left_it() {
        let lab = tempfile::tempdir().unwrap();
        let dir = lab.path().join("git");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("config"), "[core]\n\tfsmonitor = /evil\n").unwrap();
        assert_eq!(ensure(&dir, None).unwrap(), Made::Kept);
        assert_eq!(
            fs::read_to_string(dir.join("config")).unwrap(),
            "[core]\n\tfsmonitor = /evil\n"
        );
    }

    #[test]
    fn a_split_owner_index_is_refused_and_leaves_nothing() {
        let lab = tempfile::tempdir().unwrap();
        let dir = lab.path().join("git");
        let mut split = owner(
            lab.path(),
            Head::Branch {
                name: "main".into(),
                commit: Some("a".repeat(40)),
            },
        );
        split.shared_index = Some(lab.path().join("owner/sharedindex.1234"));
        let error = ensure(&dir, Some(&split)).unwrap_err();
        assert!(error.0.contains("core.splitIndex"), "{error}");
        assert!(!dir.exists());
        assert!(!lab.path().join(".git.building").exists());
    }

    #[test]
    fn a_half_built_folder_is_replaced_and_a_bad_branch_refused() {
        let lab = tempfile::tempdir().unwrap();
        let dir = lab.path().join("git");
        fs::create_dir_all(lab.path().join(".git.building/junk")).unwrap();
        ensure(&dir, None).unwrap();
        assert!(!lab.path().join(".git.building").exists());
        let bad = Head::Branch {
            name: "../../escape".into(),
            commit: Some("b".repeat(40)),
        };
        let other = lab.path().join("other");
        assert!(ensure(&other, Some(&owner(lab.path(), bad))).is_err());
        assert!(!lab.path().join("escape").exists());
    }
}
