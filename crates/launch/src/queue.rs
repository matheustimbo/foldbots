//! The bot's lock, and the queue of the starts that wait for it.
//!
//! One session of a bot runs at a time. An engine asks a provider what it can do in the project's
//! folder too, which no one can tell from a session before it ends, and a turn sent meanwhile is
//! the owner's. So a start that finds the lock held waits for it, and is refused only when it is
//! still held at the end of [`WAIT`]. One that waits has read its settings and its arguments and
//! no more: it holds its place, and has made nothing and started nothing.
//!
//! The queue is a row of [`PLACES`] locks in the launcher's folder, with the bot's lock at its
//! head. A start enters at the far end and takes the next lock before it lets go of its own, so
//! none passes another. The kernel gives a lock back when its process ends, however it ends, so a
//! start that is killed leaves nothing to clear.

use std::fs::{File, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::owner::{Error, error};
use crate::settings::Private;

/// How long a start waits for the bot's lock, and for the mount of a killed session to go, before
/// it is refused. What it waits for takes a provider's start and a few answers. What bounds it is
/// the engine's patience, measured on T3 Code 0.1.17: it ends a provider that does not say what it
/// can do after 25 s and starts another, and still held a turn whose provider said nothing after
/// 148 s.
pub const WAIT: Duration = Duration::from_secs(10);

/// How many starts wait in order. One more has no place among them until one is free.
const PLACES: usize = 4;

/// How often a start that waits looks at the lock before it.
const LOOK: Duration = Duration::from_millis(20);

/// Takes the bot's lock, after every start that came before, or nothing when it is not free by
/// `until`. It is held until the file is dropped.
pub fn enter(private: Private<'_>, until: Instant) -> Result<Option<File>, Error> {
    let places = (1..=PLACES).rev().map(|place| private.waiting(place));
    let mut held = None;
    for path in places.chain([private.lock()]) {
        let next = open(&path)?;
        if !taken(&next, &path, until)? {
            return Ok(None);
        }
        // Lets go of the one behind it only now.
        held = Some(next);
    }
    Ok(held)
}

fn open(path: &Path) -> Result<File, Error> {
    File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(|e| error!("cannot open {}: {e}", path.display()))
}

fn taken(file: &File, path: &Path, until: Instant) -> Result<bool, Error> {
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(true),
            Err(TryLockError::WouldBlock) if Instant::now() >= until => return Ok(false),
            Err(TryLockError::WouldBlock) => std::thread::sleep(LOOK),
            Err(TryLockError::Error(e)) => {
                return Err(error!("cannot lock {}: {e}", path.display()));
            }
        }
    }
}
