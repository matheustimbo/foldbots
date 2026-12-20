//! The daemon's mechanics: paths after renames, unlinked files, modes, and caps.

use super::*;

/// M3: a rename that changes nothing leaves every path the daemon knows as it was.
///
/// The kernel answers most such renames itself and never sends them, so this test can pass
/// whatever the daemon does with one. The proof is in the unit tests that send it directly:
/// `ops::tests` (a rename between two names of one file) and `table::tests`.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn a_rename_that_changes_nothing_keeps_the_paths() {
    let lab = Lab::new();
    let filter = lab.filter(&["t3.json"]);
    let m = lab.mnt.as_path();
    fs::write(m.join("a"), "a\n").unwrap();
    fs::hard_link(m.join("a"), m.join("b")).unwrap();
    assert_eq!(rustix::fs::rename(m.join("a"), m.join("a")), Ok(()));
    assert_eq!(rustix::fs::rename(m.join("a"), m.join("b")), Ok(()));
    let seen = [
        rustix::fs::chmod(m.join("a"), Mode::from_raw_mode(0o600)),
        fs::write(m.join("b"), "b\n").map_err(errno),
        rustix::fs::rename(m.join("b"), m.join("c")),
        rustix::fs::chmod(m.join("c"), Mode::from_raw_mode(0o640)),
    ];
    filter.stop();
    assert_eq!(seen, [Ok(()); 4]);
    assert_eq!(fs::read_to_string(lab.project.join("a")).unwrap(), "b\n");
    assert_eq!(
        fs::metadata(lab.project.join("c")).unwrap().mode() & 0o777,
        0o640
    );
}

/// M4: a file that is open and then unlinked can still be truncated, chmodded and touched
/// through its handle, judged by where it last was.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn an_unlinked_open_file_keeps_working() {
    let lab = Lab::new();
    fs::write(lab.project.join("t3.json"), "{}\n").unwrap();
    let filter = lab.filter(&["t3.json"]);
    let m = lab.mnt.as_path();
    fs::write(m.join("tmp.txt"), "abcdef").unwrap();
    let f = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(m.join("tmp.txt"))
        .unwrap();
    fs::remove_file(m.join("tmp.txt")).unwrap();
    let now = rustix::fs::Timespec {
        tv_sec: 2_000_000,
        tv_nsec: 0,
    };
    let times = rustix::fs::Timestamps {
        last_access: now,
        last_modification: now,
    };
    let seen = [
        f.set_len(2).map_err(errno),
        rustix::fs::fchmod(&f, Mode::from_raw_mode(0o600)),
        rustix::fs::futimens(&f, &times),
    ];
    let meta = f.metadata().unwrap();
    // The protected file, opened to read, then removed by the owner: changes by handle are
    // judged by its last path and still refused.
    let protected = fs::File::open(m.join("t3.json")).unwrap();
    fs::remove_file(lab.project.join("t3.json")).unwrap();
    let refused = [
        rustix::fs::fchmod(&protected, Mode::from_raw_mode(0o777)),
        rustix::fs::futimens(&protected, &times),
    ];
    drop((f, protected));
    filter.stop();
    assert_eq!(seen, [Ok(()); 3]);
    assert_eq!(
        (meta.len(), meta.mode() & 0o777, meta.mtime()),
        (2, 0o600, 2_000_000)
    );
    assert_eq!(refused, [Err(Errno::PERM); 2]);
}

/// M5: the owner's umask applies to every create and mode change, and the roots keep their mode.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn modes_follow_the_owner_s_umask() {
    let lab = Lab::new();
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", "umask 022 && exec \"$0\" \"$@\"", support::BIN]);
    let filter = Filter::start_with(cmd, &lab.project, &lab.botgit, &lab.mnt, &[]);
    let script = "umask 0 && : > f && mkdir d && : > g && chmod 777 g && : > .git/x";
    let out = Command::new("/bin/sh")
        .args(["-c", script])
        .current_dir(&lab.mnt)
        .output()
        .unwrap();
    let roots = [
        rustix::fs::chmod(&lab.mnt, Mode::from_raw_mode(0o700)),
        rustix::fs::chmod(lab.mnt.join(".git"), Mode::from_raw_mode(0o700)),
    ];
    filter.stop();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mode = |path: &Path| fs::metadata(path).unwrap().mode() & 0o7777;
    assert_eq!(
        [
            mode(&lab.project.join("f")),
            mode(&lab.project.join("d")),
            mode(&lab.project.join("g")),
            mode(&lab.botgit.join("x"))
        ],
        [0o644, 0o755, 0o755, 0o644]
    );
    assert_eq!(roots, [Err(Errno::PERM); 2]);
}

/// M6: `O_DIRECT` is not passed on, so an unaligned buffer writes.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn direct_io_is_served_through_the_page_cache() {
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    let written = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(OFlags::DIRECT.bits() as i32)
        .open(lab.mnt.join("direct.txt"))
        .and_then(|mut f| f.write_all(&b"xabc"[1..]))
        .map_err(errno);
    filter.stop();
    assert_eq!(written, Ok(()));
    assert_eq!(fs::read(lab.project.join("direct.txt")).unwrap(), b"abc");
}

fn raise_open_file_limit() {
    use rustix::process::{Resource, getrlimit, setrlimit};
    let mut limit = getrlimit(Resource::Nofile);
    limit.current = limit.maximum;
    setrlimit(Resource::Nofile, limit).unwrap();
}

/// Opens until the daemon has room again, for up to five seconds.
fn retry_open(open: impl Fn() -> std::io::Result<()>) -> Result<(), Errno> {
    let started = Instant::now();
    loop {
        match open().map_err(errno) {
            Err(Errno::NFILE) if started.elapsed() < Duration::from_secs(5) => {
                std::thread::sleep(Duration::from_millis(20));
            }
            other => return other,
        }
    }
}

/// M2: open handles are capped per mount. Over the cap the open fails and nothing else changes.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn open_handles_are_capped() {
    raise_open_file_limit();
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    let file = lab.mnt.join("README.md");
    let dir = lab.mnt.join("src");
    let mut files: Vec<_> = (0..limits::FILE_HANDLES)
        .map(|_| fs::File::open(&file).unwrap())
        .collect();
    let over = fs::File::open(&file).map_err(errno);
    // The kernel sends a release after the close returns, so the room comes back shortly.
    files.pop();
    let again = retry_open(|| fs::File::open(&file).map(drop));
    drop(files);
    let mut dirs: Vec<_> = (0..limits::DIR_HANDLES)
        .map(|_| fs::read_dir(&dir).unwrap())
        .collect();
    let dir_over = fs::read_dir(&dir).map(|_| ()).map_err(errno);
    dirs.pop();
    let dir_again = retry_open(|| fs::read_dir(&dir).map(drop));
    drop(dirs);
    filter.stop();
    assert_eq!(over.map(|_| ()), Err(Errno::NFILE));
    assert_eq!(again, Ok(()));
    assert_eq!(dir_over, Err(Errno::NFILE));
    assert_eq!(dir_again, Ok(()));
}

/// M2: the paths the daemon records for one file are capped.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn recorded_links_per_file_are_capped() {
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    let m = lab.mnt.as_path();
    fs::write(m.join("l0"), "x\n").unwrap();
    let made: Vec<_> = (1..limits::LINKS_PER_NODE)
        .map(|i| rustix::fs::link(m.join("l0"), m.join(format!("l{i}"))))
        .collect();
    let over = rustix::fs::link(m.join("l0"), m.join("over"));
    filter.stop();
    assert!(made.iter().all(Result::is_ok), "{made:?}");
    assert_eq!(over, Err(Errno::MLINK));
    assert!(!lab.project.join("over").exists());
}

/// M2: the walk that looks for a repository below a folder being moved is bounded. Past the
/// bound the move fails with `EXDEV`, which tools answer by copying.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn the_walk_below_a_moved_folder_is_bounded() {
    let lab = Lab::new();
    for (dir, count) in [("small", 10), ("big", limits::WALK_ENTRIES + 1)] {
        let d = lab.project.join(dir);
        fs::create_dir(&d).unwrap();
        for i in 0..count {
            fs::write(d.join(i.to_string()), "").unwrap();
        }
    }
    let filter = lab.filter(&[]);
    let m = lab.mnt.as_path();
    let seen = [
        rustix::fs::rename(m.join("small"), m.join("small2")),
        rustix::fs::rename(m.join("big"), m.join("big2")),
    ];
    filter.stop();
    assert_eq!(seen, [Ok(()), Err(Errno::XDEV)]);
    assert!(lab.project.join("big").is_dir());
}

/// D4: a folder the bot locks with `chmod 000` it can unlock and remove.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn a_folder_the_bot_locked_can_be_unlocked() {
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    let d = lab.mnt.join("d");
    fs::create_dir(&d).unwrap();
    fs::write(d.join("f"), "f\n").unwrap();
    let seen = [
        rustix::fs::chmod(&d, Mode::from_raw_mode(0o000)),
        rustix::fs::chmod(&d, Mode::from_raw_mode(0o755)),
        fs::remove_dir_all(&d).map_err(errno),
    ];
    filter.stop();
    if lab.project.join("d").exists() {
        fs::set_permissions(lab.project.join("d"), fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert_eq!(seen, [Ok(()); 3]);
    assert!(!lab.project.join("d").exists());
}

/// E1: a folder the owner left readable but not searchable (mode `0400`) that holds `HEAD` and
/// `commondir` has a repository's shape. Neither it nor its parent moves through the mount.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn a_repository_the_walk_cannot_search_does_not_move() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        let r = lab.project.join("a/r");
        fs::create_dir_all(&r).unwrap();
        fs::write(r.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(r.join("commondir"), "..\n").unwrap();
        fs::set_permissions(&r, fs::Permissions::from_mode(0o400)).unwrap();
        let filter = at_filter.then(|| lab.filter(&[]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        let moved = [
            fs::rename(at.join("a/r"), at.join("a/r2")).map_err(errno),
            fs::rename(at.join("a"), at.join("a2")).map_err(errno),
        ];
        if let Some(filter) = filter {
            filter.stop();
        }
        let status = Command::new("chmod")
            .args(["-R", "u+rwx"])
            .arg(&lab.project)
            .status()
            .unwrap();
        assert!(status.success());
        if at_filter {
            assert_eq!(moved, [Err(Errno::PERM); 2]);
            assert!(lab.project.join("a/r/HEAD").exists());
        } else {
            assert_eq!(moved, [Ok(()); 2], "control");
        }
    }
}
