//! The entry program: the first process inside the jail.
//!
//! The provider speaks HTTP to a loopback port, and the jail's only way out is the exit's Unix
//! socket. The entry listens on that port in the jail's own network namespace, relays each
//! connection's bytes to a new connection on the socket, starts the provider with the port in
//! its environment, and exits with the provider's status. It reads no byte it relays.

use std::ffi::OsString;
use std::io;
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use rustix::process::{self, DumpableBehavior, WaitOptions, WaitStatus};
use rustix::termios::isatty;

use crate::core_limit::lower_core_limit;

/// The most connections relayed at once. Further ones wait in the kernel's backlog, unaccepted.
pub const MAX_CONNECTIONS: usize = 32;

/// The variable that tells the provider which loopback port leads out.
pub const PORT_ENV: &str = "JAIL_EXIT_PORT";

/// The status the entry exits with when it fails before the provider runs.
pub const ENTRY_FAILED: i32 = 125;

/// What the entry was asked to do: `jail-entry <socket> <port> <program> [args...]`.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub socket: PathBuf,
    /// Zero lets the kernel choose. The chosen port is in [`PORT_ENV`] either way.
    pub port: u16,
    pub program: OsString,
    pub args: Vec<OsString>,
}

impl Entry {
    /// Reads the arguments after the program's own name.
    pub fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Entry, String> {
        const USAGE: &str = "usage: jail-entry <socket> <port> <program> [args...]";
        let socket = args.next().ok_or(USAGE)?.into();
        let port = args.next().ok_or(USAGE)?;
        let port = port
            .to_str()
            .and_then(|p| p.parse().ok())
            .ok_or_else(|| format!("the port {port:?} is not a number from 0 to 65535"))?;
        let program = args.next().ok_or(USAGE)?;
        Ok(Entry {
            socket,
            port,
            program,
            args: args.collect(),
        })
    }

    /// Listens, starts the provider, relays until it ends, and returns the status to exit with:
    /// the provider's code, or 128 plus the signal that ended it.
    ///
    /// Before anything else it marks every descriptor above 2 close-on-exec, so nothing the
    /// launcher left open reaches the provider; refuses a terminal on stdio, which the provider
    /// could write escape sequences to; lowers its core limit to 1 byte ([`lower_core_limit`]); and
    /// makes itself non-dumpable, so the provider can neither trace it nor read its memory or
    /// `/proc` files whatever the host's ptrace rules.
    /// It adopts every process the provider orphans and reaps it, as the jail's first process
    /// must.
    pub fn run(self) -> io::Result<i32> {
        // close_fds 0.3.2 returns nothing. It asks `close_range` for `CLOSE_RANGE_CLOEXEC` first;
        // on a kernel without it, it walks `/proc/self/fd`, which the jail's own `/proc` shows,
        // and marks each descriptor close-on-exec with `fcntl`, ignoring errors
        // (`closefds/cloexec.rs`, `util.rs`, `iterfds/dirfd.rs`).
        close_fds::set_fds_cloexec(3, &[]);
        if let Some(name) = terminal_on_stdio() {
            return Err(io::Error::other(format!(
                "the standard {name} is a terminal; give the jail pipes, files or /dev/null"
            )));
        }
        lower_core_limit()?;
        process::set_dumpable_behavior(DumpableBehavior::NotDumpable)?;
        process::set_child_subreaper(Some(process::getpid()))?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, self.port))?;
        let port = listener.local_addr()?.port();
        let socket = self.socket;
        thread::Builder::new()
            .name("accept".into())
            .spawn(move || accept(&listener, &socket, spawn))?;
        let provider = Command::new(&self.program)
            .args(&self.args)
            .env(PORT_ENV, port.to_string())
            .spawn()?;
        reap_until(process::Pid::from_child(&provider))
    }
}

/// The first of the standard streams that is a terminal.
fn terminal_on_stdio() -> Option<&'static str> {
    let (input, output, error) = (io::stdin(), io::stdout(), io::stderr());
    [
        ("input", input.as_fd()),
        ("output", output.as_fd()),
        ("error", error.as_fd()),
    ]
    .into_iter()
    .find_map(|(name, fd)| isatty(fd).then_some(name))
}

/// Reaps every child until `provider` ends, and returns its exit code.
fn reap_until(provider: process::Pid) -> io::Result<i32> {
    loop {
        match process::wait(WaitOptions::empty()) {
            Ok(Some((pid, status))) if pid == provider => return Ok(exit_code(status)),
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => {}
            Err(errno) => return Err(errno.into()),
        }
    }
}

fn exit_code(status: WaitStatus) -> i32 {
    match (status.exit_status(), status.terminating_signal()) {
        (Some(code), _) => code,
        (None, Some(signal)) => 128 + signal,
        (None, None) => ENTRY_FAILED,
    }
}

/// Work for a new thread. Dropping it unrun drops what it holds, which frees its slot.
type Job = Box<dyn FnOnce() + Send>;

/// Starts a [`Job`] on a thread of its own. A parameter, so a test can make it fail.
type Spawn = fn(Job) -> io::Result<()>;

fn spawn(job: Job) -> io::Result<()> {
    thread::Builder::new().spawn(job).map(drop)
}

/// Counts the connections being relayed.
#[derive(Default)]
struct Slots {
    used: Mutex<usize>,
    freed: Condvar,
}

/// One connection's place among [`MAX_CONNECTIONS`], given back when dropped, however the
/// connection ends.
struct Slot(Arc<Slots>);

impl Slots {
    fn take(self: &Arc<Self>) -> Slot {
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        while *used >= MAX_CONNECTIONS {
            used = self
                .freed
                .wait(used)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *used += 1;
        Slot(Arc::clone(self))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        *self.0.used.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        self.0.freed.notify_one();
    }
}

/// Accepts a connection only when a slot is free, so the rest wait in the kernel's backlog. A
/// thread that cannot start drops its connection and its slot, and accepting goes on.
fn accept(listener: &TcpListener, socket: &Path, spawn: Spawn) {
    let slots = Arc::new(Slots::default());
    loop {
        let slot = slots.take();
        let Ok((bot, _)) = listener.accept() else {
            drop(slot);
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        let socket = socket.to_owned();
        let job: Job = Box::new(move || {
            let _slot = slot;
            if let Ok(exit) = UnixStream::connect(&socket) {
                let _ = relay(bot, exit, spawn);
            }
        });
        if spawn(job).is_err() {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Copies bytes both ways until both directions end. A direction that ends cleanly closes its
/// side for writing; one that fails closes both connections, which ends the other direction.
fn relay(bot: TcpStream, exit: UnixStream, spawn: Spawn) -> io::Result<()> {
    let (mut bot_read, mut exit_write) = (bot.try_clone()?, exit.try_clone()?);
    let (done, upstream_done) = std::sync::mpsc::channel::<()>();
    spawn(Box::new(move || {
        let ended = io::copy(&mut bot_read, &mut exit_write);
        let _ = match ended {
            Ok(_) => exit_write.shutdown(Shutdown::Write),
            Err(_) => exit_write
                .shutdown(Shutdown::Both)
                .and(bot_read.shutdown(Shutdown::Both)),
        };
        drop(done);
    }))?;
    let (mut exit_read, mut bot_write) = (exit, bot);
    let ended = io::copy(&mut exit_read, &mut bot_write);
    let _ = match ended {
        Ok(_) => bot_write.shutdown(Shutdown::Write),
        Err(_) => bot_write
            .shutdown(Shutdown::Both)
            .and(exit_read.shutdown(Shutdown::Both)),
    };
    let _ = upstream_done.recv();
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::{self, Read, Write};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::os::unix::net::UnixListener;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::Duration;

    use super::{Entry, Job, MAX_CONNECTIONS, Spawn, accept};
    use crate::test_support::Scratch;

    fn parse(args: &[&str]) -> Result<Entry, String> {
        Entry::parse(args.iter().map(Into::into))
    }

    #[test]
    fn reads_socket_port_program_and_arguments() {
        let entry =
            parse(&["/run/exit/sock", "8444", "/usr/bin/provider", "--port", "1"]).expect("valid");
        assert_eq!(entry.socket, std::path::Path::new("/run/exit/sock"));
        assert_eq!(entry.port, 8444);
        assert_eq!(entry.program, "/usr/bin/provider");
        assert_eq!(entry.args, ["--port", "1"]);
    }

    #[test]
    fn refuses_a_missing_program_or_a_bad_port() {
        assert!(parse(&["/run/exit/sock", "8444"]).is_err());
        assert!(parse(&["/run/exit/sock", "65536", "/usr/bin/provider"]).is_err());
        assert!(parse(&["/run/exit/sock", "-1", "/usr/bin/provider"]).is_err());
    }

    /// An exit that echoes every connection, and an accept loop in front of it on a free port.
    fn relay_with(scratch: &Scratch, spawn: Spawn) -> u16 {
        let socket: PathBuf = scratch.path("exit.sock");
        let exit = UnixListener::bind(&socket).expect("the exit");
        thread::spawn(move || {
            for stream in exit.incoming().flatten() {
                thread::spawn(move || {
                    let mut writer = stream.try_clone().expect("clone");
                    let _ = io::copy(&mut &stream, &mut writer);
                });
            }
        });
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
        let port = listener.local_addr().expect("its address").port();
        thread::Builder::new()
            .name("test-accept".into())
            .spawn(move || accept(&listener, &socket, spawn))
            .expect("the accept loop");
        port
    }

    fn echoed(port: u16) -> io::Result<Vec<u8>> {
        let mut bot = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
        bot.set_read_timeout(Some(Duration::from_secs(5)))?;
        bot.write_all(b"ping")?;
        bot.shutdown(std::net::Shutdown::Write)?;
        let mut back = Vec::new();
        bot.read_to_end(&mut back)?;
        Ok(back)
    }

    /// The entry dropped the connection: it ended, cleanly or by a reset, and did not hang. A
    /// connection the entry already dropped can also refuse the bot's own half close.
    fn dropped(port: u16) {
        match echoed(port) {
            Ok(back) => assert_eq!(back, b""),
            Err(e) => assert!(
                matches!(
                    e.kind(),
                    io::ErrorKind::ConnectionReset
                        | io::ErrorKind::BrokenPipe
                        | io::ErrorKind::NotConnected
                ),
                "hung or failed: {e}"
            ),
        }
    }

    fn real(job: Job) -> io::Result<()> {
        thread::Builder::new().spawn(job).map(drop)
    }

    #[test]
    fn a_connection_whose_thread_cannot_start_is_dropped_and_frees_its_slot() {
        static FAILURES: AtomicUsize = AtomicUsize::new(MAX_CONNECTIONS + 4);
        fn failing(job: Job) -> io::Result<()> {
            if FAILURES.load(Ordering::SeqCst) == 0 {
                return real(job);
            }
            FAILURES.fetch_sub(1, Ordering::SeqCst);
            Err(io::Error::other("no thread"))
        }
        let scratch = Scratch::new();
        let port = relay_with(&scratch, failing);
        for _ in 0..MAX_CONNECTIONS + 4 {
            dropped(port);
        }
        assert_eq!(echoed(port).expect("relayed"), b"ping");
    }

    #[test]
    fn a_relay_whose_second_thread_cannot_start_frees_its_slot() {
        static FAILURES: AtomicUsize = AtomicUsize::new(MAX_CONNECTIONS + 4);
        fn second_fails(job: Job) -> io::Result<()> {
            let from_accept = thread::current().name() == Some("test-accept");
            if from_accept || FAILURES.load(Ordering::SeqCst) == 0 {
                return real(job);
            }
            FAILURES.fetch_sub(1, Ordering::SeqCst);
            Err(io::Error::other("no thread"))
        }
        let scratch = Scratch::new();
        let port = relay_with(&scratch, second_fails);
        for _ in 0..MAX_CONNECTIONS + 4 {
            dropped(port);
        }
        assert_eq!(echoed(port).expect("relayed"), b"ping");
    }
}
