//! The lab's controlling terminal: a pseudo-terminal the lab owns and reads, so a jail that
//! keeps its launcher's session is caught writing to it, and the owner's own terminal is never
//! in reach.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::sync::{Mutex, OnceLock};

use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};

struct Terminal {
    master: Mutex<File>,
    /// Held open so the terminal stays the session's.
    _slave: File,
}

static TERMINAL: OnceLock<Terminal> = OnceLock::new();

/// Leaves the session this test started in for one of its own, whose controlling terminal is a
/// pseudo-terminal the lab reads. Every process the lab starts is in this session, and
/// `--new-session` is what takes the jail out of it.
pub fn take() -> Result<(), String> {
    rustix::process::setsid().map_err(failed("setsid"))?;
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC)
        .map_err(failed("openpt"))?;
    grantpt(&master).map_err(failed("grantpt"))?;
    unlockpt(&master).map_err(failed("unlockpt"))?;
    rustix::io::ioctl_fionbio(&master, true).map_err(failed("nonblocking"))?;
    let name = ptsname(&master, Vec::new()).map_err(failed("ptsname"))?;
    let name = name
        .to_str()
        .map_err(|e| format!("the lab's terminal: {e}"))?;
    let slave = OpenOptions::new()
        .read(true)
        .write(true)
        .open(name)
        .map_err(|e| format!("the lab's terminal: {name}: {e}"))?;
    rustix::process::ioctl_tiocsctty(&slave).map_err(failed("TIOCSCTTY"))?;
    TERMINAL
        .set(Terminal {
            master: Mutex::new(master.into()),
            _slave: slave,
        })
        .map_err(|_| "the lab's terminal is taken twice".to_owned())
}

fn failed(what: &'static str) -> impl Fn(rustix::io::Errno) -> String {
    move |e| format!("the lab's terminal: {what}: {e}")
}

/// Everything written to the lab's terminal since the last call.
pub fn drain() -> Vec<u8> {
    let mut bytes = Vec::new();
    let Some(terminal) = TERMINAL.get() else {
        return bytes;
    };
    let mut master = terminal.master.lock().expect("lock");
    let mut buffer = [0; 4096];
    loop {
        match master.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => bytes.extend_from_slice(&buffer[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    bytes
}
