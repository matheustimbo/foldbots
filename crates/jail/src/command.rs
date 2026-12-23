//! Starting bubblewrap the way a jail must start.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::OwnedFd;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use command_fds::{CommandFdExt, FdMapping};
use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};

use crate::core_limit::lower_core_limit;
use crate::filter::program;

/// The descriptor bubblewrap reads the system call filter from, which [`Jail::args`] names.
///
/// [`Jail::args`]: crate::Jail::args
pub(crate) const FILTER_FD: i32 = 3;

/// The descriptor bubblewrap reads its options from.
pub(crate) const ARGS_FD: i32 = 4;

/// Bubblewrap with a jail's argument list, ready to start once.
///
/// Its standard input, output and error are `/dev/null` until the caller sets them, and they
/// are the provider's: bubblewrap passes them on, and writes its own errors to the standard
/// error before the provider starts. None may be a terminal: the entry refuses one.
///
/// [`JailCommand::spawn`] takes it by value, because what bubblewrap reads at start can be
/// read once. Started a second time, bubblewrap would find its options gone and run the
/// command with none of them, so a second start does not compile:
///
/// ```compile_fail
/// # fn twice(command: jail::JailCommand) -> std::io::Result<()> {
/// command.spawn()?;
/// command.spawn()?;
/// # Ok(())
/// # }
/// ```
pub struct JailCommand {
    command: Command,
}

impl JailCommand {
    /// Where the provider's standard input comes from. `/dev/null` if not set.
    pub fn stdin(&mut self, input: impl Into<Stdio>) -> &mut Self {
        self.command.stdin(input);
        self
    }

    /// Where the provider's standard output goes. `/dev/null` if not set.
    pub fn stdout(&mut self, output: impl Into<Stdio>) -> &mut Self {
        self.command.stdout(output);
        self
    }

    /// Where the provider's standard error and bubblewrap's own errors go. `/dev/null` if not
    /// set.
    pub fn stderr(&mut self, error: impl Into<Stdio>) -> &mut Self {
        self.command.stderr(error);
        self
    }

    /// Starts bubblewrap in the process group `group`, or in a new one of its own with `0`.
    pub fn process_group(&mut self, group: i32) -> &mut Self {
        std::os::unix::process::CommandExt::process_group(&mut self.command, group);
        self
    }

    /// Starts bubblewrap.
    pub fn spawn(mut self) -> io::Result<Child> {
        self.command.spawn()
    }
}

/// Bubblewrap at `bwrap` with `args`, a list from [`Jail::args`], changed or not, started the
/// way a jail must start: with an empty environment of its own; with the system call filter on
/// descriptor 3, which the list names; with the list's options on descriptor 4 (`--args`), off
/// its command line, where any local user could read them; and with standard input, output and
/// error on `/dev/null` until the caller sets them. The command after the options' `--` stays
/// on bubblewrap's command line, since bubblewrap takes no command from `--args`.
///
/// Both descriptors are bubblewrap's alone: they are close-on-exec in this process, and
/// bubblewrap closes each once it has read it, before the provider starts.
///
/// It sets this process's own core limit first ([`lower_core_limit`]), which bubblewrap inherits.
///
/// [`Jail::command`](crate::Jail::command) is this with [`Jail::args`]. It is here for a caller
/// that must change the list first, such as the probe's mutations, or build it in one process
/// and start it in another. It knows every option [`Jail::args`] emits, and `--dev-bind`; a
/// list with another option, or with no `--`, is refused.
///
/// [`Jail::args`]: crate::Jail::args
pub fn bwrap_command(bwrap: &Path, args: &[OsString]) -> io::Result<JailCommand> {
    let (options, command) = split(args)?;
    lower_core_limit()?;
    let mut list = Vec::new();
    for option in options {
        list.extend_from_slice(option.as_encoded_bytes());
        list.push(0);
    }
    let mut bwrap_command = Command::new(bwrap);
    bwrap_command
        .arg("--args")
        .arg(ARGS_FD.to_string())
        .arg("--")
        .args(command)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .fd_mappings(vec![
            FdMapping {
                parent_fd: memory_file("jail-filter", &program())?,
                child_fd: FILTER_FD,
            },
            FdMapping {
                parent_fd: memory_file("jail-args", &list)?,
                child_fd: ARGS_FD,
            },
        ])
        .map_err(io::Error::other)?;
    Ok(JailCommand {
        command: bwrap_command,
    })
}

/// A sealed, close-on-exec memory file that holds `bytes`, read from its start.
fn memory_file(name: &str, bytes: &[u8]) -> io::Result<OwnedFd> {
    let flags = MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING;
    fill(File::from(memfd_create(name, flags)?), bytes)
}

/// Writes `bytes` to `file`, reads them back, seals it against any change, and rewinds it, so a
/// failed or short write stops the start instead of running bubblewrap with fewer options.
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

/// The list's options and the command after them, found by each option's number of values, as
/// bubblewrap reads them, so a value that reads `--` stays a value.
fn split(args: &[OsString]) -> io::Result<(&[OsString], &[OsString])> {
    let refused = |why: String| io::Error::new(io::ErrorKind::InvalidInput, why);
    let mut at = 0;
    while let Some(arg) = args.get(at) {
        if arg == "--" {
            let command = &args[at + 1..];
            if command.is_empty() {
                return Err(refused("the list has no command after `--`".into()));
            }
            return Ok((&args[..at], command));
        }
        // The position, not the argument: misread, it could be a value.
        let values = arg.to_str().and_then(arity).ok_or_else(|| {
            refused(format!(
                "the list holds an option it does not know at position {at}"
            ))
        })?;
        at += 1 + values;
    }
    Err(refused("the list has no `--` before its command".into()))
}

/// How many values each option [`Jail::args`](crate::Jail::args) emits takes, and `--dev-bind`.
pub(crate) fn arity(option: &str) -> Option<usize> {
    match option {
        "--unshare-user" | "--disable-userns" | "--unshare-pid" | "--unshare-ipc"
        | "--unshare-net" | "--unshare-uts" | "--unshare-cgroup" | "--die-with-parent"
        | "--new-session" | "--clearenv" | "--as-pid-1" => Some(0),
        "--hostname" | "--proc" | "--dev" | "--tmpfs" | "--chdir" | "--cap-drop" | "--seccomp" => {
            Some(1)
        }
        "--setenv" | "--bind" | "--ro-bind" | "--dev-bind" | "--symlink" => Some(2),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs::File;
    use std::io::{Read, Seek, Write};
    use std::path::PathBuf;

    use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};

    use super::{bwrap_command, fill, memory_file};

    fn memfd() -> File {
        let flags = MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING;
        File::from(memfd_create("jail-test", flags).expect("a memory file"))
    }

    #[test]
    fn a_memory_file_holds_the_bytes_from_its_start_and_takes_no_change() {
        let bytes = b"--unshare-user\0--unshare-pid\0";
        let mut file = File::from(memory_file("jail-test", bytes).expect("a memory file"));
        assert!(
            file.write_all(b"more").is_err(),
            "a sealed file took a write"
        );
        let mut back = Vec::new();
        file.read_to_end(&mut back).expect("read");
        assert_eq!(back, bytes);
    }

    /// A write that stops short or fails stops the start: three bytes fit in a file that may
    /// not grow, and none in one that takes no write.
    #[test]
    fn a_short_or_failed_write_is_an_error() {
        let short = memfd();
        short.set_len(3).expect("a length");
        fcntl_add_seals(&short, SealFlags::GROW).expect("no growth");
        assert!(fill(short, b"--unshare-user\0").is_err());
        let failed = memfd();
        fcntl_add_seals(&failed, SealFlags::WRITE).expect("no writes");
        assert!(fill(failed, b"--unshare-user\0").is_err());
    }

    /// A whole write into a file that already held more leaves a tail after the options; only
    /// the read-back sees it.
    #[test]
    fn a_file_that_holds_more_than_was_written_is_an_error() {
        let mut file = memfd();
        file.write_all(b"--unshare-user\0--bind\0/\0/\0")
            .expect("a tail");
        file.rewind().expect("rewind");
        let error = fill(file, b"--unshare-user\0").expect_err("a tail after the options");
        assert!(
            error.to_string().contains("reached the memory file"),
            "{error}"
        );
    }
    use crate::test_support::Scratch;

    fn list(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    /// A stand-in for bubblewrap that records its arguments, what descriptors 3 and 4 hold,
    /// whether its environment holds anything but what a shell adds, its standard input, and
    /// where its output goes. It never writes a value from its environment.
    fn recorder(scratch: &Scratch) -> PathBuf {
        let script = scratch.path("bwrap");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf '%s\\0' \"$@\" > {o}.argv\n\
                 for fd in 3 4; do [ -e /proc/$$/fd/$fd ] && /usr/bin/cat /proc/$$/fd/$fd > {o}.fd$fd; done\n\
                 if /usr/bin/env | /usr/bin/grep -q -v -E '^(PWD|SHLVL|_)='; \
                 then echo dirty; else echo clean; fi > {o}.env\n\
                 /usr/bin/timeout 3 /usr/bin/cat > {o}.stdin\n\
                 out=$(/usr/bin/readlink /proc/$$/fd/1)\nerr=$(/usr/bin/readlink /proc/$$/fd/2)\n\
                 printf '%s\\n%s\\n' \"$out\" \"$err\" > {o}.stdio\necho to-stdout\n",
                o = scratch.path("recorded").display()
            ),
        )
        .expect("a script");
        let executable = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&script, executable).expect("executable");
        script
    }

    fn read(scratch: &Scratch, what: &str) -> Vec<u8> {
        std::fs::read(scratch.path(&format!("recorded.{what}"))).unwrap_or_default()
    }

    /// Each argument followed by a NUL, as bubblewrap's `--args` reads them.
    fn nul_separated(items: &[&str]) -> Vec<u8> {
        items
            .iter()
            .flat_map(|i| [i.as_bytes(), b"\0"].concat())
            .collect()
    }

    const OPTIONS: [&str; 6] = ["--unshare-net", "--setenv", "A", "--", "--seccomp", "3"];

    #[test]
    fn the_options_go_on_a_descriptor_and_the_command_stays_on_the_command_line() {
        let scratch = Scratch::new();
        let mut args = list(&OPTIONS);
        args.extend(list(&["--", "/usr/bin/provider", "--", "x"]));
        let status = bwrap_command(&recorder(&scratch), &args)
            .expect("a command")
            .spawn()
            .expect("start the stand-in")
            .wait()
            .expect("wait");
        assert!(status.success());
        assert_eq!(
            read(&scratch, "argv"),
            nul_separated(&["--args", "4", "--", "/usr/bin/provider", "--", "x"])
        );
        assert_eq!(read(&scratch, "fd4"), nul_separated(&OPTIONS));
        assert_eq!(read(&scratch, "fd3"), crate::filter::program());
        assert!(
            read(&scratch, "env") == b"clean\n",
            "bubblewrap started with variables of the test's environment"
        );
    }

    #[test]
    fn standard_input_output_and_error_are_null_until_the_caller_sets_them() {
        let args = list(&["--unshare-net", "--", "/usr/bin/provider"]);
        let scratch = Scratch::new();
        let status = bwrap_command(&recorder(&scratch), &args)
            .expect("a command")
            .spawn()
            .expect("start the stand-in")
            .wait()
            .expect("wait");
        assert!(status.success());
        assert_eq!(read(&scratch, "stdin"), b"");
        assert_eq!(read(&scratch, "stdio"), b"/dev/null\n/dev/null\n");

        let scratch = Scratch::new();
        let input = scratch.file("input");
        std::fs::write(&input, b"the provider's input").expect("input");
        let output = scratch.path("output");
        let mut command = bwrap_command(&recorder(&scratch), &args).expect("a command");
        command
            .stdin(std::fs::File::open(&input).expect("input"))
            .stdout(std::fs::File::create(&output).expect("output"))
            .stderr(std::process::Stdio::piped());
        let status = command.spawn().expect("start").wait().expect("wait");
        assert!(status.success());
        assert_eq!(read(&scratch, "stdin"), b"the provider's input");
        assert_eq!(std::fs::read(&output).expect("output"), b"to-stdout\n");
        assert_eq!(read(&scratch, "fd3"), crate::filter::program());
    }

    #[test]
    fn a_list_it_cannot_split_is_refused() {
        for args in [
            list(&["--unshare-net", "/usr/bin/provider"]),
            list(&["--not-an-option", "--", "/usr/bin/provider"]),
            list(&["--setenv", "A", "--"]),
        ] {
            assert!(
                bwrap_command(&PathBuf::from("/usr/bin/bwrap"), &args).is_err(),
                "{args:?}"
            );
        }
    }
}
