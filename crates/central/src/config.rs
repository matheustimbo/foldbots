//! The configuration file: read once, at the start.

use client_contract::Text;
use client_contract::bounds::{NAME_MAX, SPACE_NAME_MAX};
use rustix::fs::OFlags;
use serde::Deserialize;
use std::fs::OpenOptions;
use std::io::{self, Read};
use std::net::SocketAddr;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// The file, as JSON. A field this build does not know is refused, so a misspelled one is not
/// silently without effect.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Config {
    /// Where the store is: an absolute path.
    pub store: PathBuf,
    /// A loopback address and a port. Port 0 takes a free one, which the service prints.
    pub listen: SocketAddr,
    /// The web origins whose pages may connect, as a browser writes them:
    /// `http://127.0.0.1:5173`. None when only apps connect.
    #[serde(default)]
    pub origins: Vec<String>,
    /// The name of a new space. Used only when the store holds none.
    pub space: Text<SPACE_NAME_MAX>,
    /// The name of the machine the bots work on. Used only when the store holds no space.
    pub machine: Text<NAME_MAX>,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} must be an absolute path")]
    NotAbsolute(PathBuf),
    #[error("{0}: {1}")]
    Read(PathBuf, io::Error),
    #[error("{0} {1}")]
    Unsafe(PathBuf, &'static str),
    #[error("{0}: {1}")]
    Invalid(PathBuf, serde_json::Error),
    #[error(
        "{0:?} is not an origin: write scheme://host, or scheme://host:port, and nothing after"
    )]
    NotAnOrigin(String),
}

const MAX_FILE: u64 = 64 << 10;

impl Config {
    /// Reads the file at `path`: a regular file, not a symlink, of this process's user, closed
    /// to everyone else.
    pub fn read(path: &Path) -> Result<Self, ConfigError> {
        let absolute = |p: &Path| {
            p.is_absolute()
                .then_some(())
                .ok_or_else(|| ConfigError::NotAbsolute(p.to_owned()))
        };
        absolute(path)?;
        let failed = |e| ConfigError::Read(path.to_owned(), e);
        let refused = |why| Err(ConfigError::Unsafe(path.to_owned(), why));
        let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(flags.bits() as i32)
            .open(path)
            .map_err(failed)?;
        let found = file.metadata().map_err(failed)?;
        if !found.is_file() {
            return refused("is not a regular file");
        }
        if found.uid() != rustix::process::geteuid().as_raw() {
            return refused("belongs to another user");
        }
        if found.mode() & 0o077 != 0 {
            return refused("is open to other users: chmod 600 it");
        }
        let mut text = String::new();
        file.take(MAX_FILE + 1)
            .read_to_string(&mut text)
            .map_err(failed)?;
        if text.len() as u64 > MAX_FILE {
            return refused("is larger than 64 KiB");
        }
        let config: Self =
            serde_json::from_str(&text).map_err(|e| ConfigError::Invalid(path.to_owned(), e))?;
        absolute(&config.store)?;
        match config.origins.iter().find(|o| !is_origin(o)) {
            Some(bad) => Err(ConfigError::NotAnOrigin(bad.clone())),
            None => Ok(config),
        }
    }
}

/// Whether a browser could send `text` as an origin. One it never sends, such as one with a
/// final slash, would only look like it lets a page in. `null` is every sandboxed page's, so it
/// names no one.
fn is_origin(text: &str) -> bool {
    text.split_once("://").is_some_and(|(scheme, host)| {
        !scheme.is_empty()
            && !host.is_empty()
            && !text
                .bytes()
                .any(|b| b.is_ascii_uppercase() || !b.is_ascii_graphic())
            && !host.contains(['/', '?', '#', '@', '*', '\\', ','])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    const GOOD: &str = r#"{"store":"/srv/central.db","listen":"127.0.0.1:0",
        "origins":["http://127.0.0.1:5173"],"space":"Lume","machine":"torre"}"#;

    fn read(text: &str, mode: u32) -> Result<Config, ConfigError> {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("central.json");
        std::fs::write(&path, text).expect("written");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).expect("chmod");
        Config::read(&path)
    }

    #[test]
    fn a_config_of_its_owner_alone_is_read() {
        let config = read(GOOD, 0o600).expect("a good file");
        assert_eq!(config.store, Path::new("/srv/central.db"));
        assert_eq!(config.origins, ["http://127.0.0.1:5173"]);
    }

    #[test]
    fn a_config_open_to_others_or_reached_by_a_link_is_refused() {
        for mode in [0o640, 0o604, 0o620, 0o601] {
            assert!(
                matches!(read(GOOD, mode), Err(ConfigError::Unsafe(..))),
                "{mode:o}"
            );
        }
        let dir = tempfile::tempdir().expect("a folder");
        let (file, link) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::write(&file, GOOD).expect("written");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).expect("chmod");
        symlink(&file, &link).expect("link");
        assert!(matches!(Config::read(&link), Err(ConfigError::Read(..))));
        assert!(matches!(
            Config::read(Path::new("a")),
            Err(ConfigError::NotAbsolute(_))
        ));
    }

    #[test]
    fn a_config_that_says_something_else_is_refused() {
        for (from, to) in [
            ("\"space\"", "\"spaces\":1,\"space\""),
            ("/srv/central.db", "central.db"),
            ("127.0.0.1:0", "localhost"),
            (":5173\"", ":5173/\""),
            ("http://127.0.0.1:5173", "null"),
            ("http://127.0.0.1:5173", "*"),
            ("http://127.0.0.1:5173", "http://*"),
            ("http://127.0.0.1:5173", "HTTP://a"),
        ] {
            let text = GOOD.replacen(from, to, 1);
            assert_ne!(text, GOOD);
            assert!(read(&text, 0o600).is_err(), "{text}");
        }
        assert!(read(&format!("{GOOD}{}", " ".repeat(70_000)), 0o600).is_err());
    }
}
