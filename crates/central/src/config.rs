//! The configuration file: read once, at the start, and judged whole before the service touches
//! anything else.

use crate::origin::Origin;
use crate::private::{self, NotPrivate};
use client_contract::Text;
use client_contract::bounds::{NAME_MAX, SPACE_NAME_MAX};
use serde::Deserialize;
use std::fs::OpenOptions;
use std::io::{self, Read};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

/// The file, as JSON. A field this build does not know is refused, so a misspelled one is not
/// silently without effect.
///
/// The service refuses a file others could read or replace. Make it in a folder of its own, of
/// mode 0700, and give it mode 0600: in a folder of mode 0755, what `mkdir` makes by default, it is
/// refused whatever its own mode is.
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
    pub origins: Vec<Origin>,
    /// The folder the web app was built into: an absolute path. The service serves what it holds, and
    /// its page may connect without being named in `origins`. Without it only clients that bring
    /// their own page, or none, are served. Keep it out of every folder a bot can write to: a bot
    /// could else change the page that shows its own requests.
    pub web: Option<PathBuf>,
    /// How many bytes the store may hold, in place of the default
    /// ([`Limits::stored_bytes`](crate::Limits::stored_bytes)).
    pub stored_bytes: Option<u64>,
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
    #[error(transparent)]
    NotPrivate(#[from] NotPrivate),
    #[error("{0} is larger than 64 KiB")]
    TooLarge(PathBuf),
    #[error("{0}: {1}")]
    Invalid(PathBuf, serde_json::Error),
    #[error("{0} is not a loopback address, and the service has no way to know its clients yet")]
    NotLoopback(SocketAddr),
}

const MAX_FILE: u64 = 64 << 10;

impl Config {
    /// Reads the file at `path`: a regular file, not a symlink, of this process's user, closed
    /// to everyone else, in a folder that is too.
    pub fn read(path: &Path) -> Result<Self, ConfigError> {
        let (true, Some(folder), Some(name)) =
            (path.is_absolute(), path.parent(), path.file_name())
        else {
            return Err(ConfigError::NotAbsolute(path.to_owned()));
        };
        let file = private::open(
            &private::within(folder, name)?,
            OpenOptions::new().read(true),
        )?;
        let mut text = String::new();
        file.take(MAX_FILE + 1)
            .read_to_string(&mut text)
            .map_err(|e| ConfigError::Read(path.to_owned(), e))?;
        if text.len() as u64 > MAX_FILE {
            return Err(ConfigError::TooLarge(path.to_owned()));
        }
        let config: Self =
            serde_json::from_str(&text).map_err(|e| ConfigError::Invalid(path.to_owned(), e))?;
        if !config.store.is_absolute() {
            return Err(ConfigError::NotAbsolute(config.store));
        }
        if let Some(web) = config.web.as_ref().filter(|web| !web.is_absolute()) {
            return Err(ConfigError::NotAbsolute(web.clone()));
        }
        if !config.listen.ip().is_loopback() {
            return Err(ConfigError::NotLoopback(config.listen));
        }
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    const GOOD: &str = r#"{"store":"/srv/central.db","listen":"127.0.0.1:0",
        "origins":["http://127.0.0.1:5173"],"space":"Lume","machine":"torre"}"#;

    fn folder() -> tempfile::TempDir {
        let alone = std::fs::Permissions::from_mode(0o700);
        let folder = tempfile::Builder::new().permissions(alone).tempdir();
        folder.expect("a folder")
    }

    fn read(text: &str, mode: u32) -> Result<Config, ConfigError> {
        let dir = folder();
        let path = dir.path().join("central.json");
        std::fs::write(&path, text).expect("written");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).expect("chmod");
        Config::read(&path)
    }

    #[test]
    fn a_config_of_its_owner_alone_is_read() {
        let config = read(GOOD, 0o600).expect("a good file");
        assert_eq!(config.store, Path::new("/srv/central.db"));
        assert_eq!(config.origins[0].as_str(), "http://127.0.0.1:5173");
        assert_eq!((config.origins.len(), config.stored_bytes), (1, None));
    }

    #[test]
    fn a_config_open_to_others_or_reached_by_a_link_is_refused() {
        for mode in [0o640, 0o604, 0o620, 0o601] {
            assert!(
                matches!(
                    read(GOOD, mode),
                    Err(ConfigError::NotPrivate(NotPrivate::Unsafe(..)))
                ),
                "{mode:o}"
            );
        }
        let dir = folder();
        let (file, link) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::write(&file, GOOD).expect("written");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).expect("chmod");
        symlink(&file, &link).expect("link");
        assert!(matches!(
            Config::read(&link),
            Err(ConfigError::NotPrivate(NotPrivate::Io(..)))
        ));
        assert!(matches!(
            Config::read(Path::new("a")),
            Err(ConfigError::NotAbsolute(_))
        ));
    }

    #[test]
    fn the_folder_of_a_config_is_judged_as_the_stores_is() {
        let dir = folder();
        let folder = dir.path().join("real");
        std::fs::create_dir(&folder).expect("made");
        let file = folder.join("central.json");
        std::fs::write(&file, GOOD).expect("written");
        let chmod = |path: &Path, mode| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod");
        };
        chmod(&file, 0o600);
        // A link on the way is resolved, and the rule holds for the folder it ends at.
        let link = dir.path().join("link");
        symlink(&folder, &link).expect("link");
        for (mode, taken) in [(0o755, false), (0o770, false), (0o700, true)] {
            chmod(&folder, mode);
            for way in [&folder, &link] {
                let read = Config::read(&way.join("central.json"));
                assert_eq!(read.is_ok(), taken, "{mode:o} {}", way.display());
            }
        }
    }

    #[test]
    fn a_config_that_says_something_else_is_refused() {
        for (from, to) in [
            ("\"space\"", "\"spaces\":1,\"space\""),
            ("\"space\"", "\"web\":\"dist\",\"space\""),
            ("/srv/central.db", "central.db"),
            ("127.0.0.1:0", "localhost"),
            ("127.0.0.1:0", "0.0.0.0:0"),
            ("http://127.0.0.1:5173", "foo://bar"),
            ("http://127.0.0.1:5173", "http://:5173"),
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
