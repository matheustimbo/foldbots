//! The host's system folders, read once when a jail is made.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::error::JailError;

/// The system's own folders, read-only inside the jail. A path in this list that the host does
/// not have is skipped, but `/usr` must exist.
pub const SYSTEM: &[&str] = &["/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64"];

/// How the jail shows one of [`SYSTEM`].
#[derive(Debug, Clone)]
pub(crate) enum SystemMount {
    /// A folder, bound read-only at its own path.
    Folder(&'static str),
    /// A symlink into `/usr`, made again inside with the same target. Bound as a folder instead,
    /// a relative symlink below it, such as `/lib/terminfo -> ../share/terminfo`, would lead
    /// nowhere.
    Link { path: &'static str, target: PathBuf },
}

/// What the host has at each of [`SYSTEM`].
pub(crate) fn read() -> Result<Vec<SystemMount>, JailError> {
    let mut mounts = Vec::new();
    for path in SYSTEM {
        let failed = |source| JailError::Missing {
            path: path.into(),
            what: "system folder",
            source,
        };
        let meta = match std::fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound && *path != "/usr" => continue,
            Err(e) => return Err(failed(e)),
        };
        if meta.file_type().is_symlink() {
            let target = std::fs::read_link(path).map_err(failed)?;
            let resolved = std::fs::canonicalize(path).map_err(failed)?;
            if resolved.starts_with("/usr") && resolved != Path::new("/usr") {
                mounts.push(SystemMount::Link { path, target });
                continue;
            }
        }
        mounts.push(SystemMount::Folder(path));
    }
    Ok(mounts)
}
