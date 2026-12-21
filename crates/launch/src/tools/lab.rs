//! Tools for unit tests, so `mise run check` needs no bubblewrap, `fusermount3` or other
//! set-user-ID helper on the host: `mise run launch` runs the real ones.
//!
//! A tool the test makes passes the trust rules as a file of the launcher's own user: the test
//! owns it and its folder, both are closed to other users, it has one name, and it sits in the
//! test's temporary folder, apart from every folder the bot writes, with no mount at or below it.
//! Every folder above it belongs to root or this user and is closed to others, or is root's with
//! the sticky bit, as `/tmp` is. A temporary folder on an overlay or FUSE is refused, as a
//! tool's folder there is.
//!
//! The mount helper must resolve below the system's folders, which a test cannot write, so a
//! test that only checks where it lives names [`MOUNT_HELPER`] instead.

#![allow(clippy::unwrap_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::Tools;

/// A file of root's below the system's folders on every Linux host. Tests that check only where
/// the mount helper lives name it; none runs it.
pub const MOUNT_HELPER: &str = "/usr/bin/true";

/// A program file in a fresh folder of its own, both closed to other users.
pub fn program(dir: &Path, name: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::set_permissions(dir, PermissionsExt::from_mode(0o700)).unwrap();
    let file = dir.join(name);
    std::fs::write(&file, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&file, PermissionsExt::from_mode(0o755)).unwrap();
    file
}

/// Tools for a lab at `root`: bubblewrap made in `root/tools`, the system's `git`, and
/// [`MOUNT_HELPER`] as the mount helper. The filter and the entry are `/usr/bin/true`.
pub fn tools(root: &Path) -> Tools {
    Tools {
        bwrap: program(&root.join("tools"), "bwrap"),
        gitfilter: "/usr/bin/true".into(),
        entry: "/usr/bin/true".into(),
        git: "/usr/bin/git".into(),
        fusermount: Some(MOUNT_HELPER.into()),
    }
}

/// [`tools`] as the settings file names them.
pub fn json(root: &Path) -> serde_json::Value {
    let tools = tools(root);
    serde_json::json!({
        "bwrap": tools.bwrap,
        "gitfilter": tools.gitfilter,
        "entry": tools.entry,
        "git": tools.git,
        "fusermount": tools.fusermount,
    })
}
