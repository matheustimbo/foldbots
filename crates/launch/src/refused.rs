//! Why a run ended for what the engine sent, or a session did not start, left for the owner in the
//! folder `<private>/refused`: one file each, under a name no other has, so no refusal takes
//! another's place, whichever launchers of the bot write at once. Who tells the owner removes what
//! it told, once it told it: one told again after a crash is better than one never told.
//!
//! At most [`KEPT`] stay while no one takes them, and a few more when several launchers write at
//! once. To make room for one, the oldest refused session goes whose reason a later one gives too,
//! and the oldest of them all when each gives its own. Only when there is no refused session does the
//! oldest of the rest go: why a run ended is told nowhere else. A session refused when no session's
//! place is left to take is only said on standard error.
//!
//! The provider shares the launcher's standard error and can write the same words there. This
//! folder it cannot reach: the jail never shows the launcher's folder. The reason holds no value of
//! the engine's ([`crate::input`], [`crate::args`]).

use std::collections::HashSet;
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::owner::{Error, error};

/// The largest file read back, far above any reason.
const MOST: u64 = 16 << 10;

/// The most refusals kept while no one takes them.
pub const KEPT: usize = 64;

/// How many names one refusal tries.
const NAMES: usize = 4 * KEPT;

const FORMAT: u32 = 1;

/// What was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    /// A run, for what the engine sent: it ended, or never started its provider.
    Run,
    /// A session, for another one of the bot's: one that is open, and goes on, or one that left
    /// its project mounted. Or any start that could not be given its lock, and so never ran.
    Session,
}

/// One refusal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    format: u32,
    /// When, in milliseconds since 1970.
    pub at: u64,
    pub what: What,
    pub reason: String,
}

/// Leaves one more refusal in the folder `dir`, whole or not at all, for this user alone. Makes the
/// folder if it is missing.
pub fn write(dir: &Path, what: What, reason: &str) -> Result<(), Error> {
    let fail = |e: std::io::Error| error!("cannot write a refusal in {}: {e}", dir.display());
    match DirBuilder::new().mode(0o700).create(dir) {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(fail(e)),
        _ => {}
    }
    if !room(dir, what, reason).map_err(fail)? {
        return Ok(());
    }
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    let record = Record {
        format: FORMAT,
        at,
        what,
        reason: reason.to_owned(),
    };
    let text = serde_json::to_vec(&record).map_err(|e| error!("the refusal: {e}"))?;
    // In the order of their names. Two launchers may come to the same one, in one millisecond and
    // with one process ID, which every inner half has: who comes second takes the next.
    for n in 0..NAMES {
        let name = dir.join(format!("{at:016}-{}-{n:03}", std::process::id()));
        match publish(&name, &text) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            done => return done.map_err(fail),
        }
    }
    Err(error!("no name is free for a refusal in {}", dir.display()))
}

/// Writes `text` whole at `name`, or not at all when something has that name.
fn publish(name: &Path, text: &[u8]) -> std::io::Result<()> {
    let new = name.with_extension("new");
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&new)?;
    let (cwd, alone) = (rustix::fs::CWD, rustix::fs::RenameFlags::NOREPLACE);
    let written = file.write_all(text).and_then(|()| {
        let json = name.with_extension("json");
        Ok(rustix::fs::renameat_with(cwd, &new, cwd, json, alone)?)
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    written
}

/// Makes room in `dir` for one more refusal of `what` for `reason`, or says there is none for it.
fn room(dir: &Path, what: What, reason: &str) -> std::io::Result<bool> {
    let kept = names(dir)?;
    let over = (kept.len() + 1).saturating_sub(KEPT);
    if over == 0 {
        return Ok(true);
    }
    let (mut sessions, mut rest) = (Vec::new(), Vec::new());
    for path in kept {
        match one(&path) {
            Ok(record) if record.what == What::Session => sessions.push((path, record.reason)),
            _ => rest.push(path),
        }
    }
    // More than one place is missing when others wrote at once.
    if what == What::Session && sessions.len() < over {
        return Ok(false);
    }
    // From the newest: the first of each reason to come up is the last to have given it.
    let mut given: HashSet<String> = HashSet::new();
    if what == What::Session {
        given.insert(reason.to_owned());
    }
    let (mut again, mut alone) = (Vec::new(), Vec::new());
    for (path, reason) in sessions.into_iter().rev() {
        match given.insert(reason) {
            true => alone.push(path),
            false => again.push(path),
        }
    }
    let oldest = again.into_iter().rev().chain(alone.into_iter().rev());
    for path in oldest.chain(rest).take(over) {
        let _ = std::fs::remove_file(path);
    }
    Ok(true)
}

/// Leaves the refusal in `dir` for the owner, and says it on standard error: in that order, since
/// only the first is out of the provider's and the engine's reach.
pub fn tell(dir: &Path, what: What, reason: &str) {
    let left = write(dir, what, reason);
    crate::say(&format!("refused: {reason}"));
    if let Err(e) = left {
        crate::say(&e.to_string());
    }
}

/// Every entry of `dir`, by name, the oldest refusal first.
fn names(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut names = std::fs::read_dir(dir)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()?;
    names.sort();
    Ok(names)
}

/// A file in the folder of refusals, and what it holds.
pub type Found = (PathBuf, Result<Record, Error>);

/// The refusals in the folder `dir`, the oldest first, each with its file; none when there is no
/// folder. A file that is not this user's own, with one name and of the form [`write`] gives, is an
/// error of its own.
pub fn read(dir: &Path) -> Result<Vec<Found>, Error> {
    let found = match names(dir) {
        Ok(found) => found,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(error!("cannot read {}: {e}", dir.display())),
    };
    Ok(found
        .into_iter()
        // One being written.
        .filter(|path| path.extension().is_none_or(|e| e != "new"))
        .map(|path| {
            let record = one(&path);
            (path, record)
        })
        .collect())
}

fn one(path: &Path) -> Result<Record, Error> {
    let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(path)
        .map_err(|e| error!("cannot read {}: {e}", path.display()))?;
    own(&file, path)?;
    let mut text = Vec::new();
    file.take(MOST + 1)
        .read_to_end(&mut text)
        .map_err(|e| error!("cannot read {}: {e}", path.display()))?;
    (text.len() as u64 <= MOST)
        .then(|| serde_json::from_slice::<Record>(&text).ok())
        .flatten()
        .filter(|record| record.format == FORMAT)
        .ok_or_else(|| error!("{} is not what the launcher writes", path.display()))
}

fn own(file: &File, path: &Path) -> Result<(), Error> {
    let meta = file
        .metadata()
        .map_err(|e| error!("cannot read {}: {e}", path.display()))?;
    let own = meta.is_file()
        && meta.nlink() == 1
        && meta.uid() == rustix::process::geteuid().as_raw()
        && meta.mode() & 0o077 == 0;
    own.then_some(())
        .ok_or_else(|| error!("{} is not this user's own file", path.display()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::os::unix::fs::PermissionsExt;

    use super::{KEPT, Record, What, read, write};

    fn records(dir: &std::path::Path) -> Vec<Record> {
        let found = read(dir).unwrap().into_iter();
        found.map(|(_, record)| record.unwrap()).collect()
    }

    #[test]
    fn each_refusal_is_read_back_as_it_was_written_beside_the_others() {
        let lab = tempfile::tempdir().unwrap();
        let dir = lab.path().join("refused");
        assert!(read(&dir).unwrap().is_empty());
        // Two of one millisecond among them.
        let all = [
            (What::Run, "line 2: unknown subtype `x`"),
            (What::Session, "another session is open"),
            (What::Run, "argument 3: a second --model"),
        ];
        for (what, reason) in all {
            write(&dir, what, reason).unwrap();
        }
        let got = records(&dir);
        assert_eq!(got.len(), 3, "{got:?}");
        for (what, reason) in all {
            let one = |r: &&Record| (r.what, r.reason.as_str()) == (what, reason);
            assert_eq!(got.iter().filter(one).count(), 1, "{reason}: {got:?}");
        }
        assert!(got[0].at > 0 && got.is_sorted_by_key(|r| r.at));
        let mode =
            |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode(&dir), 0o700);
        for (path, _) in read(&dir).unwrap() {
            assert_eq!(mode(&path), 0o600);
        }
    }

    #[test]
    fn the_newest_are_kept_when_no_one_takes_them() {
        let lab = tempfile::tempdir().unwrap();
        let dir = lab.path().join("refused");
        for n in 0..KEPT + 5 {
            // A millisecond each: in one of their own they have no order.
            std::thread::sleep(std::time::Duration::from_millis(2));
            write(&dir, What::Run, &n.to_string()).unwrap();
        }
        let got: Vec<String> = records(&dir).into_iter().map(|r| r.reason).collect();
        let newest: Vec<String> = (5..KEPT + 5).map(|n| n.to_string()).collect();
        assert_eq!(got, newest);
    }

    /// Every inner half has the same process ID, in a namespace of its own, so two launchers may
    /// write under one name. Threads of one process do here.
    #[test]
    fn refusals_of_one_moment_and_one_process_id_are_all_kept() {
        let lab = tempfile::tempdir().unwrap();
        for round in 0..20 {
            let dir = lab.path().join(round.to_string());
            let start = std::sync::Barrier::new(KEPT / 4);
            std::thread::scope(|scope| {
                for thread in 0..KEPT / 4 {
                    let (dir, start) = (&dir, &start);
                    scope.spawn(move || {
                        start.wait();
                        for n in 0..4 {
                            write(dir, What::Run, &format!("{thread}-{n}")).unwrap();
                        }
                    });
                }
            });
            let mut got: Vec<String> = records(&dir).into_iter().map(|r| r.reason).collect();
            got.sort();
            got.dedup();
            assert_eq!(got.len(), KEPT, "round {round}: {got:?}");
        }
    }

    /// An engine may ask for a session over and over while one is open. That takes no word of why
    /// a run ended from the owner, not even once every place holds one.
    #[test]
    fn sessions_refused_push_out_no_run() {
        let lab = tempfile::tempdir().unwrap();
        let dir = lab.path().join("refused");
        let kept = |what: What| records(&dir).iter().filter(|r| r.what == what).count();
        write(&dir, What::Run, "the oldest of all").unwrap();
        for _ in 0..KEPT + 5 {
            write(&dir, What::Session, "another one is open").unwrap();
        }
        assert_eq!((kept(What::Run), kept(What::Session)), (1, KEPT - 1));
        for n in 1..KEPT {
            write(&dir, What::Run, &n.to_string()).unwrap();
        }
        assert_eq!((kept(What::Run), kept(What::Session)), (KEPT, 0));
        write(&dir, What::Session, "another one is open").unwrap();
        assert_eq!((kept(What::Run), kept(What::Session)), (KEPT, 0));
        // One too many, as when a run and a session are written at once: the next session would
        // need two places, and there is one it may take.
        let other = lab.path().join("other");
        write(&other, What::Session, "written at once").unwrap();
        let (session, _) = read(&other).unwrap().remove(0);
        std::fs::rename(&session, dir.join(session.file_name().unwrap())).unwrap();
        for _ in 0..3 {
            write(&dir, What::Session, "another one is open").unwrap();
            assert_eq!(kept(What::Run), KEPT);
        }
        assert_eq!(records(&dir)[0].reason, "the oldest of all");
    }

    /// A session may be refused for one reason once and for another many times after: the owner
    /// reads of both.
    #[test]
    fn a_reason_goes_only_when_a_later_refusal_says_the_same() {
        let lab = tempfile::tempdir().unwrap();
        let dir = lab.path().join("refused");
        let of = |reason: &str| records(&dir).iter().filter(|r| r.reason == reason).count();
        write(&dir, What::Session, "still mounted").unwrap();
        for _ in 0..KEPT + 5 {
            write(&dir, What::Session, "another one is open").unwrap();
        }
        assert_eq!((of("still mounted"), of("another one is open")), (1, 63));
        // Said again, the later one is enough.
        write(&dir, What::Session, "still mounted").unwrap();
        assert_eq!((of("still mounted"), of("another one is open")), (1, 63));
        // A run takes the place of any session.
        for _ in 0..KEPT {
            write(&dir, What::Run, "a run").unwrap();
        }
        assert_eq!(of("a run"), KEPT);
    }

    #[test]
    fn a_file_the_launcher_did_not_write_is_an_error() {
        let lab = tempfile::tempdir().unwrap();
        let dir = lab.path().join("refused");
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("1.json");
        let own = |text: &str| {
            let _ = std::fs::remove_file(&path);
            std::fs::write(&path, text).unwrap();
            std::fs::set_permissions(&path, PermissionsExt::from_mode(0o600)).unwrap();
        };
        let is_error = || {
            let found = read(&dir).unwrap();
            assert_eq!(found.len(), 1);
            found[0].1.is_err()
        };
        own(r#"{"format":1,"at":5,"what":"run","reason":"r"}"#);
        assert!(!is_error(), "the control");
        std::fs::set_permissions(&path, PermissionsExt::from_mode(0o644)).unwrap();
        assert!(is_error(), "others may read it");
        for text in [
            "",
            "{}",
            r#"{"format":2,"at":5,"what":"run","reason":"r"}"#,
            r#"{"format":1,"at":5,"what":"else","reason":"r"}"#,
            r#"{"format":1,"at":5,"what":"run","reason":"r","more":1}"#,
            &format!(
                r#"{{"format":1,"at":5,"what":"run","reason":"{}"}}"#,
                "r".repeat(20 << 10)
            ),
        ] {
            own(text);
            assert!(is_error(), "{}", &text[..text.len().min(60)]);
        }
        own(r#"{"format":1,"at":5,"what":"run","reason":"r"}"#);
        let elsewhere = lab.path().join("elsewhere");
        std::fs::rename(&path, &elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
        assert!(is_error(), "a link");
        std::fs::remove_file(&path).unwrap();
        std::fs::hard_link(&elsewhere, &path).unwrap();
        assert!(is_error(), "a second name");
    }

    #[test]
    fn a_refusal_that_cannot_be_written_is_an_error() {
        let lab = tempfile::tempdir().unwrap();
        assert!(write(&lab.path().join("none/refused"), What::Run, "r").is_err());
    }
}
