//! Carries the provider's standard input through the filter: reads the engine's lines, and writes
//! to the provider what [`Filter::line`] gives in place of each.
//!
//! It runs in the inner half, on a thread that starts after the capabilities are dropped, and
//! holds the one writing end of the pipe that is the jail's standard input. The engine's lines,
//! with whatever credentials they hold, stay in this process's memory, which the jail cannot see.
//!
//! - One line at a time, with no queue: while the provider does not read, the write waits, and so
//!   does the engine. A stop signal kills the jail, which ends the wait.
//! - A line past [`Filter::longest`] refuses without being read to its end.
//! - At the end of the input the provider's is closed too. A last line with no newline does not
//!   pass: it may have been cut.
//! - A provider that ended, or closed its input, ends the thread. The jail's status counts.
//! - A refused line and an input that cannot be read end the run: the pipe stays open until the
//!   jail is gone, so the provider never sees an ordinary end first.
//! - A thread that fails ends the run too, but its pipe closes as it fails: the provider may read
//!   an ordinary end, after whole lines only, in the moment before the jail is ended.

use std::io::{self, Read, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use crate::input::Filter;
use crate::owner::{Error, error};

/// How much is read at once.
const CHUNK: usize = 64 << 10;

/// The most memory kept from one line for the next.
const KEPT: usize = 1 << 20;

/// What became of the input.
enum End<W> {
    /// The input ended, or the provider's end of the pipe did.
    Done,
    /// Nothing more may pass, and why. The pipe is still open.
    Refused(String, W),
}

/// The thread's side that the inner half waits on.
pub struct Pump<W> {
    end: Option<Receiver<End<W>>>,
}

/// Why a run ends for its input. The provider's pipe closes when it is dropped: after the jail.
pub struct Refused<W> {
    pub reason: String,
    _pipe: Option<W>,
}

impl<W: Write + Send + 'static> Pump<W> {
    /// Starts the thread. `open` gives the input, on the thread itself.
    pub fn start<R: Read>(
        open: impl FnOnce() -> R + Send + 'static,
        mut out: W,
        mut filter: Filter,
    ) -> Result<Pump<W>, Error> {
        let (says, end) = mpsc::channel();
        std::thread::Builder::new()
            .name("input".into())
            .spawn(move || {
                let end = match feed(&mut open(), &mut out, &mut filter) {
                    Ok(()) => {
                        drop(out);
                        End::Done
                    }
                    Err(reason) => End::Refused(reason, out),
                };
                let _ = says.send(end);
            })
            .map_err(|e| error!("cannot start the input's thread: {e}"))?;
        Ok(Pump { end: Some(end) })
    }

    /// Waits at most `wait` for the input to be refused.
    pub fn refused(&mut self, wait: Duration) -> Option<Refused<W>> {
        let Some(end) = &self.end else {
            std::thread::sleep(wait);
            return None;
        };
        match end.recv_timeout(wait) {
            Err(RecvTimeoutError::Timeout) => None,
            Ok(End::Done) => {
                self.end = None;
                None
            }
            Ok(End::Refused(reason, pipe)) => Some(Refused {
                reason,
                _pipe: Some(pipe),
            }),
            // It ended without a word: what it let through is not known.
            Err(RecvTimeoutError::Disconnected) => Some(Refused {
                reason: "the filter of the standard input failed".into(),
                _pipe: None,
            }),
        }
    }
}

/// Passes `input` on to `out` line by line until either ends, or says why it may not go on.
fn feed(input: &mut impl Read, out: &mut impl Write, filter: &mut Filter) -> Result<(), String> {
    let mut chunk = vec![0; CHUNK];
    let mut held: Vec<u8> = Vec::new();
    loop {
        let read = match input.read(&mut chunk) {
            Ok(0) => return Ok(()),
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("the standard input cannot be read: {}", e.kind())),
        };
        let mut rest = chunk.get(..read).unwrap_or_default();
        while let Some(at) = rest.iter().position(|b| *b == b'\n') {
            let (line, after) = rest.split_at(at);
            rest = after.get(1..).unwrap_or_default();
            held.extend_from_slice(line);
            let mut passed = filter.line(&held).map_err(|e| e.to_string())?;
            held.clear();
            held.shrink_to(KEPT);
            passed.push(b'\n');
            match out.write_all(&passed) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::BrokenPipe => return Ok(()),
                Err(e) => {
                    return Err(format!(
                        "the provider's input cannot be written: {}",
                        e.kind()
                    ));
                }
            }
        }
        held.extend_from_slice(rest);
        if held.len() > filter.longest() {
            // Judged now, before its end: the filter refuses a line this long whatever follows.
            filter.line(&held).map_err(|e| e.to_string())?;
            return Err("a line of the standard input is larger than its bound".into());
        }
    }
}

#[cfg(test)]
mod tests;
