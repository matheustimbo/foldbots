//! Why a run ended for what the engine sent, left for the owner in `<private>/refused.json`.
//!
//! The provider shares the launcher's standard error and can write the same words there. This
//! file it cannot reach: the jail never shows the launcher's folder. The reason holds no value of
//! the engine's ([`crate::input`], [`crate::args`]).

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::owner::{Error, error};

/// The largest file read back, far above any reason.
const MOST: u64 = 16 << 10;

const FORMAT: u32 = 1;

/// The last refusal of a bot. It stays until the next one: a start that follows says nothing of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    format: u32,
    /// When, in milliseconds since 1970.
    pub at: u64,
    pub reason: String,
}

/// Leaves `reason` at `path`, whole or not at all, for this user alone.
pub fn write(path: &Path, reason: &str) -> Result<(), Error> {
    let fail = |e: std::io::Error| error!("cannot write {}: {e}", path.display());
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    let record = Record {
        format: FORMAT,
        at,
        reason: reason.to_owned(),
    };
    let text = serde_json::to_vec(&record).map_err(|e| error!("the refusal: {e}"))?;
    // A name of its own: a second launcher may be refused for its arguments at the same time.
    let new = path.with_extension(format!("json.{}-{at}", std::process::id()));
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&new)
        .and_then(|mut file| file.write_all(&text))
        .and_then(|()| std::fs::rename(&new, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    written.map_err(fail)
}

/// The refusal at `path`, or nothing when there is none. A file that is not this user's own, with
/// one name and of the form [`write`] gives, is an error.
pub fn read(path: &Path) -> Result<Option<Record>, Error> {
    let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(error!("cannot read {}: {e}", path.display())),
    };
    own(&file, path)?;
    let mut text = Vec::new();
    file.take(MOST + 1)
        .read_to_end(&mut text)
        .map_err(|e| error!("cannot read {}: {e}", path.display()))?;
    let record = (text.len() as u64 <= MOST)
        .then(|| serde_json::from_slice::<Record>(&text).ok())
        .flatten()
        .filter(|record| record.format == FORMAT);
    record
        .map(Some)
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

    use super::{read, write};

    #[test]
    fn a_refusal_is_read_back_as_it_was_written_and_the_last_one_stays() {
        let lab = tempfile::tempdir().unwrap();
        let path = lab.path().join("refused.json");
        assert_eq!(read(&path).unwrap(), None);
        for reason in [
            "line 2: unknown subtype `x`",
            "argument 3: a second --model",
        ] {
            write(&path, reason).unwrap();
            let record = read(&path).unwrap().unwrap();
            assert_eq!(record.reason, reason);
            assert!(record.at > 0);
        }
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o7777, 0o600);
        // Nothing else is left beside it.
        assert_eq!(std::fs::read_dir(lab.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_file_the_launcher_did_not_write_is_an_error() {
        let lab = tempfile::tempdir().unwrap();
        let path = lab.path().join("refused.json");
        let own = |text: &str| {
            let _ = std::fs::remove_file(&path);
            std::fs::write(&path, text).unwrap();
            std::fs::set_permissions(&path, PermissionsExt::from_mode(0o600)).unwrap();
        };
        own(r#"{"format":1,"at":5,"reason":"r"}"#);
        read(&path).unwrap().expect("the control");
        std::fs::set_permissions(&path, PermissionsExt::from_mode(0o644)).unwrap();
        assert!(read(&path).is_err(), "others may read it");
        for text in [
            "",
            "{}",
            r#"{"format":2,"at":5,"reason":"r"}"#,
            r#"{"format":1,"at":5,"reason":"r","more":1}"#,
            &format!(
                r#"{{"format":1,"at":5,"reason":"{}"}}"#,
                "r".repeat(20 << 10)
            ),
        ] {
            own(text);
            assert!(read(&path).is_err(), "{}", &text[..text.len().min(60)]);
        }
        own(r#"{"format":1,"at":5,"reason":"r"}"#);
        let elsewhere = lab.path().join("elsewhere");
        std::fs::rename(&path, &elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
        assert!(read(&path).is_err(), "a link");
        std::fs::remove_file(&path).unwrap();
        std::fs::hard_link(&elsewhere, &path).unwrap();
        assert!(read(&path).is_err(), "a second name");
    }

    #[test]
    fn a_refusal_that_cannot_be_written_is_an_error() {
        let lab = tempfile::tempdir().unwrap();
        assert!(write(&lab.path().join("none/refused.json"), "r").is_err());
    }
}
