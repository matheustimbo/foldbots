//! Where a running service says that it runs, so that a command of the same user finds it by itself.
//!
//! It is a link in a folder of that user alone. The link leads to the configuration, and its name is the
//! store's folder, where the control socket is. So a command calls the service where it listens, and not where
//! the file says today: a service goes on with the configuration it read, whatever became of the file since.
//! And a store, which has one service at a time, has one place in the list.
//!
//! The list is at one place below the home folder, whatever `XDG_STATE_HOME` or `XDG_RUNTIME_DIR` say: the
//! service and the terminal may not have the same ones, and would then miss each other without a word. A link
//! says that a service ran, not that it runs: one that was killed leaves its own behind, until the next
//! service with that store takes its place. So who follows it asks at the control socket whether anyone is
//! there.

use crate::private::{self, NotPrivate};
use crate::space::base64url;
use private_socket::SocketError;
use std::ffi::OsString;
use std::fs::DirBuilder;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, symlink};
use std::path::{Path, PathBuf};

const LIST: &str = ".local/state/foldbots/running";

/// Why there is no list.
#[derive(Debug, thiserror::Error)]
pub enum Unfit {
    #[error("`HOME` does not say where the home folder is, by an absolute path")]
    NoHome,
    #[error(transparent)]
    NotPrivate(#[from] NotPrivate),
    #[error("{0}{advice}", advice = crate::control::advice(.0))]
    Way(#[from] SocketError),
}

/// A service that runs, or one that was killed.
pub(crate) struct Running {
    /// The file it started with.
    pub config: PathBuf,
    /// The folder of its store.
    pub folder: PathBuf,
    /// Its link. None for one that is not in the list.
    pub place: Option<PathBuf>,
}

impl Running {
    pub fn unlisted(config: &Path, folder: &Path) -> Self {
        Self {
            config: config.to_owned(),
            folder: folder.to_owned(),
            place: None,
        }
    }
}

/// The place of a service in the list, until this drops.
pub(crate) struct Listed {
    place: PathBuf,
    /// The link this service made.
    made: Made,
}

impl Drop for Listed {
    fn drop(&mut self) {
        // The folder of the store may have moved, and another service come up where it was, with this place.
        if made(&self.place).is_ok_and(|now| now == self.made) {
            std::fs::remove_file(&self.place).ok();
        }
    }
}

/// Which link lies at a place: its device and inode, and when it was made, since the next one may get the
/// inode of one that is gone.
type Made = (u64, u64, i64, i64);

fn made(place: &Path) -> io::Result<Made> {
    let link = std::fs::symlink_metadata(place)?;
    Ok((link.dev(), link.ino(), link.ctime(), link.ctime_nsec()))
}

/// Lists the service that runs with the configuration at `config` and has the store in `folder`, a path with
/// no link in it. Drop what this gives while the store is still held: the next service with it has the same
/// place.
pub(crate) fn list(config: &Path, folder: &Path) -> Result<Listed, Unfit> {
    let list = list_of_this_user().ok_or(Unfit::NoHome)?;
    let failed = |path: &Path| {
        let path = path.to_owned();
        move |e| NotPrivate::Io(path, e)
    };
    let config = std::fs::canonicalize(config).map_err(failed(config))?;
    // Judged before anything is made in it.
    let there = list.ancestors().find(|way| way.exists()).unwrap_or(&list);
    let there = std::fs::canonicalize(there).map_err(failed(there))?;
    private_socket::check_ancestors(&there)?;
    let mut builder = DirBuilder::new();
    let there = builder.recursive(true).mode(0o700).create(&list);
    there.map_err(failed(&list))?;
    // A name holds 255 bytes, and the folder of a socket has at most 94: 126 as text.
    let place = own(&list)?.join(base64url(folder.as_os_str().as_bytes()));
    // Of a service that was killed: this one has its store now.
    std::fs::remove_file(&place).ok();
    symlink(config, &place).map_err(failed(&place))?;
    let made = made(&place).map_err(failed(&place))?;
    Ok(Listed { place, made })
}

/// The services in the list. None for who has no home folder.
pub(crate) fn listed() -> Result<Vec<Running>, Unfit> {
    let Some(list) = list_of_this_user().filter(|list| list.exists()) else {
        return Ok(vec![]);
    };
    let list = own(&list)?;
    let read = || -> io::Result<Vec<Running>> {
        let mut found = vec![];
        for entry in std::fs::read_dir(&list)? {
            let entry = entry?;
            // One that went meanwhile runs no more, and what has another name is not of the list.
            let (Ok(config), Some(folder)) = (
                std::fs::read_link(entry.path()),
                folder_in(&entry.file_name()),
            ) else {
                continue;
            };
            let place = Some(entry.path());
            found.push(Running {
                config,
                folder,
                place,
            });
        }
        found.sort_by(|a, b| (&a.config, &a.folder).cmp(&(&b.config, &b.folder)));
        Ok(found)
    };
    Ok(read().map_err(|e| NotPrivate::Io(list.clone(), e))?)
}

/// The folder that the name of a link says.
fn folder_in(name: &std::ffi::OsStr) -> Option<PathBuf> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(name.as_bytes());
    let folder = PathBuf::from(OsString::from_vec(bytes.ok()?));
    folder.is_absolute().then_some(folder)
}

fn list_of_this_user() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    home.is_absolute().then(|| home.join(LIST))
}

/// The list's folder with no link in its path. No one else can change it, nor any folder on the way to it.
fn own(list: &Path) -> Result<PathBuf, Unfit> {
    let list = private::folder(list)?;
    if let Some(way) = list.parent() {
        private_socket::check_ancestors(way)?;
    }
    Ok(list)
}
