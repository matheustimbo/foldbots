//! Starting and stopping the daemon.

use super::*;

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn lifecycle_ready_then_clean_stop_leaves_nothing() {
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    assert!(mounted(&lab.mnt));
    let fstype = fs::read_to_string("/proc/self/mountinfo")
        .unwrap()
        .lines()
        .find(|l| l.split(' ').nth(4) == Some(lab.mnt.to_str().unwrap()))
        .map(|l| {
            l.split(" - ")
                .nth(1)
                .unwrap_or_default()
                .split(' ')
                .next()
                .unwrap_or_default()
                .to_string()
        });
    assert_eq!(fstype.as_deref(), Some("fuse.foldbots-gitfilter"));
    filter.stop();
    assert!(
        eventually(Duration::from_secs(10), || processes_naming(&lab.root)
            .is_empty()),
        "{:?}",
        processes_naming(&lab.root)
    );
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn lifecycle_a_kill_removes_the_mount() {
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    filter.kill();
    assert!(
        eventually(Duration::from_secs(10), || !mounted(&lab.mnt)),
        "the mount outlived a SIGKILL of the daemon"
    );
    assert!(
        eventually(Duration::from_secs(10), || processes_naming(&lab.root)
            .is_empty()),
        "{:?}",
        processes_naming(&lab.root)
    );
    // The mount point is usable again.
    lab.filter(&[]).stop();
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn lifecycle_a_second_start_on_the_same_mount_point_is_refused() {
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    let (status, err) = refused(&lab.project, &lab.botgit, &lab.mnt);
    assert_eq!(status.code(), Some(1), "{err}");
    assert!(err.contains("already mounted"), "{err}");
    assert_eq!(
        fs::read_to_string(lab.mnt.join("README.md")).unwrap(),
        "# lab project\n",
        "the first mount still serves"
    );
    filter.stop();
}

/// Kills what it holds when dropped, so a failing test leaves no process behind.
struct Reaper(Vec<std::process::Child>);

impl Drop for Reaper {
    fn drop(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// M1: a stop signal ends the daemon within its deadline even while a process holds a file and
/// its working folder on the mount, and every later request on what it holds fails.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn lifecycle_a_stop_ends_the_daemon_while_the_mount_is_held() {
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    let held = fs::File::open(lab.mnt.join("README.md")).unwrap();
    let held_dir = fs::File::open(lab.mnt.join("src")).unwrap();
    let mut reaper = Reaper(vec![
        Command::new("sleep")
            .arg("60")
            .current_dir(lab.mnt.join("src"))
            .spawn()
            .unwrap(),
    ]);
    reaper.0.push(filter.take());
    let started = Instant::now();
    signal(&reaper.0[1], rustix::process::Signal::TERM);
    // Within the deadline the daemon still runs, and already refuses what it is asked.
    std::thread::sleep(Duration::from_millis(500));
    let mut early = [0u8; 8];
    let early = (&held).read(&mut early);
    let alive = reaper.0[1].try_wait().unwrap().is_none();
    let status = wait_for(
        &mut reaper.0[1],
        limits::STOP_DEADLINE + Duration::from_secs(5),
    );
    let took = started.elapsed();
    assert!(
        status.is_some(),
        "the daemon still runs after a stop signal"
    );
    assert!(status.unwrap().success());
    assert!(
        took <= limits::STOP_DEADLINE + Duration::from_secs(1),
        "{took:?}"
    );
    assert!(
        alive,
        "the daemon ended before its deadline, so the early read proves nothing"
    );
    assert!(
        early.is_err(),
        "a read on a held file worked after the stop signal"
    );
    assert!(!mounted(&lab.mnt));
    let mut buf = [0u8; 8];
    assert!(
        (&held).read(&mut buf).is_err(),
        "a read on a held file still works"
    );
    assert!(
        rustix::fs::openat(&held_dir, "main.c", OFlags::RDONLY, Mode::empty()).is_err(),
        "a lookup in a held folder still works"
    );
    drop((held, held_dir, reaper));
}

/// M1: a stop signal that arrives while the mount is being made ends the daemon without the
/// ready line. A slow mount helper holds the daemon in mounting.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn lifecycle_a_stop_during_mounting_prints_no_ready_line() {
    let lab = Lab::new();
    let helper = String::from_utf8(
        Command::new("sh")
            .args(["-c", "command -v fusermount3"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let slow = lab.root.join("slow-fusermount3");
    fs::write(
        &slow,
        format!("#!/bin/sh\nsleep 1\nexec {} \"$@\"\n", helper.trim()),
    )
    .unwrap();
    fs::set_permissions(&slow, fs::Permissions::from_mode(0o755)).unwrap();
    let mut cmd = Command::new(support::BIN);
    cmd.env("FUSERMOUNT_PATH", &slow);
    let mut child = spawn_with(cmd, &lab.project, &lab.botgit, &lab.mnt, &[]);
    std::thread::sleep(Duration::from_millis(300));
    signal(&child, rustix::process::Signal::TERM);
    let status = wait_for(&mut child, Duration::from_secs(20));
    let mut out = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    let _ = child.kill();
    let _ = child.wait();
    assert!(status.is_some_and(|s| s.success()), "{status:?}");
    assert_eq!(out, "", "printed the ready line after a stop signal");
    assert!(eventually(Duration::from_secs(10), || !mounted(&lab.mnt)));
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn start_accepts_every_shape_of_the_owner_s_git() {
    let lab = Lab::new();
    let linked = lab.root.join("linked");
    lab.git_ok(
        &lab.project,
        ["worktree", "add", "-q", linked.to_str().unwrap()],
    );
    let symlinked = lab.root.join("symlinked");
    fs::create_dir(&symlinked).unwrap();
    symlink(lab.project.join(".git"), symlinked.join(".git")).unwrap();
    for project in [&lab.project, &linked, &symlinked] {
        Filter::start(project, &lab.botgit, &lab.mnt, &[]).stop();
    }
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn start_refusals() {
    let lab = Lab::new();
    let check = |project: &Path, botgit: &Path, mnt: &Path, why: &str| {
        let (status, err) = refused(project, botgit, mnt);
        assert_eq!(status.code(), Some(1), "{why}: {err}");
        assert!(err.contains(why), "expected {why:?} in {err:?}");
        assert!(!mounted(mnt));
    };
    let (p, g, m) = (
        lab.project.as_path(),
        lab.botgit.as_path(),
        lab.mnt.as_path(),
    );
    check(p, g, &lab.root.join("missing"), "does not exist");
    fs::write(m.join("x"), "").unwrap();
    check(p, g, m, "is not empty");
    fs::remove_file(m.join("x")).unwrap();
    symlink(m, lab.root.join("mnt-link")).unwrap();
    check(p, g, &lab.root.join("mnt-link"), "is a symlink");
    fs::create_dir(p.join("inner")).unwrap();
    check(p, g, &p.join("inner"), "is inside the project");
    fs::create_dir(g.join("inner")).unwrap();
    check(p, g, &g.join("inner"), "is inside the bot's git directory");
    check(
        &lab.root.join("nowhere"),
        g,
        m,
        "cannot open the project folder",
    );

    check(p, &lab.root.join("nowhere"), m, "the bot's git directory");
    symlink(g, lab.root.join("git-link")).unwrap();
    check(p, &lab.root.join("git-link"), m, "is a symlink");
    fs::write(lab.root.join("git-file"), "").unwrap();
    check(p, &lab.root.join("git-file"), m, "is not a folder");
    check(p, Path::new("/usr"), m, "is not owned by this user");
    check(p, &p.join("src"), m, "is inside the project");
    check(p, p.join(".git").as_path(), m, "is inside the project");
    check(p, &lab.root, m, "holds the project");
    fs::write(g.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    check(p, g, m, "holds an entry named HEAD");
}

/// A backing folder on a filesystem the daemon does not know to be case-sensitive is refused, by
/// its type: here the filter's own mount.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn start_refuses_an_unknown_filesystem() {
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    let other = lab.root.join("m2");
    fs::create_dir(&other).unwrap();
    let (status, err) = refused(&lab.mnt, &lab.botgit, &other);
    let (status2, err2) = refused(&lab.source, &lab.mnt.join("src"), &other);
    filter.stop();
    assert_eq!(status.code(), Some(1), "{err}");
    assert!(err.contains("fuse"), "{err}");
    assert_eq!(status2.code(), Some(1), "{err2}");
    assert!(err2.contains("fuse"), "{err2}");
}

/// A project on a case-insensitive folder is refused. In such a folder Linux also ignores some
/// Unicode characters: `.g\u{200d}it` and `.git\u{ad}` reach `.git` (measured on 7.3).
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn start_refuses_a_casefold_project() {
    let lab = Lab::new();
    // A folder on a filesystem with casefold support that this user may write, when the host
    // prepared one (CI does, on an ext4 image, for kernels older than 6.13). Otherwise a tmpfs with
    // casefold, mounted in a user namespace.
    let out = match std::env::var_os("FOLDBOTS_GITFILTER_CASEFOLD") {
        Some(dir) => {
            let cf = tempfile::tempdir_in(&dir).unwrap();
            let project = cf.path().join("p");
            fs::create_dir(&project).unwrap();
            let chattr = Command::new("chattr")
                .arg("+F")
                .arg(&project)
                .output()
                .unwrap();
            assert!(
                chattr.status.success(),
                "FOLDBOTS_GITFILTER_CASEFOLD must name a folder on a filesystem with casefold \
                 support. It said: {}",
                String::from_utf8_lossy(&chattr.stderr)
            );
            fs::create_dir(project.join(".git")).unwrap();
            Command::new(support::BIN)
                .arg("--project")
                .arg(&project)
                .arg("--bot-git")
                .arg(&lab.botgit)
                .arg("--mount")
                .arg(&lab.mnt)
                .output()
                .unwrap()
        }
        None => {
            let script = format!(
                "set -e; mount -t tmpfs -o casefold none {cf}; mkdir {cf}/p; chattr +F {cf}/p; \
                 mkdir {cf}/p/.git; exec {bin} --project {cf}/p --bot-git {g} --mount {mnt}",
                cf = lab.root.join("cf").display(),
                bin = support::BIN,
                g = lab.botgit.display(),
                mnt = lab.mnt.display(),
            );
            fs::create_dir(lab.root.join("cf")).unwrap();
            let out = Command::new("unshare")
                .args(["-Urm", "sh", "-c", &script])
                .output()
                .unwrap();
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(
                !err.contains("unshare:") && !err.contains("mount:") && !err.contains("chattr:"),
                "this test needs unprivileged user namespaces and tmpfs with casefold (Linux 6.13 \
                 or later). On Ubuntu: sudo sysctl kernel.apparmor_restrict_unprivileged_userns=0. \
                 On an older kernel, set FOLDBOTS_GITFILTER_CASEFOLD to a folder on an ext4 \
                 filesystem made with `mkfs.ext4 -O casefold`. It said: {err}"
            );
            out
        }
    };
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(err.contains("casefold"), "{err}");
}

/// M2: the daemon raises its soft limit on open files to the hard one, and refuses to start when
/// the hard one is below its handle caps plus the descriptors it keeps spare to unmount.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn start_needs_descriptors_for_its_caps() {
    let lab = Lab::new();
    let need = (limits::FILE_HANDLES + limits::DIR_HANDLES) as u64 + limits::SPARE_DESCRIPTORS;
    let mut low = Command::new("/bin/sh");
    let script = format!("ulimit -n {} && exec \"$0\" \"$@\"", need - 1);
    low.args(["-c", &script, support::BIN]);
    let (status, err) = refused_with(low, &lab.project, &lab.botgit, &lab.mnt);
    assert_eq!(status.code(), Some(1), "{err}");
    assert!(err.contains("RLIMIT_NOFILE"), "{err}");

    let mut soft = Command::new("/bin/sh");
    soft.args(["-c", "ulimit -S -n 64 && exec \"$0\" \"$@\"", support::BIN]);
    let filter = Filter::start_with(soft, &lab.project, &lab.botgit, &lab.mnt, &[]);
    let opened: Vec<_> = (0..200)
        .map(|_| fs::File::open(lab.mnt.join("README.md")).map_err(errno))
        .collect();
    let failed = opened.iter().filter(|o| o.is_err()).count();
    drop(opened);
    filter.stop();
    assert_eq!(failed, 0, "a soft limit of 64 was not raised");
}
