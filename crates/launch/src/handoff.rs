//! What a program of the launcher's chain must not take on its command line, where every local
//! user reads it: the namespace bubblewrap's options, the plan its inner half runs, and the
//! filter's arguments. Each goes on a sealed memory file, written whole and read back before the
//! program starts, so a failed or short write stops the start instead of running with less.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::OwnedFd;
use std::path::Path;
use std::process::{Child, Command};

use command_fds::{CommandFdExt, FdMapping};
use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};

/// The descriptor the inner half reads its plan from.
pub const PLAN_FD: i32 = 3;
/// The descriptor bubblewrap reads its options from, with `--args`.
pub const ARGS_FD: i32 = 4;
/// A pipe the inner half reads and only the launcher could write: it ends when the launcher does.
pub const LAUNCHER_FD: i32 = 5;
/// The locked file that the namespace's first process keeps open, with `--sync-fd`.
const LOCK_FD: i32 = 6;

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
    let seals = SealFlags::SEAL | SealFlags::SHRINK | SealFlags::GROW | SealFlags::WRITE;
    fcntl_add_seals(&file, seals)?;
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
/// `lock` stays locked while the namespace's first process lives, whatever becomes of the
/// launcher, and the kernel ends everything in the namespace with that process. Bubblewrap closes
/// it before `program` starts, which gets [`PLAN_FD`] and `launcher` on [`LAUNCHER_FD`] alone.
///
/// [`Outer::spawn`] takes it by value: bubblewrap reads its options once, and started again it
/// would find them gone and run `program` with none.
pub struct Outer {
    command: Command,
}

impl Outer {
    pub fn new(
        bwrap: &Path,
        options: &[&str],
        program: &[OsString],
        plan: &[u8],
        env: &[(&str, &OsStr)],
        lock: OwnedFd,
        launcher: OwnedFd,
    ) -> io::Result<Outer> {
        if options.is_empty() || program.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "bubblewrap needs options and a program",
            ));
        }
        let lock_fd = LOCK_FD.to_string();
        let options = [options, &["--sync-fd", lock_fd.as_str()]].concat();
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
                    parent_fd: sealed("foldbots-plan", plan)?,
                    child_fd: PLAN_FD,
                },
                FdMapping {
                    parent_fd: sealed("foldbots-namespace-args", &nul_list(&options)?)?,
                    child_fd: ARGS_FD,
                },
                FdMapping {
                    parent_fd: launcher,
                    child_fd: LAUNCHER_FD,
                },
                FdMapping {
                    parent_fd: lock,
                    child_fd: LOCK_FD,
                },
            ])
            .map_err(io::Error::other)?;
        Ok(Outer { command })
    }

    pub fn spawn(mut self) -> io::Result<Child> {
        self.command.spawn()
    }
}

#[cfg(test)]
mod tests;
