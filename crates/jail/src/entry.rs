//! The entry program: the first process inside the jail.
//!
//! The provider speaks HTTP to a loopback port, and the jail's only way out is the exit's Unix
//! socket. The entry listens on that port in the jail's own network namespace, relays each
//! connection's bytes to a new connection on the socket, starts the provider with the port in
//! its environment, and exits with the provider's status. It reads no byte it relays.

use std::ffi::OsString;
use std::io;
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Command, ExitStatus};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;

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
    pub fn run(self) -> io::Result<i32> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, self.port))?;
        let port = listener.local_addr()?.port();
        let socket = self.socket;
        thread::spawn(move || accept(&listener, &socket));
        let status = Command::new(&self.program)
            .args(&self.args)
            .env(PORT_ENV, port.to_string())
            .status()?;
        Ok(exit_code(status))
    }
}

fn exit_code(status: ExitStatus) -> i32 {
    match (status.code(), status.signal()) {
        (Some(code), _) => code,
        (None, Some(signal)) => 128 + signal,
        (None, None) => ENTRY_FAILED,
    }
}

/// Counts the connections being relayed.
#[derive(Default)]
struct Slots {
    used: Mutex<usize>,
    freed: Condvar,
}

impl Slots {
    fn take(&self) {
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        while *used >= MAX_CONNECTIONS {
            used = self
                .freed
                .wait(used)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *used += 1;
    }

    fn give_back(&self) {
        *self.used.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        self.freed.notify_one();
    }
}

/// Accepts a connection only when a slot is free, so the rest wait in the kernel's backlog.
fn accept(listener: &TcpListener, socket: &std::path::Path) {
    let slots = Arc::new(Slots::default());
    loop {
        slots.take();
        let bot = match listener.accept() {
            Ok((bot, _)) => bot,
            Err(_) => {
                slots.give_back();
                thread::sleep(std::time::Duration::from_millis(50));
                continue;
            }
        };
        let slots = Arc::clone(&slots);
        let socket = socket.to_owned();
        thread::spawn(move || {
            if let Ok(exit) = UnixStream::connect(&socket) {
                let _ = relay(bot, exit);
            }
            slots.give_back();
        });
    }
}

/// Copies bytes both ways until both directions end. A direction that ends cleanly closes its
/// side for writing; one that fails closes both connections, which ends the other direction.
fn relay(bot: TcpStream, exit: UnixStream) -> io::Result<()> {
    let (mut bot_read, mut exit_write) = (bot.try_clone()?, exit.try_clone()?);
    let upstream = thread::spawn(move || {
        let ended = io::copy(&mut bot_read, &mut exit_write);
        let _ = match ended {
            Ok(_) => exit_write.shutdown(Shutdown::Write),
            Err(_) => exit_write
                .shutdown(Shutdown::Both)
                .and(bot_read.shutdown(Shutdown::Both)),
        };
    });
    let (mut exit_read, mut bot_write) = (exit, bot);
    let ended = io::copy(&mut exit_read, &mut bot_write);
    let _ = match ended {
        Ok(_) => bot_write.shutdown(Shutdown::Write),
        Err(_) => bot_write
            .shutdown(Shutdown::Both)
            .and(exit_read.shutdown(Shutdown::Both)),
    };
    let _ = upstream.join();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Entry;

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
}
