//! The programs the launcher runs, the search path its chain runs with, and where each may live.
//!
//! A program of the chain runs outside the jail, and the filter and `fusermount3` hold
//! `CAP_SYS_ADMIN` in the launcher's namespace. A program the bot could replace, or one found
//! through a search path the bot could write, would run there. So:
//!
//! - The search path is fixed by the settings, never the caller's: absolute folders at or below
//!   the system's folders ([`jail::SYSTEM`]), which only root changes on a sound host.
//! - `fusermount3` is named by an absolute path below those folders, or found in that search
//!   path, and handed to the filter as `FUSERMOUNT_PATH`, so the filter never searches for it.
//! - Every tool is named as it resolves, and sits apart from every folder the bot writes or the
//!   jail shows: not in, below or above the project, the launcher's folder, the state, the
//!   socket's folder or a read-only path.
//! - The tool and every folder above it belong to root or to the launcher's own user, and none
//!   is writable by anyone else, but for a folder of root's with the sticky bit, such as `/tmp`,
//!   where no other user can move what the launcher's user made. A developer's build folder in
//!   the home passes; one the bot could write does not, by the rule before.
//! - In a user namespace other than the host's, the kernel shows the files of every user the
//!   namespace does not map, root's among them, as owned by its overflow user. The launcher
//!   cannot tell root from another unmapped user there, and takes the overflow user as root.
//!   A caller that runs the launcher in such a namespace trusts every unmapped user's files.

use std::ffi::OsString;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

use crate::owner::{Error, error};

/// The search path when the settings name none.
pub const DEFAULT_PATH: [&str; 3] = ["/usr/local/bin", "/usr/bin", "/bin"];

/// The FUSE mount helper the filter runs.
pub const FUSERMOUNT: &str = "fusermount3";

/// The programs the launcher runs, by absolute paths.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tools {
    pub bwrap: PathBuf,
    pub gitfilter: PathBuf,
    /// The jail's entry program, bound read-only into the jail unless the jail shows it already.
    pub entry: PathBuf,
    pub git: PathBuf,
    /// The FUSE mount helper. The first `fusermount3` in the settings' search path when absent.
    #[serde(default)]
    pub fusermount: Option<PathBuf>,
}

pub fn default_path() -> Vec<PathBuf> {
    DEFAULT_PATH.iter().map(PathBuf::from).collect()
}

/// `path` as a `PATH` value.
pub fn joined(path: &[PathBuf]) -> OsString {
    let mut out = OsString::new();
    for (at, folder) in path.iter().enumerate() {
        if at > 0 {
            out.push(":");
        }
        out.push(folder);
    }
    out
}

/// Whether `path` is one of the system's folders or below one, by its components.
fn in_system(path: &Path) -> bool {
    jail::SYSTEM.iter().any(|folder| path.starts_with(folder))
}

/// Each folder of the search path is absolute, has no `.` or `..`, holds no `:`, and is in the
/// system's folders.
pub fn check_path(path: &[PathBuf]) -> Result<(), Error> {
    if path.is_empty() {
        return Err(error!("the search path is empty"));
    }
    for folder in path {
        let plain = folder
            .components()
            .all(|c| matches!(c, Component::RootDir | Component::Normal(_)));
        let colon = folder.as_os_str().as_encoded_bytes().contains(&b':');
        if !folder.is_absolute() || !plain || colon || !in_system(folder) {
            return Err(error!(
                "the search path's folder {} must be absolute, plain, and at or below one of {:?}",
                folder.display(),
                jail::SYSTEM
            ));
        }
    }
    Ok(())
}

impl Tools {
    /// The FUSE mount helper: the settings' own, or the first `fusermount3` in `path` that is a
    /// file. Below the system's folders either way.
    pub fn fusermount(&self, path: &[PathBuf]) -> Result<PathBuf, Error> {
        let found = match &self.fusermount {
            Some(named) => named.clone(),
            None => path
                .iter()
                .map(|folder| folder.join(FUSERMOUNT))
                .find(|candidate| candidate.is_file())
                .ok_or_else(|| {
                    error!(
                        "no {FUSERMOUNT} in the search path {}",
                        joined(path).to_string_lossy()
                    )
                })?,
        };
        let real = found
            .canonicalize()
            .map_err(|e| error!("cannot resolve {}: {e}", found.display()))?;
        if !in_system(&real) {
            return Err(error!(
                "{} resolves to {}, which is not below one of {:?}",
                found.display(),
                real.display(),
                jail::SYSTEM
            ));
        }
        Ok(real)
    }

    /// Every tool, the mount helper resolved from `path`, against the rules of this module.
    /// `places` are the folders the bot writes or the jail shows, as they resolve.
    pub fn check(&self, path: &[PathBuf], places: &[PathBuf]) -> Result<(), Error> {
        let fusermount = self.fusermount(path)?;
        let tools = [
            ("bwrap", self.bwrap.as_path()),
            ("gitfilter", &self.gitfilter),
            ("entry", &self.entry),
            ("git", &self.git),
            ("fusermount", &fusermount),
        ];
        for (what, tool) in tools {
            trusted(what, tool, places)?;
        }
        Ok(())
    }
}

fn trusted(what: &str, tool: &Path, places: &[PathBuf]) -> Result<(), Error> {
    let real = tool
        .canonicalize()
        .map_err(|e| error!("the tool {what} at {}: {e}", tool.display()))?;
    if real != tool {
        return Err(error!(
            "the tool {what} must be named as it resolves: {} is {}",
            tool.display(),
            real.display()
        ));
    }
    if let Some(place) = places
        .iter()
        .find(|place| tool.starts_with(place) || place.starts_with(tool))
    {
        return Err(error!(
            "the tool {what} at {} is in, below or above {}, which the bot writes or the jail \
             shows",
            tool.display(),
            place.display()
        ));
    }
    let me = rustix::process::geteuid().as_raw();
    let root = unmapped_root()?;
    for at in tool.ancestors() {
        let meta = std::fs::symlink_metadata(at)
            .map_err(|e| error!("the tool {what}: {}: {e}", at.display()))?;
        let owner_ok = meta.uid() == 0 || meta.uid() == me || Some(meta.uid()) == root;
        let sticky_root = meta.is_dir() && meta.uid() == 0 && meta.mode() & 0o1000 != 0;
        let others_write = meta.mode() & 0o022 != 0 && !sticky_root;
        if !owner_ok || others_write {
            return Err(error!(
                "the tool {what} at {}: {} belongs to another user or others can write it",
                tool.display(),
                at.display()
            ));
        }
    }
    Ok(())
}

/// The user root's files show as here when this process's user namespace does not map root:
/// the kernel's overflow user, in any namespace but the host's, whose `uid_map` maps every user
/// to itself.
fn unmapped_root() -> Result<Option<u32>, Error> {
    let read =
        |file: &str| std::fs::read_to_string(file).map_err(|e| error!("cannot read {file}: {e}"));
    let map = read("/proc/self/uid_map")?;
    let host = map.split_whitespace().collect::<Vec<_>>() == ["0", "0", "4294967295"];
    if host {
        return Ok(None);
    }
    let overflow = read("/proc/sys/kernel/overflowuid")?;
    overflow
        .trim()
        .parse()
        .map(Some)
        .map_err(|_| error!("the overflow user {overflow:?} is not a number"))
}

#[cfg(test)]
mod tests;
