use super::*;
use std::path::PathBuf;
use std::time::Instant;

#[test]
fn shared_settings_are_read_as_git_reads_them() {
    // Each row as git 2.56.1 read it (exp3/pack-modes-values*.log, config-valueless-*.log).
    let rows: [(Option<&[u8]>, Option<Shared>); 24] = [
        (None, Some(Shared::Group)),
        (Some(b""), Some(Shared::Umask)),
        (Some(b"umask"), Some(Shared::Umask)),
        (Some(b"false"), Some(Shared::Umask)),
        (Some(b"OFF"), Some(Shared::Umask)),
        (Some(b"0"), Some(Shared::Umask)),
        (Some(b"00"), Some(Shared::Umask)),
        (Some(b"group"), Some(Shared::Group)),
        (Some(b"TRUE"), Some(Shared::Group)),
        (Some(b"Yes"), Some(Shared::Group)),
        (Some(b"01"), Some(Shared::Group)),
        (Some(b"all"), Some(Shared::All)),
        (Some(b"everybody"), Some(Shared::All)),
        (Some(b"02"), Some(Shared::All)),
        (Some(b"0640"), Some(Shared::Perm(0o640))),
        (Some(b"06640"), Some(Shared::Perm(0o640))),
        (Some(b"1777"), Some(Shared::Perm(0o777))),
        (Some(b"0400"), None),
        (Some(b"10"), None),
        (Some(b"Umask"), None),
        (Some(b"WORLD"), None),
        (Some(b" true"), None),
        (Some(b"0o640"), None),
        (Some(b"0644x"), None),
    ];
    for (value, read) in rows {
        assert_eq!(
            Shared::parse(value),
            read,
            "{:?}",
            value.map(String::from_utf8_lossy)
        );
    }
    // And the modes each gives a pack written 0644 or 0444 (umask 022) or 0400 (umask 077).
    assert_eq!(Shared::Umask.mode(0o644), 0o444);
    assert_eq!(Shared::Umask.mode(0o400), 0o400);
    assert_eq!(Shared::Group.mode(0o400), 0o440);
    assert_eq!(Shared::All.mode(0o400), 0o444);
    assert_eq!(Shared::Perm(0o640).mode(0o444), 0o440);
    assert_eq!(Shared::Perm(0o600).mode(0o444), 0o400);
}

fn objects() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let objects = dir.path().join("objects");
    std::fs::create_dir_all(objects.join("pack")).expect("mkdir");
    (dir, objects)
}

/// A pack's three files, made up, staged in `staging` as `incoming`.
fn staged(staging: &Staging) -> PathBuf {
    let pack = staging.path().join("incoming.pack");
    for ext in ["pack", "rev", "idx"] {
        // A file a failed move left here is read-only by then.
        let _ = std::fs::remove_file(pack.with_extension(ext));
        std::fs::write(pack.with_extension(ext), ext).expect("write");
    }
    pack
}

/// What a process death does to a staging folder: its lock goes, the folder stays.
fn die(staging: Staging) -> PathBuf {
    let Staging {
        dir, moved, _lock, ..
    } = staging;
    drop((moved, _lock));
    dir.keep()
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("read")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_dead_imports_leftovers_go_and_nothing_else_does() {
    let (_dir, objects) = objects();
    let pack = objects.join("pack");
    // A dead import that moved a whole pack, one that died before its index moved, and one
    // that died while it checked its pack.
    let mut whole = Staging::new(&objects, Shared::Umask).expect("staging");
    let at = staged(&whole);
    assert_eq!(whole.land(&at, "aa", &pack), Ok(Landed::Moved));
    die(whole);
    let mut halfway = Staging::new(&objects, Shared::Umask).expect("staging");
    let at = staged(&halfway);
    assert_eq!(halfway.land(&at, "bb", &pack), Ok(Landed::Moved));
    std::fs::remove_file(pack.join("pack-bb.idx")).expect("rm");
    die(halfway);
    let checking = Staging::new(&objects, Shared::Umask).expect("staging");
    staged(&checking);
    die(checking);
    // Not this crate's to remove: a live import's folder, a folder with no list, a pack
    // nobody listed, and listed names that are not a pack's.
    let live = Staging::new(&objects, Shared::Umask).expect("staging");
    staged(&live);
    std::fs::create_dir(objects.join("foldbots-incoming-unlisted")).expect("mkdir");
    std::fs::write(pack.join("pack-cc.pack"), "theirs").expect("write");
    let odd = objects.join("foldbots-incoming-odd");
    std::fs::create_dir(&odd).expect("mkdir");
    std::fs::write(
        odd.join(MOVED),
        "../config\npack-zz.pack\npack-cc.pack.x\npack-ee.keep\n",
    )
    .expect("w");
    std::fs::write(pack.join("pack-ee.keep"), "").expect("write");
    std::fs::write(objects.join("config"), "").expect("write");
    let live_path = live.path().to_owned();

    let next = Staging::new(&objects, Shared::Umask).expect("staging");
    // Another test's thread forking a child holds, until the child's exec, a copy of every
    // descriptor, a dead import's lock included: the sweep then leaves that folder for a
    // later import. Sweep again until no such copy is held.
    for _ in 0..100 {
        if !pack.join("pack-bb.pack").exists() && listing(&objects).len() == 5 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        sweep(&objects);
    }

    assert_eq!(
        listing(&pack),
        [
            "pack-aa.idx",
            "pack-aa.pack",
            "pack-aa.rev",
            "pack-cc.pack",
            "pack-ee.keep"
        ]
    );
    let mut folders: Vec<String> = listing(&objects)
        .into_iter()
        .filter(|n| n.starts_with(PREFIX))
        .collect();
    folders.sort();
    let mut expected = vec![
        "foldbots-incoming-unlisted".to_owned(),
        live_path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned(),
        next.path()
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned(),
    ];
    expected.sort();
    assert_eq!(folders, expected);
    assert!(objects.join("config").exists());
    assert_eq!(
        listing(&live_path),
        ["incoming.idx", "incoming.pack", "incoming.rev", MOVED]
    );
    drop(live);
    drop(next);
}

#[test]
fn a_failed_move_takes_back_only_what_it_moved() {
    let (_dir, objects) = objects();
    let pack = objects.join("pack");
    let mut staging = Staging::new(&objects, Shared::Umask).expect("staging");
    let at = staged(&staging);
    // A folder where the index goes: its move fails, after the `.pack` and `.rev`.
    std::fs::create_dir(pack.join("pack-dd.idx")).expect("mkdir");
    assert!(matches!(
        staging.land(&at, "dd", &pack),
        Err(Error::Failed(_))
    ));
    assert_eq!(listing(&pack), ["pack-dd.idx"]);
    // A `.pack` of that name already there, not this call's: nothing moves, it stays.
    std::fs::remove_dir(pack.join("pack-dd.idx")).expect("rm");
    std::fs::write(pack.join("pack-dd.pack"), "theirs").expect("write");
    let at = staged(&staging);
    assert!(matches!(
        staging.land(&at, "dd", &pack),
        Err(Error::Failed(_))
    ));
    assert_eq!(listing(&pack), ["pack-dd.pack"]);
    assert_eq!(
        std::fs::read(pack.join("pack-dd.pack")).expect("read"),
        b"theirs"
    );
    // A whole pack of that name: nothing moves.
    std::fs::write(pack.join("pack-dd.idx"), "theirs").expect("write");
    let at = staged(&staging);
    assert_eq!(staging.land(&at, "dd", &pack), Ok(Landed::Present));
    assert_eq!(listing(&pack), ["pack-dd.idx", "pack-dd.pack"]);
}

/// Run by [`a_staging_folder_on_another_filesystem_is_refused`] in a mount namespace of its
/// own, where `objects/pack` under the folder `FOLDBOTS_STORE_PROBE` names is a mount.
#[test]
#[ignore = "run in a mount namespace by a_staging_folder_on_another_filesystem_is_refused"]
fn store_xdev_probe() {
    let Some(root) = std::env::var_os("FOLDBOTS_STORE_PROBE") else {
        return;
    };
    let objects = PathBuf::from(root).join("objects");
    let refused = Staging::new(&objects, Shared::Umask);
    assert!(
        matches!(&refused, Err(Error::Failed(text)) if text.contains("another filesystem")),
        "{:?}",
        refused.err()
    );
    let left: Vec<String> = listing(&objects)
        .into_iter()
        .filter(|n| n.starts_with(PREFIX))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    std::fs::write(objects.join("../probe-ran"), "").expect("mark");
}

#[test]
fn a_staging_folder_on_another_filesystem_is_refused() {
    let (dir, objects) = objects();
    // Control: on one filesystem a staging folder is made.
    drop(Staging::new(&objects, Shared::Umask).expect("staging"));
    let script = "mount -t tmpfs lab \"$1/objects/pack\" || exit 1\n\
                  exec \"$2\" --exact store::tests::store_xdev_probe --ignored --quiet";
    if crate::mounts::in_namespace("FOLDBOTS_STORE_PROBE", dir.path(), script) {
        // The probe's mark is outside the mount: it ran, and left nothing in the store.
        assert!(dir.path().join("probe-ran").exists(), "the probe ran");
        assert_eq!(listing(&objects.join("pack")), Vec::<String>::new());
        assert_eq!(listing(&objects), ["pack"]);
    }
}

#[test]
fn a_pack_another_import_is_moving_in_is_waited_for() {
    let (_dir, objects) = objects();
    let pack = objects.join("pack");
    let mut staging = Staging::new(&objects, Shared::Umask).expect("staging");
    // What an import waits when no test says otherwise: the rest of this test writes over it.
    assert_eq!(staging.another_import, Duration::from_secs(2));
    // Another import of the same objects moved its `.pack` and `.rev` in; its `.idx` follows.
    for ext in ["pack", "rev"] {
        std::fs::write(pack.join(format!("pack-ee.{ext}")), "theirs").expect("write");
    }
    // It follows as soon as the machine lets it, so the wait here has no end that a busy one meets.
    staging.another_import = Duration::from_secs(120);
    let idx = pack.join("pack-ee.idx");
    let other = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::fs::write(idx, "theirs").expect("idx");
    });
    let at = staged(&staging);
    assert_eq!(staging.land(&at, "ee", &pack), Ok(Landed::Present));
    other.join().expect("other import");
    let theirs = |pack: &Path, exts: &[&str]| {
        assert_eq!(
            listing(pack),
            exts.iter()
                .map(|e| format!("pack-ee.{e}"))
                .collect::<Vec<_>>()
        );
        for ext in exts {
            let file = pack.join(format!("pack-ee.{ext}"));
            assert_eq!(std::fs::read(file).expect("read"), b"theirs");
        }
    };
    theirs(&pack, &["idx", "pack", "rev"]);
    // An index that never comes: the move fails once the wait ends, the other's files stay.
    std::fs::remove_file(pack.join("pack-ee.idx")).expect("rm");
    staging.another_import = ANOTHER_IMPORT;
    let at = staged(&staging);
    let started = Instant::now();
    assert!(matches!(
        staging.land(&at, "ee", &pack),
        Err(Error::Failed(_))
    ));
    assert!(started.elapsed() >= ANOTHER_IMPORT);
    theirs(&pack, &["pack", "rev"]);
}

/// Run by [`a_filesystem_that_takes_no_noreplace_rename_is_refused`] with `renameat2` answered
/// `EINVAL`, as on a filesystem that lacks `RENAME_NOREPLACE`, or `0`, as on one that takes the
/// call and replaces the file, in the folder `FOLDBOTS_NOREPLACE_PROBE` names.
#[test]
#[ignore = "run under a seccomp filter by a_filesystem_that_takes_no_noreplace_rename_is_refused"]
fn noreplace_probe() {
    let Some(root) = std::env::var_os("FOLDBOTS_NOREPLACE_PROBE") else {
        return;
    };
    let objects = PathBuf::from(root).join("objects");
    let refused = Staging::new(&objects, Shared::Umask);
    assert!(
        matches!(&refused, Err(Error::Failed(text)) if text.contains("RENAME_NOREPLACE")),
        "{:?}",
        refused.err()
    );
    assert_eq!(listing(&objects), ["pack"], "the staging folder is gone");
    std::fs::write(objects.join("../probe-ran"), "").expect("mark");
}

/// A seccomp filter on x86_64 that answers `renameat2` with the errno its first argument names
/// (`0`: success, the call not made) and lets every other call through, installed by Python's
/// `prctl` before it runs the program its other arguments name.
const NO_RENAMEAT2: &str = r#"
import ctypes, os, struct, sys
ins = [(0x20, 0, 0, 4), (0x15, 0, 3, 0xC000003E), (0x20, 0, 0, 0), (0x15, 0, 1, 316),
       (0x06, 0, 0, 0x00050000 | int(sys.argv[1])), (0x06, 0, 0, 0x7FFF0000)]
code = b"".join(struct.pack("HBBI", *i) for i in ins)
buf = ctypes.create_string_buffer(code, len(code))
class Prog(ctypes.Structure):
    _fields_ = [("len", ctypes.c_ushort), ("filter", ctypes.c_void_p)]
prog = Prog(len(ins), ctypes.addressof(buf))
libc = ctypes.CDLL(None, use_errno=True)
if libc.prctl(38, 1, 0, 0, 0) or libc.prctl(22, 2, ctypes.byref(prog), 0, 0):
    sys.exit("seccomp: errno %d" % ctypes.get_errno())
os.execv(sys.argv[2], sys.argv[2:])
"#;

#[test]
#[cfg(target_arch = "x86_64")]
fn a_filesystem_that_takes_no_noreplace_rename_is_refused() {
    let (dir, objects) = objects();
    // Control: where the rename is refused as it should be, a staging folder is made.
    drop(Staging::new(&objects, Shared::Umask).expect("staging"));
    let exe = std::env::current_exe().expect("exe");
    for errno in ["22", "0"] {
        let ran = dir.path().join("probe-ran");
        let _ = std::fs::remove_file(&ran);
        let out = std::process::Command::new("python3")
            .args(["-I", "-c", NO_RENAMEAT2, errno])
            .arg(&exe)
            .args([
                "--exact",
                "store::tests::noreplace_probe",
                "--ignored",
                "--quiet",
            ])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("FOLDBOTS_NOREPLACE_PROBE", dir.path())
            .output()
            .expect("python3, which this test needs: install it (apt-get install python3)");
        assert!(
            out.status.success(),
            "errno {errno}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(ran.exists(), "the probe ran with errno {errno}");
    }
}
