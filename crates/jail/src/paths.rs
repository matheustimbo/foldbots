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
    "/etc", "/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64", "/libx32", "/opt", "/var", "/run",
    "/sys", "/proc", "/dev", "/boot", "/efi", "/root", "/srv", "/nix", "/snap",
];

/// Where hosts mount disks. Each, and each folder directly in it, is trusted as [`TRUSTED`] is; a
/// folder deeper is not, so a project on a second disk, such as `/mnt/data/work`, stays possible.
const MOUNTS: &[&str] = &["/mnt", "/media"];

/// Everyone's folder that the jail does not replace: refused itself, allowed below.
const SHARED: &str = "/var/tmp";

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

/// A host path may not be `/var/tmp` itself.
pub(crate) fn not_shared(bound: &Bound) -> Result<(), JailError> {
    if bound.path == Path::new(SHARED) {
        return Err(JailError::Shared {
            path: bound.path.to_path_buf(),
            what: bound.what,
        });
    }
    Ok(())
}

/// A host folder bound read-write must not be one that host programs trust: a folder in
/// [`TRUSTED`] or below one, a mount folder of [`MOUNTS`] or a folder directly in it, or a dot
/// folder directly in `home` or below one. A deny list misses what it does not name: the caller
/// chooses the project, and this refuses only the obvious places.
pub(crate) fn untrusted(bound: &Bound, home: &Path) -> Result<(), JailError> {
    let path = bound.path;
    let system = TRUSTED.iter().any(|t| path.starts_with(t))
        && !(path.starts_with(SHARED) && path != Path::new(SHARED));
    let mount = MOUNTS.iter().any(|m| {
        path.strip_prefix(m)
            .is_ok_and(|rest| rest.components().count() <= 1)
    });
    let dot = path
        .strip_prefix(home)
        .ok()
        .and_then(|rest| rest.components().next())
        .is_some_and(|first| first.as_os_str().as_encoded_bytes().starts_with(b"."));
    if bound.writable && (system || mount || dot) {
        return Err(JailError::Trusted {
            path: path.to_path_buf(),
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

/// A bind does not stop `connect()`, read-only or not, so a bound folder may not be a socket or
/// hold one at its top level, through a symlink or not. A symlink that leads nowhere holds none.
/// Deeper, or later, is the caller's to keep out.
pub(crate) fn no_socket(path: &Path, what: &'static str) -> Result<(), JailError> {
    let unreadable = |path: &Path| {
        let path = path.to_path_buf();
        move |source| JailError::Missing { path, what, source }
    };
    let holds = |path: &Path| JailError::HoldsSocket {
        path: path.to_path_buf(),
        what,
    };
    let kind = std::fs::metadata(path)
        .map_err(unreadable(path))?
        .file_type();
    if kind.is_socket() {
        return Err(holds(path));
    }
    if kind.is_dir() {
        for entry in std::fs::read_dir(path).map_err(unreadable(path))? {
            let entry = entry.map_err(unreadable(path))?.path();
            match std::fs::metadata(&entry) {
                Ok(meta) if meta.file_type().is_socket() => return Err(holds(&entry)),
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(unreadable(&entry)(e)),
            }
        }
    }
    Ok(())
}

pub(crate) fn has_nul(value: &OsStr) -> bool {
    value.as_encoded_bytes().contains(&0)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Bound, untrusted};

    fn writable(path: &str) -> bool {
        let bound = Bound {
            what: "state",
            path: Path::new(path),
            writable: true,
        };
        untrusted(&bound, Path::new("/home/owner")).is_ok()
    }

    #[test]
    fn mount_points_package_stores_and_boot_folders_are_trusted() {
        for path in [
            "/nix",
            "/nix/store/x",
            "/snap",
            "/snap/core",
            "/efi",
            "/libx32",
            "/mnt",
            "/mnt/disk",
            "/media",
            "/media/owner",
        ] {
            assert!(!writable(path), "{path} is writable");
        }
        assert!(!writable("/var/tmp"), "/var/tmp itself is writable");
        // A project on a second disk: below a mount point's own folder.
        for path in [
            "/mnt/disk/projects",
            "/media/owner/disk",
            "/home/owner/work",
            "/var/tmp/x",
        ] {
            assert!(writable(path), "{path} is refused");
        }
    }

    #[test]
    fn the_home_folders_own_dot_folders_are_trusted() {
        for path in [
            "/home/owner/.ssh",
            "/home/owner/.config/x",
            "/home/owner/.local/bin",
        ] {
            assert!(!writable(path), "{path} is writable");
        }
        for path in ["/home/owner/work/.git", "/home/ownerx/.config"] {
            assert!(writable(path), "{path} is refused");
        }
    }
}
