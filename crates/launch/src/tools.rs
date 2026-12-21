//! The programs the launcher runs, the search path its chain runs with, and where each may live.
//!
//! A program of the chain runs outside the jail, and the filter and `fusermount3` hold
//! `CAP_SYS_ADMIN` in the launcher's namespace. A program the bot could replace, or one found
//! through a search path the bot could write, would run there. So:
//!
//! - The search path is fixed by the settings, never the caller's: absolute folders at or below
//!   the system's folders ([`jail::SYSTEM`]), which only root changes on a sound host.
//! - `fusermount3` is named by an absolute path that resolves below those folders, or found in
//!   that search path, and handed to the filter as `FUSERMOUNT_PATH`, so the filter never searches for it.
//! - Every tool is named as it resolves, and sits apart from every folder the bot writes or the
//!   jail shows: not in, below or above the project, the launcher's folder, the state, the
//!   socket's folder or a read-only path.
//! - Every tool and every folder of the search path is apart from those folders on disk too, as
//!   `mountinfo` shows: a bind mount can show a folder of the project under a path that is apart.
//!   The search path's folders are tested as they resolve, a folder not made yet by where the
//!   folder above it leads.
//! - The tool and every folder above it belong to root or to the launcher's own user, and none
//!   is writable by anyone else, but for a folder of root's with the sticky bit, such as `/tmp`,
//!   where no other user can move what the launcher's user made. A developer's build folder in
//!   the home passes; one the bot could write does not, by the rule before.
//! - A tool file of the launcher's own user has one name: a hard link elsewhere, where the bot
//!   may write, changes the same file. Root's files are not held to it (`e2fsck` and its other
//!   names in `/usr/bin` are one file), since only root changes them.
//! - Root is the id the host's root shows as here, measured, never uid 0 by itself: the owner of
//!   `/proc/sys/kernel/overflowuid`, a file of the host's root the kernel makes, read only after
//!   the same open file is found on procfs (its filesystem magic), or the start fails. Not from
//!   `uid_map`: that file maps ids of the parent namespace, so in a namespace inside another one
//!   (`1000 0 1` under `0 1000 1`) its outside id 0 is not the host's root (measured: the
//!   kernel sysctl file shows as 65534 at both depths, a `net` one as the namespace's root). In
//!   a user namespace that does not map the host's root, as under `unshare -r` (`0 1000 1`),
//!   root's files show as the kernel's overflow user, with those of every other unmapped user:
//!   the launcher cannot tell them apart there, so a caller that runs it in such a namespace
//!   trusts every unmapped user's files.
//! - No mount sits at or below a folder the bot writes (the state, the launcher's folder, the
//!   socket's folder) but the launcher's own mount point, none below the project, and none of
//!   those folders, the project, a tool nor a tool's folder is on an overlay or FUSE filesystem:
//!   the jail binds each such folder with what is mounted below it, so a bind or an overlay
//!   layer there shows a host folder, a tool's among them, where the bot writes, and one file
//!   can be bound from an overlay alone. A host whose root is an overlay, such as a container's,
//!   cannot run the launcher.
//!
//! Not guaranteed: a mount made on the host between this check and the jail's start. The check
//! reads `mountinfo` once, before the start; a mount made after it is not seen.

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
    in_any(path, jail::SYSTEM)
}

fn in_any<S: AsRef<Path>>(path: &Path, folders: &[S]) -> bool {
    folders.iter().any(|folder| path.starts_with(folder))
}

/// Each folder of the search path is absolute, has no `.` or `..`, holds no `:`, and is in the
/// system's folders.
pub fn check_path(path: &[PathBuf]) -> Result<(), Error> {
    check_path_in(path, jail::SYSTEM)
}

fn check_path_in<S: AsRef<Path> + std::fmt::Debug>(
    path: &[PathBuf],
    system: &[S],
) -> Result<(), Error> {
    if path.is_empty() {
        return Err(error!("the search path is empty"));
    }
    for folder in path {
        let plain = folder
            .components()
            .all(|c| matches!(c, Component::RootDir | Component::Normal(_)));
        let colon = folder.as_os_str().as_encoded_bytes().contains(&b':');
        if !folder.is_absolute() || !plain || colon || !in_any(folder, system) {
            return Err(error!(
                "the search path's folder {} must be absolute, plain, and at or below one of {:?}",
                folder.display(),
                system
            ));
        }
        let real = resolved(folder);
        if !in_any(&real, system) {
            return Err(error!(
                "the search path's folder {} resolves to {}, which is not at or below one of {:?}",
                folder.display(),
                real.display(),
                system
            ));
        }
    }
    Ok(())
}

/// `path` with its longest part that exists resolved: a folder not made yet is judged by where
/// the folder above it leads.
fn resolved(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut at = path;
    loop {
        if let Ok(real) = at.canonicalize() {
            return missing
                .iter()
                .rev()
                .fold(real, |real, part| real.join(part));
        }
        match (at.parent(), at.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name);
                at = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

impl Tools {
    /// The FUSE mount helper: the settings' own, or the first `fusermount3` in `path` that is a
    /// file. Below the system's folders either way.
    pub fn fusermount(&self, path: &[PathBuf]) -> Result<PathBuf, Error> {
        let found = match &self.fusermount {
            Some(named) if !named.is_absolute() => {
                return Err(error!(
                    "the mount helper {} is not an absolute path",
                    named.display()
                ));
            }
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
    /// `places` are the folders the bot writes or the jail shows, as they resolve; `bot` says
    /// which of them the bot writes.
    pub fn check(&self, path: &[PathBuf], places: &[PathBuf], bot: &Writes) -> Result<(), Error> {
        self.check_by(&crate::mounts::own_mountinfo()?, path, places, bot)
    }

    /// [`Tools::check`] by a `mountinfo` text.
    fn check_by(
        &self,
        info: &[u8],
        path: &[PathBuf],
        places: &[PathBuf],
        bot: &Writes,
    ) -> Result<(), Error> {
        for folder in path {
            apart_on_disk(info, "the search path's folder", &resolved(folder), places)?;
        }
        let fusermount = self.fusermount(path)?;
        let tools = [
            ("bwrap", self.bwrap.as_path()),
            ("gitfilter", &self.gitfilter),
            ("entry", &self.entry),
            ("git", &self.git),
            ("fusermount", &fusermount),
        ];
        let root = host_root()?;
        for (what, tool) in tools {
            if tool.is_dir() {
                return Err(error!(
                    "the tool {what} at {} is a folder, not a program",
                    tool.display()
                ));
            }
            trusted_by(info, root, what, tool, places)?;
        }
        let tools: Vec<&Path> = tools.iter().map(|(_, tool)| *tool).collect();
        bot.alone(info, &tools)
    }
}

/// The folders the bot writes, as they resolve: the state, the launcher's folder and the
/// socket's folder, which the jail or the filter shows with whatever is mounted below them, and
/// the project, through the filter.
pub struct Writes {
    pub places: Vec<PathBuf>,
    pub project: PathBuf,
    /// The launcher's own mount point, below its folder.
    pub own: PathBuf,
}

impl Writes {
    /// No mount at or below a place the bot writes but the launcher's own, none below the
    /// project, and neither those places, the project, a tool nor a tool's folder on an overlay
    /// or FUSE: a bind or a layer there can show a folder of the host, a tool's among them, where
    /// the bot writes, and the jail binds each place with what is below it. A tool is checked
    /// itself as well as its folder: one file can be bound from an overlay alone.
    fn alone(&self, info: &[u8], tools: &[&Path]) -> Result<(), Error> {
        let below_project = crate::mounts::points_within(info, &self.project)
            .into_iter()
            .filter(|point| *point != self.project);
        let within = self
            .places
            .iter()
            .flat_map(|place| crate::mounts::points_within(info, place))
            .chain(below_project)
            .find(|point| *point != self.own);
        if let Some(point) = within {
            return Err(error!(
                "a mount at {} is at or below a folder the bot writes: it can show a folder of \
                 the host there",
                point.display()
            ));
        }
        let places = self
            .places
            .iter()
            .chain([&self.project])
            .map(PathBuf::as_path);
        let folders = tools.iter().filter_map(|tool| tool.parent());
        for folder in places.chain(tools.iter().copied()).chain(folders) {
            if let Some(kind) = crate::mounts::layered(info, folder) {
                return Err(error!(
                    "{} is on a {kind} filesystem, whose files another folder or a program \
                     supplies: the launcher does not run with one at or below a folder the bot \
                     writes or a tool's folder",
                    folder.display()
                ));
            }
        }
        Ok(())
    }
}

/// `path` and every place are apart on disk, by a `mountinfo` text: a bind mount can show a
/// folder the bot writes under a path that is apart from it.
fn apart_on_disk(info: &[u8], what: &str, path: &Path, places: &[PathBuf]) -> Result<(), Error> {
    for place in places {
        if crate::mounts::one_inside_the_other(info, path, place)? {
            return Err(error!(
                "{what} {} and {} are one inside the other on disk: one of them is a bind mount \
                 of a folder of the other, which the bot writes or the jail shows",
                path.display(),
                place.display()
            ));
        }
    }
    Ok(())
}

/// `tool` against the rules of this module, by this process's own mount namespace: named as it
/// resolves, apart from every place by path and on disk, it and every folder above it of root's
/// or this user's and closed to others' writes, and a file of this user's with one name. Other
/// crates judge their own programs and files with it.
pub fn trusted(what: &str, tool: &Path, places: &[PathBuf]) -> Result<(), Error> {
    trusted_by(
        &crate::mounts::own_mountinfo()?,
        host_root()?,
        what,
        tool,
        places,
    )
}

/// `tool` against the rules of this module, by a `mountinfo` text, where the host's root shows
/// as `root`.
fn trusted_by(
    info: &[u8],
    root: u32,
    what: &str,
    tool: &Path,
    places: &[PathBuf],
) -> Result<(), Error> {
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
    apart_on_disk(info, &format!("the tool {what}"), tool, places)?;
    let me = rustix::process::geteuid().as_raw();
    for at in tool.ancestors() {
        let meta = std::fs::symlink_metadata(at)
            .map_err(|e| error!("the tool {what}: {}: {e}", at.display()))?;
        let of_root = meta.uid() == root;
        let owner_ok = of_root || meta.uid() == me;
        let sticky_root = meta.is_dir() && of_root && meta.mode() & 0o1000 != 0;
        let others_write = meta.mode() & 0o022 != 0 && !sticky_root;
        if !owner_ok || others_write {
            return Err(error!(
                "the tool {what} at {}: {} belongs to another user or others can write it",
                tool.display(),
                at.display()
            ));
        }
    }
    let meta = std::fs::metadata(tool).map_err(|e| error!("the tool {what}: {e}"))?;
    // A folder's link count is its subfolders' too: the rule is for files.
    if meta.uid() == me && !meta.is_dir() && meta.nlink() > 1 {
        return Err(error!(
            "the tool {what} at {} has another name, a hard link, through which it can be \
             changed wherever that name lives",
            tool.display()
        ));
    }
    Ok(())
}

/// The kernel file whose owner is the host's root, at any namespace depth.
const ROOT_FILE: &str = "/proc/sys/kernel/overflowuid";

/// The id the host's root shows as here: 0 on the host, the kernel's overflow user in a user
/// namespace that does not map it.
fn host_root() -> Result<u32, Error> {
    root_shown_by(Path::new(ROOT_FILE))
}

/// The owner of `file`, which must be on procfs: one open file is checked and read, so the file
/// judged is the file whose owner is taken. A file anywhere else names no one.
fn root_shown_by(file: &Path) -> Result<u32, Error> {
    let opened =
        std::fs::File::open(file).map_err(|e| error!("cannot read {}: {e}", file.display()))?;
    let fs = rustix::fs::fstatfs(&opened)
        .map_err(|e| error!("cannot read the filesystem of {}: {e}", file.display()))?;
    if fs.f_type != rustix::fs::PROC_SUPER_MAGIC {
        return Err(error!(
            "{} is not on procfs, so it does not tell who the host's root is",
            file.display()
        ));
    }
    let meta = opened
        .metadata()
        .map_err(|e| error!("cannot read {}: {e}", file.display()))?;
    Ok(meta.uid())
}

#[cfg(test)]
pub(crate) mod lab;

#[cfg(test)]
mod tests;
