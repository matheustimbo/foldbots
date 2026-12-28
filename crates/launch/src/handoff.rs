//! What a program of the launcher's chain must not take on its command line, where every local
//! user reads it: the namespace bubblewrap's options, the plan its inner half runs, and the
//! filter's arguments. Each goes on a sealed memory file, written whole and read back before the
//! program starts, so a failed or short write stops the start instead of running with less.
//!
//! And the lock, which the launcher gives to its inner half once that one runs and asks for it
//! ([`Session`], [`Launcher`]). A process bubblewrap has not made into the inner half yet may wait
//! for ever, and so never holds it: the first process of a namespace waits for bubblewrap's monitor
//! to let it go on, which a monitor that ends first never does.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, IoSlice, IoSliceMut, Read, Seek, SeekFrom, Write};
use std::mem::MaybeUninit;
use std::net::Shutdown;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use command_fds::{CommandFdExt, FdMapping};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{MemfdFlags, OFlags, SealFlags, fcntl_add_seals, fcntl_get_seals, memfd_create};
use rustix::io::{Errno, retry_on_intr};
use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags, recvmsg, sendmsg,
};
use rustix::process::{
    Pid, PidfdFlags, PidfdGetfdFlags, Signal, WaitId, WaitIdOptions, getpid, kill_process_group,
    pidfd_getfd, pidfd_open, pidfd_send_signal, waitid,
};

/// The descriptor the inner half reads its plan from.
pub const PLAN_FD: i32 = 3;
/// The descriptor bubblewrap reads its options from, with `--args`.
pub const ARGS_FD: i32 = 4;
/// The inner half's end of a socket whose other end only the launcher holds: the lock comes over
/// it, and it ends when the launcher does.
pub const LAUNCHER_FD: i32 = 5;

/// How long the inner half has to ask for its lock: as long as the filter has to mount.
pub const ASKS_WITHIN: Duration = Duration::from_secs(30);

/// What the plan's memory file is called.
const PLAN: &str = "foldbots-plan";

/// The seals of a file that no one can change.
pub(crate) const SEALS: SealFlags = SealFlags::SEAL
    .union(SealFlags::SHRINK)
    .union(SealFlags::GROW)
    .union(SealFlags::WRITE);

/// A sealed, close-on-exec memory file named `name` that holds `bytes`, read from its start.
pub fn sealed(name: &str, bytes: &[u8]) -> io::Result<OwnedFd> {
    let flags = MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING;
    fill(File::from(memfd_create(name, flags)?), bytes)
}

/// Writes `bytes` to `file`, reads them back, seals it against any change, and rewinds it.
fn fill(mut file: File, bytes: &[u8]) -> io::Result<OwnedFd> {
    file.write_all(bytes)?;
    file.seek(SeekFrom::Start(0))?;
    let mut back = Vec::with_capacity(bytes.len());
    file.read_to_end(&mut back)?;
    if back != bytes {
        return Err(io::Error::other(format!(
            "{} of {} bytes reached the memory file",
            back.len(),
            bytes.len()
        )));
    }
    fcntl_add_seals(&file, SEALS)?;
    file.seek(SeekFrom::Start(0))?;
    Ok(file.into())
}

/// `args`, each followed by a NUL, as bubblewrap's `--args` and the filter read them. An argument
/// that holds a NUL is refused: it would read as two.
pub fn nul_list<S: AsRef<OsStr>>(args: &[S]) -> io::Result<Vec<u8>> {
    let mut list = Vec::new();
    for (at, arg) in args.iter().enumerate() {
        let bytes = arg.as_ref().as_encoded_bytes();
        if bytes.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("argument {at} holds a NUL byte"),
            ));
        }
        list.extend_from_slice(bytes);
        list.push(0);
    }
    Ok(list)
}

/// Bubblewrap at `bwrap` with `options` on [`ARGS_FD`] and `plan` on [`PLAN_FD`] for `program`,
/// the one thing on its command line. Its environment is `env` alone, and it starts in a
/// process group of its own.
///
/// `program` gets the socket to this process on [`LAUNCHER_FD`], besides the plan.
///
/// [`Outer::spawn`] takes it by value: bubblewrap reads its options once, and started again it
/// would find them gone and run `program` with none.
pub struct Outer {
    command: Command,
    launcher: UnixStream,
}

impl Outer {
    pub fn new(
        bwrap: &Path,
        options: &[&str],
        program: &[OsString],
        plan: &[u8],
        env: &[(&str, &OsStr)],
    ) -> io::Result<Outer> {
        if options.is_empty() || program.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "bubblewrap needs options and a program",
            ));
        }
        let (launcher, inner) = UnixStream::pair()?;
        let mut command = Command::new(bwrap);
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        command
            // Bubblewrap says its folder in `PWD`: the caller's, the project, stays out of it.
            .current_dir("/")
            .arg("--args")
            .arg(ARGS_FD.to_string())
            .arg("--")
            .args(program)
            .env_clear()
            .envs(env.iter().copied())
            .fd_mappings(vec![
                FdMapping {
                    parent_fd: sealed(PLAN, plan)?,
                    child_fd: PLAN_FD,
                },
                FdMapping {
                    parent_fd: sealed("foldbots-namespace-args", &nul_list(options)?)?,
                    child_fd: ARGS_FD,
                },
                FdMapping {
                    parent_fd: inner.into(),
                    child_fd: LAUNCHER_FD,
                },
            ])
            .map_err(io::Error::other)?;
        Ok(Outer { command, launcher })
    }

    pub fn spawn(mut self) -> io::Result<Session> {
        let monitor = self.command.spawn()?;
        Ok(Session {
            monitor,
            launcher: self.launcher,
        })
    }
}

/// The word this program starts itself again with, as the keeper of a bot with no wall.
pub const KEEPER: &str = "keep";

/// Starts `me`, this program, as the keeper ([`crate::open`]): the plan on [`PLAN_FD`], a socket to this
/// process on [`LAUNCHER_FD`], in a process group of its own, with this one's streams and folder and nothing
/// of its environment but `label`. The socket comes back too, and tells the keeper of this process's end.
pub fn keeper(
    me: &Path,
    plan: &[u8],
    label: Option<(&str, &String)>,
) -> io::Result<(Child, UnixStream)> {
    let (launcher, keeper) = UnixStream::pair()?;
    let mut command = Command::new(me);
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let child = command
        .arg(KEEPER)
        .env_clear()
        .envs(label)
        .fd_mappings(vec![
            FdMapping {
                parent_fd: sealed(PLAN, plan)?,
                child_fd: PLAN_FD,
            },
            FdMapping {
                parent_fd: keeper.into(),
                child_fd: LAUNCHER_FD,
            },
        ])
        .map_err(io::Error::other)?
        .spawn()?;
    Ok((child, launcher))
}

/// The namespace while it runs, as the launcher holds it.
pub struct Session {
    /// The bubblewrap that watches the namespace, the first of its process group.
    pub monitor: Child,
    /// Open until this process ends, or the namespace has.
    launcher: UnixStream,
}

impl Session {
    /// Waits for the namespace to end, and gives the inner half `lock` when it asks. The bubblewrap
    /// that watches it may be killed before it let the namespace's first process go on, which then
    /// waits for ever, so all of the group is killed with it.
    ///
    /// An error when the lock could not be given, once all of the group is killed: the inner half
    /// would wait for it, and this process for the inner half.
    pub fn wait(self, lock: &File) -> io::Result<std::process::ExitStatus> {
        self.wait_within(ASKS_WITHIN, lock)
    }

    fn wait_within(mut self, asks: Duration, lock: &File) -> io::Result<std::process::ExitStatus> {
        let group = Pid::from_child(&self.monitor);
        let given = self.give(group, asks, lock);
        if given.is_err() {
            let _ = kill_process_group(group, Signal::KILL);
            let _ = self.launcher.shutdown(Shutdown::Both);
        }
        // Not reaped yet, so no other group has its number.
        let ended = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
        retry_on_intr(|| waitid(WaitId::Pid(group), ended))?;
        let _ = kill_process_group(group, Signal::KILL);
        let status = self.monitor.wait();
        given.and(status)
    }

    /// Gives the inner half `lock` when it asks, within `asks`. One that ended needs none.
    fn give(&self, monitor: Pid, asks: Duration, lock: &File) -> io::Result<()> {
        let ends = pidfd_open(monitor, PidfdFlags::empty())?;
        let mut fds = [
            PollFd::new(&ends, PollFlags::IN),
            PollFd::new(&self.launcher, PollFlags::IN),
        ];
        let until = Instant::now() + asks;
        let ready = retry_on_intr(|| {
            let left = until.saturating_duration_since(Instant::now());
            let left = Timespec {
                tv_sec: left.as_secs() as i64,
                tv_nsec: left.subsec_nanos().into(),
            };
            poll(&mut fds, Some(&left))
        })?;
        if ready == 0 {
            return Err(io::Error::other(format!(
                "it was not asked for in {asks:?}"
            )));
        }
        if !fds[0].revents().is_empty() {
            return Ok(());
        }
        give_when_asked(&self.launcher, lock)
    }
}

/// Waits for the inner half at the other end of `inner` to ask, or to end, and sends it `lock`, the
/// open file itself: it stays locked until both sides have closed it.
///
/// An error when it cannot be sent to one that waits for it. The kernel refuses one while this user
/// has more descriptors in flight, sent and not yet taken, than this process may have open, and any
/// process of the user may keep them so.
pub fn give_when_asked(inner: &UnixStream, lock: &File) -> io::Result<()> {
    let gone = |e| matches!(e, Errno::PIPE | Errno::CONNRESET);
    match retry_on_intr(|| rustix::io::read(inner, &mut [0])) {
        Ok(0) => return Ok(()),
        Err(e) if gone(e) => return Ok(()),
        asked => asked?,
    };
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut message = SendAncillaryBuffer::new(&mut space);
    let lock = [lock.as_fd()];
    message.push(SendAncillaryMessage::ScmRights(&lock));
    let byte = [IoSlice::new(&[0])];
    // There is room for one byte, so a wait would be for nothing.
    let flags = SendFlags::NOSIGNAL | SendFlags::DONTWAIT;
    match retry_on_intr(|| sendmsg(inner, &byte, &mut message, flags)) {
        Err(e) if !gone(e) => Err(e.into()),
        _ => Ok(()),
    }
}

/// The launcher, as the inner half sees it.
pub struct Launcher(UnixStream);

impl Launcher {
    /// The one on [`LAUNCHER_FD`].
    pub fn new() -> io::Result<Launcher> {
        // A socket cannot be opened by its name in `/proc`, as the plan is.
        let own = pidfd_open(getpid(), PidfdFlags::empty())?;
        let launcher = pidfd_getfd(own, LAUNCHER_FD, PidfdGetfdFlags::empty())?;
        Ok(Launcher(launcher.into()))
    }

    /// Asks for the lock, and gives it once it is there. An error when the launcher is gone. It is
    /// given only when asked: one sent before would be held by whoever could read it, the
    /// processes of bubblewrap's that wait among them.
    pub fn lock(&self) -> io::Result<OwnedFd> {
        (&self.0).write_all(&[0])?;
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut message = RecvAncillaryBuffer::new(&mut space);
        let mut byte = [0];
        let mut into = [IoSliceMut::new(&mut byte)];
        retry_on_intr(|| recvmsg(&self.0, &mut into, &mut message, RecvFlags::CMSG_CLOEXEC))?;
        let given = message.drain().find_map(|part| match part {
            RecvAncillaryMessage::ScmRights(mut files) => files.next(),
            _ => None,
        });
        given.ok_or_else(|| io::Error::other("the launcher is gone"))
    }

    /// Returns when the launcher has ended.
    pub fn ended(mut self) {
        // Nothing more is ever sent.
        let _ = self.0.read(&mut [0]);
    }
}

/// Kills what a killed launcher left of a start over the mount point `mount` that never came to
/// ask for its lock: every process that holds its plan at [`PLAN_FD`]. The caller holds that lock,
/// so none of them is a session's.
///
/// This looks at every process of the machine, a hostile provider of another bot among them, and
/// does the same little for each whatever it holds there ([`is_plan`]). A process that makes itself
/// a plan of this bot's, sealed and with this mount point, is ended too. A descriptor gets to that
/// number only by the process's own doing or its parent's, so that is no one else's process.
pub fn reap(mount: &Path) {
    let Ok(mount) = serde_json::to_string(mount) else {
        return;
    };
    let begins = format!("{{\"mount\":{mount},");
    let Ok(memory) = sealed(PLAN, &[]).and_then(|own| mount_id(&own)) else {
        return;
    };
    for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let number = entry.file_name().to_str().and_then(|n| n.parse().ok());
        let Some(pid) = number.and_then(Pid::from_raw) else {
            continue;
        };
        // Before the look: the number may be another process's after it.
        let Ok(process) = pidfd_open(pid, PidfdFlags::empty()) else {
            continue;
        };
        let held = entry.path().join("fd").join(PLAN_FD.to_string());
        if is_plan(&held, begins.as_bytes(), &memory).unwrap_or(false) {
            let _ = pidfd_send_signal(&process, Signal::KILL);
        }
    }
}

/// Whether the descriptor `held` of another process is a plan that starts with `begins`. `memory`
/// is the mount all memory files are on.
///
/// All is asked of one file, whatever the process puts at that number meanwhile. It is taken by its
/// path alone first, which runs nothing of the file's: opening a FIFO, a device or a file on a mount
/// that some process serves may wait for ever. Only a memory file is then opened, without waiting for
/// a lease on it, and only one that no one can change is read, no further than `begins` goes.
fn is_plan(held: &Path, begins: &[u8], memory: &str) -> io::Result<bool> {
    let open = |path: &Path, flags: OFlags| {
        let mut options = File::options();
        options.read(true).custom_flags(flags.bits() as i32);
        options.open(path)
    };
    let found = open(held, OFlags::PATH)?;
    let itself = PathBuf::from(format!("/proc/self/fd/{}", found.as_raw_fd()));
    let name = std::fs::read_link(&itself)?;
    let named = name.as_os_str().as_encoded_bytes();
    // Any file may have this for its path in a mount of its own, so the name alone says nothing.
    if !named.starts_with(format!("/memfd:{PLAN} ").as_bytes()) || mount_id(&found)? != memory {
        return Ok(false);
    }
    let mut file = open(&itself, OFlags::NONBLOCK)?;
    if !fcntl_get_seals(&file)?.contains(SEALS) {
        return Ok(false);
    }
    let mut start = vec![0; begins.len()];
    file.read_exact(&mut start)?;
    Ok(start == begins)
}

/// The mount `file` is on, as the kernel numbers it. Asks nothing of the file or its file system.
fn mount_id(file: &impl AsRawFd) -> io::Result<String> {
    let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{}", file.as_raw_fd()))?;
    let id = info.lines().find_map(|line| line.strip_prefix("mnt_id:"));
    let id = id.ok_or_else(|| io::Error::other("the kernel names no mount"))?;
    Ok(id.trim().to_owned())
}

#[cfg(test)]
pub(crate) mod tests;
