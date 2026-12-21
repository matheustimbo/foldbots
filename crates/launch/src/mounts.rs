//! Finding a mount at the mount point, in this mount namespace or in any other one a process of
//! this machine is in.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

/// Whether this process's mount namespace has a mount at `path`.
pub fn mounted_here(path: &Path) -> bool {
    std::fs::read("/proc/self/mountinfo").is_ok_and(|info| has_mount(&info, path))
}

/// One process for each mount namespace that has a mount at `path`, among the processes whose
/// namespace this user can read. A mount namespace lives as long as a process is in it, so an
/// empty answer means no process keeps such a mount.
pub fn holders(path: &Path) -> Vec<u32> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(namespace) = std::fs::read_link(entry.path().join("ns/mnt")) else {
            continue;
        };
        if !seen.insert(namespace) {
            continue;
        }
        let Ok(info) = std::fs::read(entry.path().join("mountinfo")) else {
            continue;
        };
        if has_mount(&info, path) {
            found.push(pid);
        }
    }
    found
}

/// Whether `a` and `b`, absolute and canonical, are the same folder or one holds the other on
/// disk, by a `mountinfo` text: each path's filesystem and its path within that filesystem. A
/// bind mount shows a folder under another path, which a comparison of paths misses; so do the
/// device numbers `stat` reports, which differ between btrfs subvolumes of one filesystem while
/// `mountinfo` names the filesystem once and the subvolume in each mount's root.
pub fn one_inside_the_other(info: &[u8], a: &Path, b: &Path) -> bool {
    match (on_disk(info, a), on_disk(info, b)) {
        (Some((fs_a, at_a)), Some((fs_b, at_b))) => {
            fs_a == fs_b && (at_a.starts_with(&at_b) || at_b.starts_with(&at_a))
        }
        _ => false,
    }
}

/// [`one_inside_the_other`] by this process's own mount namespace.
pub fn one_inside_the_other_here(a: &Path, b: &Path) -> bool {
    std::fs::read("/proc/self/mountinfo").is_ok_and(|info| one_inside_the_other(&info, a, b))
}

/// The filesystem `path` lives on, as `mountinfo`'s `major:minor`, and its path from that
/// filesystem's root: the mount whose mount point holds it most closely (the last one listed
/// when several share a mount point, since a later mount hides an earlier one), its root, and
/// the rest of the path below the mount point.
fn on_disk(info: &[u8], path: &Path) -> Option<(Vec<u8>, PathBuf)> {
    let mut best: Option<(PathBuf, Vec<u8>, PathBuf)> = None;
    for line in info.split(|b| *b == b'\n') {
        let mut fields = line.split(|b| *b == b' ').skip(2);
        let (Some(device), Some(root), Some(point)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let point = PathBuf::from(unescape(point));
        let closer = best
            .as_ref()
            .is_none_or(|(held, _, _)| point.components().count() >= held.components().count());
        if path.starts_with(&point) && closer {
            best = Some((point, device.to_vec(), PathBuf::from(unescape(root))));
        }
    }
    let (point, device, root) = best?;
    let rest = path.strip_prefix(&point).ok()?;
    Some((device, root.join(rest)))
}

/// Whether a `mountinfo` text lists a mount whose mount point is `path`.
pub fn has_mount(info: &[u8], path: &Path) -> bool {
    info.split(|b| *b == b'\n').any(|line| {
        line.split(|b| *b == b' ')
            .nth(4)
            .is_some_and(|point| unescape(point) == path.as_os_str())
    })
}

/// Undoes mountinfo's octal escapes (`\040` for a space).
fn unescape(field: &[u8]) -> OsString {
    let mut out = Vec::with_capacity(field.len());
    let mut i = 0;
    while let Some(&byte) = field.get(i) {
        let value = field
            .get(i + 1..i + 4)
            .filter(|d| byte == b'\\' && d.iter().all(|c| (b'0'..=b'7').contains(c)))
            .map(|d| d.iter().fold(0u32, |n, c| n * 8 + u32::from(c - b'0')))
            .and_then(|n| u8::try_from(n).ok());
        match value {
            Some(value) => {
                out.push(value);
                i += 4;
            }
            None => {
                out.push(byte);
                i += 1;
            }
        }
    }
    OsString::from_vec(out)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{has_mount, holders, mounted_here, one_inside_the_other};

    /// A btrfs root and home on two subvolumes of one filesystem, a tmpfs, and a bind of a
    /// project's subfolder somewhere else.
    const DISK: &[u8] = b"26 1 0:32 /@ / rw - btrfs /dev/mapper/root rw\n\
        27 26 0:32 /@home /home rw - btrfs /dev/mapper/root rw\n\
        28 26 0:58 / /tmp rw - tmpfs tmpfs rw\n\
        90 28 0:32 /@home/u/project/sub /tmp/private rw - btrfs /dev/mapper/root rw\n\
        91 28 0:58 /lab/a\\040b /tmp/bound rw - tmpfs tmpfs rw\n";

    #[test]
    fn folders_are_compared_by_filesystem_and_path_within_it() {
        let at = |a: &str, b: &str| one_inside_the_other(DISK, Path::new(a), Path::new(b));
        assert!(
            at("/home/u/project", "/tmp/private"),
            "a bind of a subfolder"
        );
        assert!(at("/tmp/private/git", "/home/u/project"), "below the bind");
        assert!(
            at("/home/u/project/sub/x", "/tmp/private"),
            "the bind inside the project"
        );
        assert!(
            at("/tmp/bound/x", "/tmp/lab/a b"),
            "escaped names, a tmpfs bind"
        );
        assert!(
            !at("/home/u/project", "/tmp/elsewhere"),
            "another filesystem"
        );
        assert!(
            !at("/home/u/other", "/tmp/private"),
            "the same filesystem, apart"
        );
        assert!(
            !at("/home/u/project", "/srv/u/project"),
            "the same path in another subvolume"
        );
    }

    const INFO: &[u8] = b"22 1 0:21 / /proc rw - proc proc rw\n\
        90 22 0:50 / /tmp/a\\040b/mnt rw,nosuid - fuse.foldbots-gitfilter foldbots-gitfilter rw\n";

    #[test]
    fn a_mount_point_is_read_with_its_escapes() {
        assert!(has_mount(INFO, Path::new("/tmp/a b/mnt")));
        assert!(has_mount(INFO, Path::new("/proc")));
        assert!(!has_mount(INFO, Path::new("/tmp/a\\040b/mnt")));
        assert!(!has_mount(INFO, Path::new("/tmp")));
    }

    #[test]
    fn this_machine_s_own_mounts_are_found() {
        assert!(mounted_here(Path::new("/proc")));
        assert!(!holders(Path::new("/proc")).is_empty());
        assert!(holders(Path::new("/no/such/mount/point")).is_empty());
    }
}
