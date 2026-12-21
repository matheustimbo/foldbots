//! The host's system folders, read once when a jail is made.

use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};

use crate::error::JailError;

/// The system's own folders, read-only inside the jail. A path in this list that the host does
/// not have, or that is a symlink leading nowhere, is skipped, but `/usr` must be a folder.
pub const SYSTEM: &[&str] = &["/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64"];

/// How the jail shows one of [`SYSTEM`].
#[derive(Debug, Clone)]
pub(crate) enum SystemMount {
    /// A folder, bound read-only at its own path.
    Folder(&'static str),
    /// A symlink, made again inside, pointing at the canonical path it leads to on the host,
    /// which is in or below a [`SystemMount::Folder`]. Bound as a folder instead, a relative
    /// symlink below it, such as `/lib/terminfo -> ../share/terminfo`, would lead nowhere.
    Link { path: &'static str, target: PathBuf },
}

/// What one of [`SYSTEM`] is on the host.
enum Found {
    Missing,
    Folder,
    /// A symlink, and the canonical path it leads to, if it leads anywhere.
    Link(Option<PathBuf>),
    Other,
}

/// What the host has at each of [`SYSTEM`].
pub(crate) fn read() -> Result<Vec<SystemMount>, JailError> {
    read_at(Path::new("/"))
}

/// [`read`] on a host whose root is `root`. A symlink that leads outside the folders the jail
/// binds, a `/usr` that is not a folder, and a file where a folder belongs are refused.
fn read_at(root: &Path) -> Result<Vec<SystemMount>, JailError> {
    let mut found = Vec::new();
    for path in SYSTEM {
        let failed = |source| JailError::Missing {
            path: path.into(),
            what: "system folder",
            source,
        };
        let kind = match std::fs::symlink_metadata(on(root, Path::new(path))) {
            Err(e) if e.kind() == ErrorKind::NotFound => Found::Missing,
            Err(e) => return Err(failed(e)),
            Ok(meta) if meta.is_symlink() => {
                Found::Link(resolve(root, Path::new(path)).map_err(failed)?)
            }
            Ok(meta) if meta.is_dir() => Found::Folder,
            Ok(_) => Found::Other,
        };
        found.push((*path, kind));
    }
    let folders: Vec<&str> = found
        .iter()
        .filter(|(_, kind)| matches!(kind, Found::Folder))
        .map(|(path, _)| *path)
        .collect();
    let mut mounts = Vec::new();
    for (path, kind) in found {
        let refused = |canonical| JailError::NotCanonical {
            path: path.into(),
            what: "system folder",
            canonical,
        };
        match kind {
            Found::Folder => mounts.push(SystemMount::Folder(path)),
            Found::Missing if path == "/usr" => {
                return Err(JailError::Missing {
                    path: path.into(),
                    what: "system folder",
                    source: ErrorKind::NotFound.into(),
                });
            }
            Found::Link(target) if path == "/usr" => return Err(refused(target)),
            Found::Missing | Found::Link(None) => {}
            Found::Link(Some(target)) if folders.iter().any(|f| target.starts_with(f)) => {
                mounts.push(SystemMount::Link { path, target });
            }
            Found::Link(target) => return Err(refused(target)),
            Found::Other => {
                return Err(JailError::NotADirectory {
                    path: path.into(),
                    what: "system folder",
                });
            }
        }
    }
    Ok(mounts)
}

/// `path` on the host whose root is `root`.
fn on(root: &Path, path: &Path) -> PathBuf {
    root.join(path.strip_prefix("/").unwrap_or(path))
}

/// The canonical form of the absolute `path` on the host whose root is `root`, following every
/// symlink with absolute targets taken from `root`, or `None` when a component is missing.
fn resolve(root: &Path, path: &Path) -> io::Result<Option<PathBuf>> {
    // The components still to walk, last first.
    let mut todo: Vec<OsString> = path.iter().rev().map(OsString::from).collect();
    let mut done = PathBuf::from("/");
    let mut links = 0;
    while let Some(part) = todo.pop() {
        match Path::new(&part).components().next() {
            Some(Component::RootDir | Component::CurDir) | None => continue,
            Some(Component::ParentDir) => {
                done.pop();
                continue;
            }
            Some(Component::Normal(_) | Component::Prefix(_)) => {}
        }
        let next = done.join(&part);
        let meta = match std::fs::symlink_metadata(on(root, &next)) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
            Ok(meta) => meta,
        };
        if !meta.is_symlink() {
            done = next;
            continue;
        }
        links += 1;
        if links > 40 {
            return Err(io::Error::other("more than 40 symlinks"));
        }
        let target = std::fs::read_link(on(root, &next))?;
        if target.is_absolute() {
            done = PathBuf::from("/");
        }
        todo.extend(target.iter().rev().map(OsString::from));
    }
    Ok(Some(done))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};

    use super::{SystemMount, read_at};
    use crate::error::JailError;
    use crate::test_support::Scratch;

    /// A fake host root: folders, and symlinks whose absolute targets mean the fake root's.
    fn host(folders: &[&str], links: &[(&str, &str)]) -> Scratch {
        let root = Scratch::new();
        for folder in folders {
            root.dir(folder);
        }
        for (path, target) in links {
            symlink(target, root.path(path)).expect("a symlink");
        }
        root
    }

    /// The mounts as `(path, None)` for a folder or `(path, Some(target))` for a symlink.
    fn shown(root: &Scratch) -> Vec<(&'static str, Option<PathBuf>)> {
        read_at(root.root())
            .expect("a host the jail accepts")
            .into_iter()
            .map(|mount| match mount {
                SystemMount::Folder(path) => (path, None),
                SystemMount::Link { path, target } => (path, Some(target)),
            })
            .collect()
    }

    fn to(path: &str) -> Option<PathBuf> {
        Some(PathBuf::from(path))
    }

    #[test]
    fn a_merged_usr_host_shows_its_links_with_their_canonical_targets() {
        let root = host(
            &["usr/bin", "usr/lib", "usr/lib64"],
            &[
                ("bin", "usr/bin"),
                ("lib", "usr/lib"),
                ("lib64", "/usr/lib64"),
            ],
        );
        assert_eq!(
            shown(&root),
            [
                ("/usr", None),
                ("/bin", to("/usr/bin")),
                ("/lib", to("/usr/lib")),
                ("/lib64", to("/usr/lib64")),
            ]
        );
    }

    #[test]
    fn a_link_that_leads_nowhere_is_skipped() {
        let root = host(&["usr/lib"], &[("lib", "usr/lib"), ("lib64", "usr/lib64")]);
        assert_eq!(shown(&root), [("/usr", None), ("/lib", to("/usr/lib"))]);
    }

    #[test]
    fn a_chain_through_a_folder_the_jail_does_not_show_points_at_its_end() {
        let root = host(
            &["usr/bin", "usr/lib", "etc/alternatives"],
            &[
                ("sbin", "/etc/alternatives/sbin"),
                ("etc/alternatives/sbin", "/usr/bin"),
                ("lib", "etc/alternatives/lib"),
                ("etc/alternatives/lib", "../../usr/lib"),
            ],
        );
        assert_eq!(
            shown(&root),
            [
                ("/usr", None),
                ("/sbin", to("/usr/bin")),
                ("/lib", to("/usr/lib"))
            ]
        );
    }

    #[test]
    fn a_link_to_another_system_folder_stays_a_link() {
        let root = host(&["usr", "lib"], &[("lib64", "/lib")]);
        assert_eq!(
            shown(&root),
            [("/usr", None), ("/lib", None), ("/lib64", to("/lib"))]
        );
    }

    #[test]
    fn usr_must_be_a_folder_of_its_own() {
        let root = host(&["data/usr"], &[("usr", "/data/usr")]);
        let error = read_at(root.root()).expect_err("/usr is a symlink");
        assert!(
            matches!(&error, JailError::NotCanonical { path, canonical: Some(found), .. }
                if path == Path::new("/usr") && found == Path::new("/data/usr")),
            "{error}"
        );
        let root = host(&["lib"], &[("usr", "/lib")]);
        let error = read_at(root.root()).expect_err("/usr leads to another system folder");
        assert!(matches!(error, JailError::NotCanonical { .. }), "{error}");
        let root = host(&[], &[]);
        let error = read_at(root.root()).expect_err("no /usr");
        assert!(matches!(error, JailError::Missing { .. }), "{error}");
    }

    #[test]
    fn a_link_that_leads_outside_the_system_folders_is_refused() {
        let root = host(&["usr", "opt/lib64"], &[("lib64", "/opt/lib64")]);
        let error = read_at(root.root()).expect_err("outside");
        assert!(
            matches!(&error, JailError::NotCanonical { path, canonical: Some(found), .. }
                if path == Path::new("/lib64") && found == Path::new("/opt/lib64")),
            "{error}"
        );
    }

    #[test]
    fn a_file_where_a_system_folder_belongs_is_refused() {
        let root = host(&["usr"], &[]);
        std::fs::write(root.path("lib64"), b"").expect("a file");
        let error = read_at(root.root()).expect_err("a file");
        assert!(matches!(error, JailError::NotADirectory { .. }), "{error}");
    }
}
