//! Where a running service leaves its configuration, so that a command of the same user finds it by itself.
//!
//! It is a link to the configuration file, in a folder of that user alone. The folder is at one place below
//! the home folder, whatever `XDG_STATE_HOME` or `XDG_RUNTIME_DIR` say: the service and the terminal may not
//! have the same ones, and would then miss each other without a word. A link says that a service ran, not that
//! it runs: one that was killed leaves its own behind, and takes the same place when it starts again. So who
//! follows it asks at the control socket whether anyone is there.

use crate::private::{self, NotPrivate};
use crate::space::{base64url, digest};
use private_socket::SocketError;
use std::fs::DirBuilder;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, symlink};
use std::path::{Path, PathBuf};

const FOLDER: &str = ".local/state/foldbots/running";

/// Why the folder is not used.
#[derive(Debug, thiserror::Error)]
pub enum Unfit {
    #[error(transparent)]
    NotPrivate(#[from] NotPrivate),
    #[error("{0}{advice}", advice = crate::control::advice(.0))]
    Way(#[from] SocketError),
}

/// A service that runs, until this drops.
pub(crate) struct Listed(PathBuf);

impl Drop for Listed {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

/// Lists the service that runs with the configuration at `config`. None for a process without a home folder.
pub(crate) fn list(config: &Path) -> Result<Option<Listed>, Unfit> {
    let Some(folder) = folder() else {
        return Ok(None);
    };
    let failed = |path: &Path| {
        let path = path.to_owned();
        move |e| NotPrivate::Io(path, e)
    };
    let config = std::fs::canonicalize(config).map_err(failed(config))?;
    let mut builder = DirBuilder::new();
    let made = builder.recursive(true).mode(0o700).create(&folder);
    made.map_err(failed(&folder))?;
    let place = own(&folder)?.join(base64url(&digest(config.as_os_str().as_bytes())));
    // Of a run that was killed: only one service at a time has the store that a configuration names.
    std::fs::remove_file(&place).ok();
    symlink(config, &place).map_err(failed(&place))?;
    Ok(Some(Listed(place)))
}

/// The configurations of the services that run, and of those that were killed.
pub(crate) fn configs() -> Result<Vec<PathBuf>, Unfit> {
    let Some(folder) = folder().filter(|folder| folder.exists()) else {
        return Ok(vec![]);
    };
    let folder = own(&folder)?;
    let read = || -> io::Result<Vec<PathBuf>> {
        let links = std::fs::read_dir(&folder)?.map(|entry| std::fs::read_link(entry?.path()));
        // One that went meanwhile runs no more.
        let mut configs: Vec<PathBuf> = links.filter_map(Result::ok).collect();
        configs.sort();
        Ok(configs)
    };
    Ok(read().map_err(|e| NotPrivate::Io(folder.clone(), e))?)
}

fn folder() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    home.is_absolute().then(|| home.join(FOLDER))
}

/// The folder with no link in its path. No one else can change it, nor any folder on the way to it.
fn own(folder: &Path) -> Result<PathBuf, Unfit> {
    let folder = private::folder(folder)?;
    if let Some(way) = folder.parent() {
        private_socket::check_ancestors(way)?;
    }
    Ok(folder)
}
