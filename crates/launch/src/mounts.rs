//! Finding a mount at the mount point, in this mount namespace or in any other one a process of
//! this machine is in.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use crate::owner::{Error, error};

/// The file system type `mountinfo` shows for the filter's mount: `fuse` and its subtype.
pub fn filter_type() -> String {
    format!("fuse.{}", gitfilter::FS_NAME)
}

const OWN: &str = "/proc/self/mountinfo";

fn read_info(at: &Path) -> Result<Vec<u8>, Error> {
    std::fs::read(at).map_err(|e| error!("cannot read {}: {e}", at.display()))
}

/// This process's own `mountinfo`.
pub fn own_mountinfo() -> Result<Vec<u8>, Error> {
    read_info(Path::new(OWN))
}

/// Whether this process's mount namespace has a mount at `path`.
pub fn mounted_here(path: &Path) -> Result<bool, Error> {
    Ok(has_mount(&own_mountinfo()?, path))
}

/// Whether this process's mount namespace has the filter's mount at `path`: the last mount
/// there, the one a path lookup reaches, of the filter's file system type.
pub fn filter_mounted_here(path: &Path) -> Result<bool, Error> {
    Ok(top_mount_type(&own_mountinfo()?, path).as_deref() == Some(filter_type().as_bytes()))
}

/// One process for each mount namespace that has a mount at `path`, among the processes whose
/// namespace this user can read. A mount namespace lives as long as a process is in it, so an
/// empty answer means no process keeps such a mount.
pub fn holders(path: &Path) -> Result<Vec<u32>, Error> {
    holders_in(Path::new("/proc"), path)
}

/// [`holders`] over a `proc` tree at `proc`. A namespace counts as seen once one of its
/// processes' `mountinfo` was read: a process that ends between the two reads leaves its
/// namespace to the next process in it.
fn holders_in(proc: &Path, path: &Path) -> Result<Vec<u32>, Error> {
    let entries =
        std::fs::read_dir(proc).map_err(|e| error!("cannot list {}: {e}", proc.display()))?;
    // In process order, as `/proc` lists them.
    let pids: BTreeSet<u32> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .collect();
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for pid in pids {
        let dir = proc.join(pid.to_string());
        let Ok(namespace) = std::fs::read_link(dir.join("ns/mnt")) else {
            continue;
        };
        if seen.contains(&namespace) {
            continue;
        }
        let Ok(info) = std::fs::read(dir.join("mountinfo")) else {
            continue;
        };
        seen.insert(namespace);
        if has_mount(&info, path) {
            found.push(pid);
        }
    }
    Ok(found)
}

/// Whether `a` and `b`, absolute and canonical, are the same folder or one holds the other on
/// disk, by a `mountinfo` text: each path's filesystem and its path within that filesystem. A
/// bind mount shows a folder under another path, which a comparison of paths misses; so do the
/// device numbers `stat` reports, which differ between btrfs subvolumes of one filesystem while
/// `mountinfo` names the filesystem once and the subvolume in each mount's root.
/// A path no mount of the text holds is an error, never "apart".
pub fn one_inside_the_other(info: &[u8], a: &Path, b: &Path) -> Result<bool, Error> {
    Ok(at_or_below(info, a, b)? || at_or_below(info, b, a)?)
}

/// Whether `a` is `b` or sits below it on disk, by a `mountinfo` text: [`one_inside_the_other`]
/// in one direction only. A path no mount of the text holds is an error.
pub fn at_or_below(info: &[u8], a: &Path, b: &Path) -> Result<bool, Error> {
    let found = |path: &Path| {
        on_disk(info, path).ok_or_else(|| error!("no mount in mountinfo holds {}", path.display()))
    };
    let ((fs_a, at_a), (fs_b, at_b)) = (found(a)?, found(b)?);
    Ok(fs_a == fs_b && at_a.starts_with(&at_b))
}

/// [`one_inside_the_other`] by this process's own mount namespace. A `mountinfo` that cannot be
/// read is an error, never "apart".
pub fn one_inside_the_other_here(a: &Path, b: &Path) -> Result<bool, Error> {
    one_inside_the_other_by(Path::new(OWN), a, b)
}

fn one_inside_the_other_by(info: &Path, a: &Path, b: &Path) -> Result<bool, Error> {
    one_inside_the_other(&read_info(info)?, a, b)
}

/// One line of a `mountinfo` text: the filesystem as `major:minor`, the folder of it the mount
/// shows, the mount point and the filesystem type.
struct Mount {
    device: Vec<u8>,
    root: PathBuf,
    point: PathBuf,
    kind: Vec<u8>,
}

fn mounts(info: &[u8]) -> impl Iterator<Item = Mount> + '_ {
    info.split(|b| *b == b'\n').filter_map(|line| {
        let mut fields = line.split(|b| *b == b' ').skip(2);
        let device = fields.next()?.to_vec();
        let root = PathBuf::from(unescape(fields.next()?));
        let point = PathBuf::from(unescape(fields.next()?));
        fields.find(|f| *f == b"-")?;
        let kind = fields.next()?.to_vec();
        Some(Mount {
            device,
            root,
            point,
            kind,
        })
    })
}

/// The mount that holds `path`: the one whose mount point holds it most closely, the last one
/// listed when several share a mount point, since a later mount hides an earlier one.
fn holder(info: &[u8], path: &Path) -> Option<Mount> {
    let mut best: Option<Mount> = None;
    for mount in mounts(info) {
        let closer = best
            .as_ref()
            .is_none_or(|held| mount.point.components().count() >= held.point.components().count());
        if path.starts_with(&mount.point) && closer {
            best = Some(mount);
        }
    }
    best
}

/// The filesystem `path` lives on, as `mountinfo`'s `major:minor`, and its path from that
/// filesystem's root: the root of the mount that holds it, and the rest of the path below the
/// mount point.
fn on_disk(info: &[u8], path: &Path) -> Option<(Vec<u8>, PathBuf)> {
    let mount = holder(info, path)?;
    let rest = path.strip_prefix(&mount.point).ok()?;
    Some((mount.device, mount.root.join(rest)))
}

/// The mount points a `mountinfo` text lists at `place` or below it.
pub fn points_within(info: &[u8], place: &Path) -> Vec<PathBuf> {
    mounts(info)
        .map(|mount| mount.point)
        .filter(|point| point.starts_with(place))
        .collect()
}

/// The type of the filesystem that holds `path` when it is an overlay, eCryptfs or FUSE: one whose
/// files another folder, or a program, supplies. FUSE shows as `fuse` or `fuseblk`, alone or with
/// a subtype after a dot.
pub fn layered(info: &[u8], path: &Path) -> Option<String> {
    let kind = holder(info, path)?.kind;
    let family = kind.split(|b| *b == b'.').next()?;
    [&b"overlay"[..], b"ecryptfs", b"fuse", b"fuseblk"]
        .contains(&family)
        .then(|| String::from_utf8_lossy(&kind).into_owned())
}

/// Whether a `mountinfo` text lists a mount whose mount point is `path`.
pub fn has_mount(info: &[u8], path: &Path) -> bool {
    info.split(|b| *b == b'\n').any(|line| {
        line.split(|b| *b == b' ')
            .nth(4)
            .is_some_and(|point| unescape(point) == path.as_os_str())
    })
}

/// The file system type of the last mount a `mountinfo` text lists at `path`: the field after
/// the ` - ` that ends the optional fields.
fn top_mount_type(info: &[u8], path: &Path) -> Option<Vec<u8>> {
    info.split(|b| *b == b'\n')
        .filter(|line| {
            line.split(|b| *b == b' ')
                .nth(4)
                .is_some_and(|point| unescape(point) == path.as_os_str())
        })
        .filter_map(|line| {
            let mut fields = line.split(|b| *b == b' ').skip(6);
            fields.find(|f| *f == b"-")?;
            fields.next().map(<[u8]>::to_vec)
        })
        .next_back()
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
    #![allow(clippy::unwrap_used)]

    use std::path::Path;

    use super::{
        has_mount, holders, holders_in, mounted_here, one_inside_the_other, top_mount_type,
    };

    /// A btrfs root and home on two subvolumes of one filesystem, a tmpfs, and a bind of a
    /// project's subfolder somewhere else.
    const DISK: &[u8] = b"26 1 0:32 /@ / rw - btrfs /dev/mapper/root rw\n\
        27 26 0:32 /@home /home rw - btrfs /dev/mapper/root rw\n\
        28 26 0:58 / /tmp rw - tmpfs tmpfs rw\n\
        90 28 0:32 /@home/u/project/sub /tmp/private rw - btrfs /dev/mapper/root rw\n\
        91 28 0:58 /lab/a\\040b /tmp/bound rw - tmpfs tmpfs rw\n";

    #[test]
    fn folders_are_compared_by_filesystem_and_path_within_it() {
        let at = |a: &str, b: &str| {
            one_inside_the_other(DISK, Path::new(a), Path::new(b)).expect("both held")
        };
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
        let unheld = b"28 26 0:58 / /tmp rw - tmpfs tmpfs rw\n";
        assert!(
            one_inside_the_other(unheld, Path::new("/tmp/a"), Path::new("/home/u")).is_err(),
            "a path no mount holds is an error, not apart"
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

    /// One direction only: a path at or below another on disk, never above it.
    #[test]
    fn at_or_below_is_one_way() {
        let at = |a: &str, b: &str| super::at_or_below(DISK, Path::new(a), Path::new(b)).unwrap();
        assert!(at("/tmp/private/git", "/home/u/project"), "below a bind");
        assert!(at("/home/u/project/sub", "/tmp/private"), "the bind itself");
        assert!(!at("/home/u", "/tmp/private"), "above it");
        assert!(!at("/home/u/other", "/home/u/project"), "beside it");
        assert!(super::at_or_below(b"", Path::new("/a"), Path::new("/b")).is_err());
    }

    #[test]
    fn this_machine_s_own_mounts_are_found() {
        assert!(mounted_here(Path::new("/proc")).unwrap());
        assert!(!holders(Path::new("/proc")).unwrap().is_empty());
        assert!(
            holders(Path::new("/no/such/mount/point"))
                .unwrap()
                .is_empty()
        );
    }

    /// Two processes in one mount namespace that holds the mount; the first one's `mountinfo`
    /// cannot be read, as when it ends between the two reads. The second one still answers for
    /// the namespace. A `proc` that cannot be listed is an error, not "nothing mounted".
    #[test]
    fn a_process_that_ends_mid_read_hides_nothing() {
        let proc = tempfile::tempdir().unwrap();
        for pid in ["10", "20"] {
            std::fs::create_dir_all(proc.path().join(pid).join("ns")).unwrap();
            std::os::unix::fs::symlink("mnt:[4026]", proc.path().join(pid).join("ns/mnt")).unwrap();
        }
        std::fs::write(proc.path().join("20/mountinfo"), INFO).unwrap();
        let at = Path::new("/tmp/a b/mnt");
        assert_eq!(holders_in(proc.path(), at).unwrap(), [20]);
        assert!(holders_in(&proc.path().join("none"), at).is_err());
    }

    #[test]
    fn a_mountinfo_that_cannot_be_read_is_an_error_not_apart() {
        let (a, b) = (Path::new("/home/u/project"), Path::new("/tmp/private"));
        let none = Path::new("/proc/self/no-such-mountinfo");
        assert!(super::one_inside_the_other_by(none, a, b).is_err());
        assert!(super::one_inside_the_other_here(a, b).is_ok());
    }

    /// A mount below a folder is found, and the type of the filesystem that holds a path.
    #[test]
    fn mounts_below_a_folder_and_layered_filesystems_are_found() {
        let info = b"26 1 0:30 /@home /home rw - btrfs /dev/x rw\n\
            40 26 0:30 /@home/u/tools /home/u/state/sub rw - btrfs /dev/x rw\n\
            41 26 0:60 / /home/u/over rw - overlay overlay rw,lowerdir=/l\n\
            42 26 0:61 / /home/u/sshfs rw - fuse.sshfs host: rw\n\
            43 26 0:62 / /home/u/plain rw - fuse /dev/fuse rw\n\
            44 26 0:63 / /home/u/disk rw - fuseblk /dev/sdb rw\n\
            45 26 0:64 / /home/u/ntfs rw - fuseblk.ntfs-3g /dev/sdc rw\n\
            46 26 0:65 / /home/u/crypt rw - ecryptfs /home/.ecryptfs/u rw\n\
            47 26 0:66 / /home/u/ctl rw - fusectl fusectl rw\n";
        assert_eq!(
            super::points_within(info, Path::new("/home/u/state")),
            [Path::new("/home/u/state/sub")]
        );
        assert!(super::points_within(info, Path::new("/home/u/project")).is_empty());
        assert_eq!(
            super::points_within(info, Path::new("/home/u/over")),
            [Path::new("/home/u/over")],
            "a mount at the folder itself"
        );
        let layered = |p: &str| super::layered(info, Path::new(p));
        assert_eq!(layered("/home/u/over/x").as_deref(), Some("overlay"));
        assert_eq!(layered("/home/u/sshfs").as_deref(), Some("fuse.sshfs"));
        assert_eq!(layered("/home/u/plain/x").as_deref(), Some("fuse"));
        assert_eq!(layered("/home/u/disk").as_deref(), Some("fuseblk"));
        assert_eq!(layered("/home/u/ntfs").as_deref(), Some("fuseblk.ntfs-3g"));
        assert_eq!(layered("/home/u/crypt").as_deref(), Some("ecryptfs"));
        assert_eq!(layered("/home/u/ctl"), None);
        assert_eq!(layered("/home/u/state/sub/x"), None);
        assert_eq!(layered("/home/u"), None);
    }

    #[test]
    fn the_type_of_the_last_mount_at_a_point_is_read() {
        let at = Path::new("/tmp/a b/mnt");
        assert_eq!(
            top_mount_type(INFO, at).as_deref(),
            Some(&b"fuse.foldbots-gitfilter"[..])
        );
        let covered = [INFO, b"91 90 0:51 / /tmp/a\\040b/mnt rw - tmpfs lab rw\n"].concat();
        assert_eq!(top_mount_type(&covered, at).as_deref(), Some(&b"tmpfs"[..]));
        assert_eq!(top_mount_type(INFO, Path::new("/tmp")), None);
        assert_eq!(super::filter_type(), "fuse.foldbots-gitfilter");
    }
}
