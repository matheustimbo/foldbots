use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};

use super::{Launcher, Outer, fill, give_when_asked, nul_list, sealed};

fn read_all(fd: std::os::fd::OwnedFd) -> Vec<u8> {
    let mut back = Vec::new();
    File::from(fd).read_to_end(&mut back).expect("read");
    back
}

fn memfd() -> File {
    let flags = MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING;
    File::from(memfd_create("handoff-test", flags).expect("a memory file"))
}

#[test]
fn a_sealed_file_holds_the_bytes_from_its_start_and_takes_no_change() {
    let bytes = b"--unshare-user\0--unshare-pid\0";
    let fd = sealed("handoff-test", bytes).expect("sealed");
    let mut file = File::from(fd);
    assert!(
        file.write_all(b"more").is_err(),
        "a sealed file took a write"
    );
    let mut back = Vec::new();
    file.read_to_end(&mut back).expect("read");
    assert_eq!(back, bytes);
}

#[test]
fn a_short_write_is_an_error() {
    // Three bytes fit, the rest cannot: the file may not grow.
    let file = memfd();
    file.set_len(3).expect("a length");
    fcntl_add_seals(&file, SealFlags::GROW).expect("no growth");
    assert!(fill(file, b"--unshare-user\0").is_err());
}

#[test]
fn a_failed_write_is_an_error() {
    let file = memfd();
    fcntl_add_seals(&file, SealFlags::WRITE).expect("no writes");
    assert!(fill(file, b"--unshare-user\0").is_err());
}

/// A write that succeeds whole can still leave a file that holds something else: here the file
/// already held more than the list, so the list would reach bubblewrap with a tail after it.
/// Only the read-back sees that; the write and the seals both succeed.
#[test]
fn a_file_that_holds_more_than_was_written_is_an_error() {
    let mut file = memfd();
    file.write_all(b"--unshare-user\0--bind\0/\0/\0")
        .expect("a tail");
    file.rewind().expect("rewind");
    let error = fill(file, b"--unshare-user\0").expect_err("a tail after the list");
    assert!(
        error.to_string().contains("reached the memory file"),
        "{error}"
    );
}

#[test]
fn an_empty_list_is_written_whole_too() {
    assert_eq!(read_all(fill(memfd(), b"").expect("empty")), b"");
}

#[test]
fn a_nul_inside_an_argument_is_refused() {
    let list = nul_list(&["--protect", "a"]).expect("plain");
    assert_eq!(list, b"--protect\0a\0");
    assert!(nul_list(&["--protect", "a\0--mount"]).is_err());
}

/// A stand-in for bubblewrap that records its arguments, what descriptors 3 and 4 hold, and
/// its folder, and whether its environment holds anything but `PATH` and what a shell adds.
fn recorder(dir: &Path) -> PathBuf {
    let script = dir.join("bwrap");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nprintf '%s\\0' \"$@\" > {o}.argv\n\
             for fd in 3 4; do [ -e /proc/$$/fd/$fd ] && /usr/bin/cat /proc/$$/fd/$fd > {o}.fd$fd; done\n\
             pwd -P > {o}.cwd\n\
             if /usr/bin/env | /usr/bin/grep -q -v -E '^(PATH|PWD|SHLVL|_)='; \
             then echo dirty; else echo clean; fi > {o}.env\n",
            o = dir.join("recorded").display()
        ),
    )
    .expect("a script");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("mode");
    script
}

#[test]
fn the_options_and_the_plan_go_on_descriptors_and_only_the_program_on_the_command_line() {
    let dir = tempfile::tempdir().expect("a folder");
    let options = ["--unshare-user", "--dev-bind", "/", "/"];
    let program: Vec<OsString> = vec!["/usr/bin/launcher".into(), "inner".into()];
    let plan = br#"{"mount":"/a/b"}"#;
    let outer = Outer::new(
        &recorder(dir.path()),
        &options,
        &program,
        plan,
        &[("PATH", "/usr/bin:/bin".as_ref())],
    )
    .expect("a command");
    let lock = tempfile::tempfile().expect("a file");
    let status = outer.spawn().expect("start").wait(&lock).expect("wait");
    assert!(status.success());
    let read = |what: &str| std::fs::read(dir.path().join(format!("recorded.{what}")));
    assert_eq!(
        read("argv").expect("argv"),
        b"--args\x004\x00--\x00/usr/bin/launcher\x00inner\x00"
    );
    assert_eq!(
        read("fd4").expect("fd 4"),
        nul_list(&options).expect("list")
    );
    assert_eq!(read("fd3").expect("fd 3"), plan);
    assert_eq!(read("env").expect("env"), b"clean\n");
    // Not the caller's, which is the bot's project.
    assert_eq!(read("cwd").expect("cwd"), b"/\n");
}

#[test]
fn no_options_or_no_program_is_refused() {
    let program: Vec<OsString> = vec!["/usr/bin/launcher".into()];
    let bwrap = Path::new("/usr/bin/bwrap");
    let env = [("PATH", "/usr/bin".as_ref())];
    let outer =
        |options: &[&str], program: &[OsString]| Outer::new(bwrap, options, program, b"{}", &env);
    assert!(outer(&[], &program).is_err());
    assert!(outer(&["--unshare-user"], &[]).is_err());
}

/// What is sent before it is asked for would be held by every process that has the socket, those of
/// bubblewrap's that may wait for ever among them.
#[test]
fn the_lock_goes_only_to_one_that_asks_and_stays_with_it() {
    let dir = tempfile::tempdir().expect("a folder");
    let at = dir.path().join("lock");
    let open = || File::create(&at).expect("the lock's file");
    // A process that another test starts holds what this one had until it runs.
    let comes_free = || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        crate::inner::eventually(deadline, || open().try_lock().is_ok())
    };
    let lock = open();
    lock.lock().expect("the lock");
    let (launcher, inner) = UnixStream::pair().expect("a socket");
    let gives = std::thread::spawn(move || {
        give_when_asked(&launcher, &lock).expect("given");
        // The launcher's end: its own copy goes, and the socket.
    });
    inner.set_nonblocking(true).expect("no wait");
    std::thread::sleep(std::time::Duration::from_millis(100));
    let early = (&inner)
        .read(&mut [0])
        .expect_err("sent before it was asked for");
    assert_eq!(early.kind(), std::io::ErrorKind::WouldBlock);
    inner.set_nonblocking(false).expect("a wait");

    let inner = Launcher(inner);
    let held = inner.lock().expect("the lock");
    gives.join().expect("the launcher's side");
    assert!(open().try_lock().is_err(), "free once the launcher ended");
    inner.ended();
    drop(held);
    assert!(comes_free());
}

#[test]
fn no_lock_comes_from_a_launcher_that_is_gone() {
    let (launcher, inner) = UnixStream::pair().expect("a socket");
    drop(launcher);
    assert!(Launcher(inner).lock().is_err());
}
