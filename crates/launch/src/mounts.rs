//! Finding a mount at the mount point, in this mount namespace or in any other one a process of
//! this machine is in.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::Path;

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

    use super::{has_mount, holders, mounted_here};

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
