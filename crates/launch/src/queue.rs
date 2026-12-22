//! The bot's lock, and the queue of the starts that wait for it.
//!
//! One session of a bot runs at a time. An engine asks a provider what it can do in the project's
//! folder too, which no one can tell from a session before it ends, and a turn sent meanwhile is
//! the owner's. So a start that finds the lock held waits for it, and is refused only when it is
//! still held at the end of [`WAIT`]. One that waits has read its settings and its arguments and
//! no more: it holds its place, and has made nothing and started nothing. When its engine leaves
//! meanwhile it is refused at once, or the turn the engine wrote before would run with no one there
//! to read what came of it, and maybe beside the same turn sent again.
//!
//! The queue is a row of [`PLACES`] locks in the launcher's folder, with the bot's lock at its
//! head. A start enters at the far end and takes the next lock before it lets go of its own, so
//! none passes another. The kernel gives a lock back when its last holder ends, however it ends, so
//! a start that is killed leaves nothing to clear. The bot's lock has two: the launcher, and
//! its inner half from before it starts anything of the session ([`crate::handoff::Launcher`]).

use std::fs::{File, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::owner::{Error, error};
use crate::settings::Private;

/// How long a start waits for the bot's lock before it is refused. What it waits for takes a provider's start and a few answers. What bounds it is
/// the engine's patience, measured on T3 Code 0.1.17: it ends a provider that does not say what it
/// can do after 25 s and starts another, and still held a turn whose provider said nothing after
/// 148 s.
pub const WAIT: Duration = Duration::from_secs(10);

/// How many starts wait in order. One more has no place among them until one is free.
const PLACES: usize = 4;

/// How often a start that waits looks at what it waits for.
const LOOK: Duration = Duration::from_millis(20);

/// Takes the bot's lock, after every start that came before, or nothing when it is not free by
/// `until` or when `left` says that who started this one has left as it waited. It is held until
/// the file is dropped.
pub fn enter(
    private: Private<'_>,
    until: Instant,
    left: &dyn Fn() -> bool,
) -> Result<Option<File>, Error> {
    let places = (1..=PLACES).rev().map(|place| private.waiting(place));
    let mut held = None;
    for path in places.chain([private.lock()]) {
        let next = open(&path)?;
        if !taken(&next, &path, until, left)? {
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

fn taken(file: &File, path: &Path, until: Instant, left: &dyn Fn() -> bool) -> Result<bool, Error> {
    wait(until, left, || match file.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(e)) => Err(error!("cannot lock {}: {e}", path.display())),
    })
}

/// Whether `there` says so by `until`, and before `left` does. What is there at once needs no wait,
/// and `left` is not asked.
pub fn wait(
    until: Instant,
    left: &dyn Fn() -> bool,
    mut there: impl FnMut() -> Result<bool, Error>,
) -> Result<bool, Error> {
    if there()? {
        return Ok(true);
    }
    while Instant::now() < until && !left() {
        std::thread::sleep(LOOK);
        if there()? {
            return Ok(!left());
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::fs::File;
    use std::path::Path;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use super::{PLACES, enter, open, taken};
    use crate::settings::Private;

    /// Far more than any of these takes on a loaded machine.
    fn long() -> Instant {
        Instant::now() + Duration::from_secs(120)
    }

    fn stays() -> bool {
        false
    }

    /// Not at once: a process that another test starts holds what this one had until it runs.
    fn locked(path: &Path) -> File {
        let file = open(path).unwrap();
        assert!(
            taken(&file, path, long(), &stays).unwrap(),
            "{}",
            path.display()
        );
        file
    }

    fn is_held(path: &Path) -> bool {
        open(path).unwrap().try_lock().is_err()
    }

    fn until_held(path: &Path) {
        let deadline = long();
        while !is_held(path) {
            assert!(Instant::now() < deadline, "no one takes {}", path.display());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// With the lock free, one that comes stays behind whoever stands at any place.
    #[test]
    fn no_one_passes_a_start_that_waits() {
        let lab = tempfile::tempdir().unwrap();
        let private = Private(lab.path());
        for place in 1..=PLACES {
            let stands = locked(&private.waiting(place));
            assert!(
                enter(private, Instant::now(), &stays).unwrap().is_none(),
                "{place}"
            );
            drop(stands);
        }
        assert!(enter(private, long(), &stays).unwrap().is_some(), "control");
    }

    /// One whose engine left takes nothing, not even what comes free in the same moment. One that
    /// need not wait takes it.
    #[test]
    fn one_that_was_left_waits_no_more() {
        let lab = tempfile::tempdir().unwrap();
        let private = Private(lab.path());
        let left = || true;
        assert!(enter(private, long(), &left).unwrap().is_some());
        let session = locked(&private.lock());
        assert!(enter(private, long(), &left).unwrap().is_none());
        let session = std::cell::Cell::new(Some(session));
        let leaves = || session.take().is_none();
        assert!(enter(private, long(), &leaves).unwrap().is_none());
        // Its place is free for the next.
        drop(locked(&private.waiting(1)));
    }

    /// Those that wait take the lock in the order they came. Each keeps its place until it has the
    /// next one, or another could take it meanwhile.
    #[test]
    fn those_that_wait_are_served_in_order() {
        let lab = tempfile::tempdir().unwrap();
        let private = Private(lab.path());
        let session = locked(&private.lock());
        let (served, order) = mpsc::channel();
        std::thread::scope(|scope| {
            for place in 1..=PLACES {
                let served = served.clone();
                scope.spawn(move || {
                    let lock = enter(private, long(), &stays).unwrap().unwrap();
                    served.send(place).unwrap();
                    drop(lock);
                });
                until_held(&private.waiting(place));
                for _ in 0..20 {
                    assert!(is_held(&private.waiting(place)), "{place} left its place");
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            drop(session);
        });
        drop(served);
        let order: Vec<usize> = order.iter().collect();
        assert_eq!(order, (1..=PLACES).collect::<Vec<_>>());
    }
}
