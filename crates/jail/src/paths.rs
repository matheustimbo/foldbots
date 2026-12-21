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

/// Where hosts mount disks, and how deep below each a folder is on a disk: `/mnt/<disk>`,
/// `/media/<user>/<disk>` and `/run/media/<user>/<disk>`, as udisks mounts them. A folder that
/// deep or deeper is allowed, `/run` and `/media` notwithstanding; a folder above is trusted as
/// [`TRUSTED`] is.
const MOUNTS: &[(&str, usize)] = &[("/mnt", 1), ("/media", 2), ("/run/media", 2)];

/// Places in the home folder where a write is a known way to run code as the owner or to take
/// the owner's credentials, relative to it. A writable folder may not be one of them, sit below
/// one, or hold one. Not complete: the caller chooses the project.
const IN_HOME: &[&str] = &[
    // Keys, tokens and passwords.
    ".ssh",
    ".gnupg",
    ".password-store",
    ".pki",
    ".docker",
    ".kube",
    ".aws",
    ".azure",
    ".gcloud",
    ".netrc",
    ".git-credentials",
    ".npmrc",
    ".pypirc",
    // Engines and providers: their settings run hooks, and they hold tokens. The engine keeps
    // its work trees beside `userdata`, in `~/.t3/worktrees`, and those stay allowed.
    ".t3/userdata",
    ".claude",
    ".claude.json",
    ".codex",
    ".gemini",
    // Configuration that programs and the desktop read and run, all of it and everything
    // below: `~/.config` holds systemd units, autostart entries, shells, git, gcloud and most
    // browser profiles, and `~/.local` holds `bin`, user site packages, desktop entries, user
    // systemd units and the keyrings.
    ".config",
    ".local",
    ".gitconfig",
    ".vscode",
    ".vscode-server",
    // Programs on the owner's PATH, and the folders their managers install them into.
    "bin",
    "go/bin",
    ".cargo",
    ".rustup",
    ".npm",
    ".bun",
    ".deno",
    ".nvm",
    ".pyenv",
    ".rbenv",
    ".asdf",
    ".volta",
    ".sdkman",
    // Shell and session startup files, and their folders.
    ".profile",
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".bash_logout",
    ".bashrc.d",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".zlogout",
    ".zsh",
    ".oh-my-zsh",
    ".cshrc",
    ".tcshrc",
    ".kshrc",
    ".mkshrc",
    ".xprofile",
    ".xinitrc",
    ".xsession",
    ".xsessionrc",
    ".pam_environment",
    // Browser and mail profiles outside `~/.config`, and the app sandboxes that hold them.
    ".mozilla",
    ".librewolf",
    ".waterfox",
    ".thunderbird",
    ".var/app",
    "snap",
];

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
/// [`TRUSTED`] or below one, unless it is on a disk in [`MOUNTS`]; a mount folder above a disk;
/// or a place of [`IN_HOME`], a folder below one, or a folder that holds one. A deny list misses
/// what it does not name: the caller chooses the project.
pub(crate) fn untrusted(bound: &Bound, home: &Path) -> Result<(), JailError> {
    let path = bound.path;
    let on_disk = MOUNTS.iter().find_map(|(mount, depth)| {
        path.strip_prefix(mount)
            .ok()
            .map(|rest| rest.components().count() >= *depth)
    });
    let system = TRUSTED.iter().any(|t| path.starts_with(t))
        && !(path.starts_with(SHARED) && path != Path::new(SHARED));
    let in_home = IN_HOME
        .iter()
        .map(|place| home.join(place))
        .any(|place| path.starts_with(&place) || place.starts_with(path));
    if bound.writable && (on_disk.map_or(system, |on_disk| !on_disk) || in_home) {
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
/// hold one at its top level, through a symlink or not. A symlink that does not resolve from
/// here, because it leads nowhere, loops, or passes through a folder this process cannot
/// search, is no socket, so a bot cannot stop its own next start by leaving one. Deeper, or
/// later, is the caller's to keep out.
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
            let found = std::fs::metadata(&entry).or_else(|_| std::fs::symlink_metadata(&entry));
            match found {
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
    fn package_stores_boot_folders_and_mount_folders_are_trusted() {
        for path in [
            "/nix",
            "/nix/store/x",
            "/snap",
            "/snap/core",
            "/efi",
            "/libx32",
            "/mnt",
            "/media",
            "/media/owner",
            "/run",
            "/run/user/1000",
            "/run/media",
            "/run/media/owner",
        ] {
            assert!(!writable(path), "{path} is writable");
        }
        assert!(!writable("/var/tmp"), "/var/tmp itself is writable");
    }

    #[test]
    fn a_project_on_a_mounted_disk_is_allowed() {
        for path in [
            "/mnt/disk",
            "/mnt/disk/projects",
            "/media/owner/disk",
            "/media/owner/disk/work",
            "/run/media/owner/disk",
            "/run/media/owner/disk/work",
            "/home/owner/work",
            "/var/tmp/x",
        ] {
            assert!(writable(path), "{path} is refused");
        }
    }

    /// Written out here, not read from the list, so a place dropped from it fails.
    const LISTED: &[&str] = &[
        ".ssh",
        ".gnupg",
        ".config",
        ".config/x",
        ".config/systemd",
        ".config/autostart",
        ".config/gcloud",
        ".local/bin",
        ".local/share/applications",
        ".local/share/systemd",
        ".local/share/keyrings",
        ".bashrc.d",
        ".zsh",
        ".oh-my-zsh",
        "bin",
        ".cargo/bin",
        "go/bin",
        ".npm",
        ".bun/bin",
        ".docker",
        ".kube",
        ".aws",
        ".gcloud",
        ".mozilla",
        ".password-store",
        ".t3/userdata",
        ".claude",
        ".codex",
    ];

    #[test]
    fn each_listed_place_in_the_home_folder_and_below_it_is_refused() {
        for place in LISTED {
            for path in [
                format!("/home/owner/{place}"),
                format!("/home/owner/{place}/x"),
            ] {
                assert!(!writable(&path), "{path} is writable");
            }
        }
    }

    #[test]
    fn a_folder_that_holds_a_listed_place_is_refused() {
        for path in ["/home/owner/go", "/home/owner/.t3", "/home/owner/.bun"] {
            assert!(!writable(path), "{path} is writable");
        }
    }

    #[test]
    fn a_project_below_a_dot_folder_that_is_not_listed_is_allowed() {
        for path in [
            "/home/owner/.t3/worktrees/repo/branch",
            "/home/owner/.projects/x",
            "/home/owner/work/.git",
            "/home/owner/go/src/example.com/x",
            "/home/ownerx/.config",
            "/home/owner/.sshx",
        ] {
            assert!(writable(path), "{path} is refused");
        }
    }
}
