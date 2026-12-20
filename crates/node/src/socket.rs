//! The place an exit's socket lives: a private directory, and in it one owner-only socket.

use std::fs::{self, DirBuilder, FileType, Permissions};
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt};
use std::path::Path;

use tokio::net::UnixListener;

use crate::error::ExitError;

/// Makes `dir` a directory only its owner can enter, clears a leftover socket at `socket`, and
/// binds a new one only its owner can connect to. Anything else at `socket` stays, and the call
/// fails.
pub(crate) fn bind(dir: &Path, socket: &Path) -> Result<UnixListener, ExitError> {
    let invalid_dir = |reason| ExitError::InvalidSocketDir {
        path: dir.to_owned(),
        reason,
    };
    match fs::symlink_metadata(dir) {
        Err(error) if error.kind() == ErrorKind::NotFound => DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(ExitError::io("create socket directory"))?,
        Err(error) => return Err(ExitError::io("stat socket directory")(error)),
        // `symlink_metadata` does not follow a symlink, so a symlink is not a directory here.
        Ok(found) if !found.is_dir() => return Err(invalid_dir("not a directory")),
        Ok(_) => {}
    }
    fs::set_permissions(dir, Permissions::from_mode(0o700))
        .map_err(ExitError::io("make socket directory private"))?;

    match fs::symlink_metadata(socket) {
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(ExitError::io("stat socket path")(error)),
        Ok(found) if found.file_type().is_socket() => {
            fs::remove_file(socket).map_err(ExitError::io("remove leftover socket"))?
        }
        Ok(found) => {
            return Err(ExitError::SocketPathTaken {
                path: socket.to_owned(),
                kind: kind(found.file_type()),
            });
        }
    }
    let listener = UnixListener::bind(socket).map_err(ExitError::io("bind exit socket"))?;
    fs::set_permissions(socket, Permissions::from_mode(0o600))
        .map_err(ExitError::io("make socket owner-only"))?;
    Ok(listener)
}

fn kind(file_type: FileType) -> &'static str {
    if file_type.is_symlink() {
        "symlink"
    } else if file_type.is_dir() {
        "directory"
    } else if file_type.is_file() {
        "regular file"
    } else {
        "special file"
    }
}
