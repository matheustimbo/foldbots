//! The rules every path a jail binds must follow, on the host and inside.

use std::ffi::OsStr;
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};

use crate::error::JailError;
use crate::system::SYSTEM;

/// Mount points the jail makes itself. No named path may sit on or above one, or below one
/// other than `/tmp`.
const SPECIAL: &[&str] = &["/proc", "/dev", "/tmp"];

/// Folders that programs on the host read as their own configuration, code or state. A host folder
/// the jail binds read-write may not be one of these or sit below one. `/var/tmp`, like `/tmp`, is
/// everyone's, so a folder below it is allowed.
const TRUSTED: &[&str] = &[
    "/etc", "/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64", "/opt", "/var", "/run", "/sys",
    "/proc", "/dev", "/boot", "/root", "/srv",
];

/// A path the jail binds, on one side of the bind.
pub(crate) struct Bound<'a> {
    pub what: &'static str,
    pub path: &'a Path,
    pub writable: bool,
}

/// Checks that `path` is absolute, exists, and is its own canonical form, byte for byte: no
/// symlink, `.` or `..` anywhere in it.
pub(crate) fn canonical(path: &Path, what: &'static str) -> Result<PathBuf, JailError> {
    lexically_normal(path, what)?;
    match std::fs::canonicalize(path) {
        Ok(found) if found.as_os_str() == path.as_os_str() => Ok(found),
        Ok(found) => Err(JailError::NotCanonical {
            path: path.to_path_buf(),
            what,
            canonical: Some(found),
        }),
        Err(source) => Err(JailError::Missing {
            path: path.to_path_buf(),
            what,
            source,
        }),
    }
}

/// [`canonical`], and a folder.
pub(crate) fn folder(path: &Path, what: &'static str) -> Result<(), JailError> {
    canonical(path, what)?;
    if path.is_dir() {
        Ok(())
    } else {
        Err(JailError::NotADirectory {
            path: path.to_path_buf(),
            what,
        })
    }
}

/// Checks the raw bytes: `/`, or `/` then segments that are neither empty, `.` nor `..`, and no
/// NUL. `Path`'s own comparison drops `.` segments and repeated slashes, so it cannot tell.
pub(crate) fn lexically_normal(path: &Path, what: &'static str) -> Result<(), JailError> {
    let bytes = path.as_os_str().as_encoded_bytes();
    let normal = bytes == b"/"
        || bytes.first() == Some(&b'/')
            && bytes[1..]
                .split(|b| *b == b'/')
                .all(|segment| !matches!(segment, b"" | b"." | b".."));
    if normal && !has_nul(path.as_os_str()) {
        Ok(())
    } else {
        Err(JailError::NotCanonical {
            path: path.to_path_buf(),
            what,
            canonical: None,
        })
    }
}

pub(crate) fn outside_home_and_system(bound: &Bound, home: &Path) -> Result<(), JailError> {
    let Bound { what, path, .. } = *bound;
    if home.starts_with(path) {
        return Err(JailError::CoversHome {
            path: path.to_path_buf(),
            what,
        });
    }
    for special in SYSTEM.iter().chain(SPECIAL) {
        let special = Path::new(special);
        let below = path.starts_with(special) && special != Path::new("/tmp");
        if below || special.starts_with(path) {
            return Err(JailError::System {
                path: path.to_path_buf(),
                what,
            });
        }
    }
    Ok(())
}

/// A host folder bound read-write must not be one that host programs trust.
pub(crate) fn untrusted(bound: &Bound) -> Result<(), JailError> {
    let trusted = TRUSTED.iter().any(|t| bound.path.starts_with(t));
    if bound.writable && trusted && !bound.path.starts_with("/var/tmp") {
        return Err(JailError::Trusted {
            path: bound.path.to_path_buf(),
            what: bound.what,
        });
    }
    Ok(())
}

/// No path may sit on or below another, except where `allowed` says so.
pub(crate) fn apart(
    bound: &[Bound],
    allowed: impl Fn(&Bound, &Bound) -> bool,
) -> Result<(), JailError> {
    for (i, one) in bound.iter().enumerate() {
        for other in &bound[i + 1..] {
            let nested = one.path.starts_with(other.path) || other.path.starts_with(one.path);
            if nested && !allowed(one, other) && !allowed(other, one) {
                return Err(JailError::Nested {
                    path: one.path.to_path_buf(),
                    what: one.what,
                    other: other.path.to_path_buf(),
                    other_what: other.what,
                });
            }
        }
    }
    Ok(())
}

/// A read-only bind does not stop `connect()`, so a read-only path may not be a socket or hold
/// one at its top level. Deeper, or later, is the caller's to keep out.
pub(crate) fn no_socket(path: &Path, what: &'static str) -> Result<(), JailError> {
    let unreadable = |source| JailError::Missing {
        path: path.to_path_buf(),
        what,
        source,
    };
    let holds = |path: &Path| JailError::HoldsSocket {
        path: path.to_path_buf(),
        what,
    };
    let kind = std::fs::symlink_metadata(path)
        .map_err(unreadable)?
        .file_type();
    if kind.is_socket() {
        return Err(holds(path));
    }
    if kind.is_dir() {
        for entry in std::fs::read_dir(path).map_err(unreadable)? {
            let entry = entry.map_err(unreadable)?;
            if entry.file_type().map_err(unreadable)?.is_socket() {
                return Err(holds(&entry.path()));
            }
        }
    }
    Ok(())
}

pub(crate) fn has_nul(value: &OsStr) -> bool {
    value.as_encoded_bytes().contains(&0)
}
