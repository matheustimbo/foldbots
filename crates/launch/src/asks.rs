//! The folder of a start that runs no turn: `--version`, or what an engine asks a provider from
//! another folder than the bot's project.
//!
//! Such a start needs nothing of the project, and must answer while a session of the bot is open:
//! an engine that gets no answer takes the provider for broken. So it takes no lock and runs over an
//! empty project of its own, with a git directory and a mount point of its own, in the same jail
//! over the same filter as a session. It shares the bot's state and exit with the session.
//!
//! The folder is `<private>/asks-<pid>-<n>`, locked while its launcher lives and removed when the
//! run ends. One that a killed launcher left is unlocked, and the next such start removes it.

use std::fs::{DirBuilder, File};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use crate::owner::{Error, error};
use crate::settings::Settings;

/// What the names of these folders start with.
pub const PREFIX: &str = "asks-";

/// How many names one start tries: a folder just made may be taken for a left one by another start.
const TRIES: u32 = 100;

/// The folder of one start, removed when dropped.
pub struct Asks {
    at: PathBuf,
    _lock: File,
}

impl Asks {
    /// Removes what killed launchers left in `private`, then makes a folder there.
    pub fn new(private: &Path) -> Result<Asks, Error> {
        clear(private);
        let fail = |e: std::io::Error| error!("cannot make a folder in {}: {e}", private.display());
        for n in 0..TRIES {
            let at = private.join(format!("{PREFIX}{}-{n}", std::process::id()));
            match make(&at) {
                Ok(Some(lock)) => return Ok(Asks { at, _lock: lock }),
                Ok(None) => {}
                Err(e) if matches!(e.kind(), ErrorKind::AlreadyExists | ErrorKind::NotFound) => {}
                Err(e) => return Err(fail(e)),
            }
        }
        Err(error!("no folder can be made in {}", private.display()))
    }

    /// The bot's settings over this folder: an empty project, shown where the bot's own is, and
    /// everything the launcher makes for a run.
    pub fn settings(&self, bot: &Settings) -> Settings {
        Settings {
            inside: Some(bot.inside().to_path_buf()),
            project: self.at.join("project"),
            private: self.at.clone(),
            ..bot.clone()
        }
    }
}

impl Drop for Asks {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.at);
    }
}

/// Makes the folder at `at` and locks it, or gives nothing when another start locked it first.
fn make(at: &Path) -> std::io::Result<Option<File>> {
    let mkdir = |path: &Path| DirBuilder::new().mode(0o700).create(path);
    mkdir(at)?;
    let lock = File::open(at)?;
    if lock.try_lock().is_err() {
        return Ok(None);
    }
    // Not found when another start took it for a left one before the lock.
    mkdir(&at.join("project"))?;
    Ok(Some(lock))
}

/// Removes every folder of an earlier start that no launcher holds. What cannot be removed stays.
fn clear(private: &Path) {
    for entry in std::fs::read_dir(private).into_iter().flatten().flatten() {
        if !entry.file_name().to_string_lossy().starts_with(PREFIX) {
            continue;
        }
        let at = entry.path();
        let left = File::open(&at).ok().filter(|dir| dir.try_lock().is_ok());
        if left.is_some() {
            let _ = std::fs::remove_dir_all(&at);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::{Asks, PREFIX};

    #[test]
    fn a_folder_goes_with_its_start_and_a_left_one_with_the_next() {
        let private = tempfile::tempdir().unwrap();
        let names = || std::fs::read_dir(private.path()).unwrap().count();
        std::fs::create_dir(private.path().join("git")).unwrap();
        let left = private.path().join(format!("{PREFIX}1-0"));
        std::fs::create_dir_all(left.join("project/deep")).unwrap();
        let one = Asks::new(private.path()).unwrap();
        assert!(!left.exists(), "left by a killed launcher");
        let two = Asks::new(private.path()).unwrap();
        assert!(one.at.join("project").is_dir(), "in use, and removed");
        assert_ne!(one.at, two.at);
        drop(one);
        assert!(two.at.join("project").is_dir());
        drop(two);
        assert_eq!(names(), 1, "only the bot's own folder stays");
    }

    /// Many at once: each has a folder of its own, whoever clears meanwhile.
    #[test]
    fn starts_that_race_have_a_folder_each() {
        let private = tempfile::tempdir().unwrap();
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..50 {
                        let asks = Asks::new(private.path()).unwrap();
                        assert!(asks.at.join("project").is_dir());
                    }
                });
            }
        });
        assert_eq!(std::fs::read_dir(private.path()).unwrap().count(), 0);
    }
}
