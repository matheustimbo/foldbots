//! A bot's settings, read from a JSON file the caller writes, and the launcher's own folder.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::owner::{Error, Git, error};

/// The search path the owner's git runs with.
pub const DEFAULT_PATH: &str = "/usr/local/bin:/usr/bin:/bin";

/// What the launcher needs to start one bot. Paths are absolute. Nothing here names an engine:
/// what is specific to one arrives as a value, such as its own settings file in `protect`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// The owner's project folder. The bot sees it only through the filter.
    pub project: PathBuf,
    /// Where the jail shows the project. The project's own path when absent, so paths match the
    /// engine's.
    #[serde(default)]
    pub inside: Option<PathBuf>,
    /// The launcher's own folder for this bot, mode `0700`, outside everything the jail shows:
    /// the bot's git directory, the mount point, the lock and the report of protected paths.
    pub private: PathBuf,
    /// The bot's state folder, read-write in the jail.
    pub state: PathBuf,
    /// The exit's socket. Its folder is read-only in the jail.
    pub socket: PathBuf,
    /// The loopback port the entry listens on inside the jail. Zero lets the kernel choose.
    #[serde(default)]
    pub port: u16,
    /// The owner's real home folder.
    pub home: PathBuf,
    /// More paths read-only in the jail: the provider's own files.
    #[serde(default)]
    pub read_only: Vec<PathBuf>,
    /// The whole environment inside the jail.
    #[serde(default)]
    pub env: Vec<(String, String)>,
    /// The provider's program, as the jail sees it.
    pub provider: PathBuf,
    /// Project files the bot may not change, relative to the project: an engine's own settings.
    #[serde(default)]
    pub protect: Vec<String>,
    /// MCP servers to remove from the provider's `--mcp-config` arguments before it starts.
    #[serde(default)]
    pub strip_mcp_servers: Vec<String>,
    pub tools: Tools,
}

/// The programs the launcher runs, by absolute paths only root can change.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tools {
    pub bwrap: PathBuf,
    pub gitfilter: PathBuf,
    /// The jail's entry program, bound read-only into the jail.
    pub entry: PathBuf,
    pub git: PathBuf,
}

impl Settings {
    pub fn load(path: &Path) -> Result<Settings, Error> {
        let text = std::fs::read(path)
            .map_err(|e| error!("cannot read the settings {}: {e}", path.display()))?;
        let settings: Settings = serde_json::from_slice(&text)
            .map_err(|e| error!("the settings {} are not valid: {e}", path.display()))?;
        settings.check()?;
        Ok(settings)
    }

    /// Where the jail shows the project.
    pub fn inside(&self) -> &Path {
        self.inside.as_deref().unwrap_or(&self.project)
    }

    /// The owner's git, with the owner's home, so it reads the owner's global config.
    pub fn git(&self) -> Git {
        Git {
            program: self.tools.git.clone(),
            home: self.home.clone(),
            path: DEFAULT_PATH.into(),
        }
    }

    pub fn private(&self) -> Private<'_> {
        Private(&self.private)
    }

    /// Paths absolute, the launcher's folder private to this user and apart from every folder
    /// the jail shows or the bot writes.
    fn check(&self) -> Result<(), Error> {
        let tools = [
            &self.tools.bwrap,
            &self.tools.gitfilter,
            &self.tools.entry,
            &self.tools.git,
        ];
        let named = [
            &self.project,
            &self.private,
            &self.state,
            &self.socket,
            &self.home,
        ]
        .into_iter()
        .chain(&self.read_only)
        .chain([&self.provider])
        .chain(self.inside.as_ref())
        .chain(tools);
        for path in named {
            if !path.is_absolute() {
                return Err(error!("{} is not an absolute path", path.display()));
            }
        }
        let meta = std::fs::symlink_metadata(&self.private)
            .map_err(|e| error!("the launcher's folder {}: {e}", self.private.display()))?;
        if !meta.is_dir() || meta.uid() != rustix::process::geteuid().as_raw() {
            return Err(error!(
                "the launcher's folder {} must be a folder this user owns",
                self.private.display()
            ));
        }
        if meta.mode() & 0o077 != 0 {
            return Err(error!(
                "the launcher's folder {} must be private to its owner (mode 0700)",
                self.private.display()
            ));
        }
        let private = canonical(&self.private)?;
        if private != self.private {
            return Err(error!(
                "the launcher's folder {} must be named as it resolves, {}",
                self.private.display(),
                private.display()
            ));
        }
        let socket_dir = self
            .socket
            .parent()
            .ok_or_else(|| error!("the socket {} has no folder", self.socket.display()))?;
        let shown = [self.project.as_path(), self.state.as_path(), socket_dir]
            .into_iter()
            .chain(self.read_only.iter().map(PathBuf::as_path));
        for path in shown {
            let path = canonical(path)?;
            if path.starts_with(&private) || private.starts_with(&path) {
                return Err(error!(
                    "the launcher's folder {} and {} sit one inside the other",
                    private.display(),
                    path.display()
                ));
            }
            apart_on_disk(&private, &path)?;
        }
        Ok(())
    }
}

/// The launcher's folder and `other` are apart on disk too, not only by path: a bind mount can
/// show a folder inside the project as the launcher's folder, which the filter's own start
/// checks cannot tell.
pub fn apart_on_disk(private: &Path, other: &Path) -> Result<(), Error> {
    if crate::mounts::one_inside_the_other_here(private, other)? {
        return Err(error!(
            "the launcher's folder {} and {} are one inside the other on disk: one of them is a \
             bind mount of a folder of the other",
            private.display(),
            other.display()
        ));
    }
    Ok(())
}

fn canonical(path: &Path) -> Result<PathBuf, Error> {
    path.canonicalize()
        .map_err(|e| error!("cannot resolve {}: {e}", path.display()))
}

/// The files of the launcher's own folder.
#[derive(Clone, Copy)]
pub struct Private<'a>(&'a Path);

impl Private<'_> {
    /// The bot's git directory, which the filter shows as the project's `.git`.
    pub fn git(&self) -> PathBuf {
        self.0.join("git")
    }

    /// The filter's mount point. On the host it stays an empty folder.
    pub fn mount(&self) -> PathBuf {
        self.0.join("mnt")
    }

    /// Held locked while a launcher runs this bot.
    pub fn lock(&self) -> PathBuf {
        self.0.join("lock")
    }

    /// The protected paths and why, as JSON.
    pub fn report(&self) -> PathBuf {
        self.0.join("protected.json")
    }

    pub fn root(&self) -> &Path {
        self.0
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use super::Settings;

    fn write(dir: &Path, private: &Path, state: &Path) -> std::path::PathBuf {
        let settings = serde_json::json!({
            "project": dir.join("project"),
            "private": private,
            "state": state,
            "socket": dir.join("exit/sock"),
            "home": dir.join("home"),
            "provider": "/usr/bin/true",
            "tools": {"bwrap": "/usr/bin/bwrap", "gitfilter": "/x/gf", "entry": "/x/entry", "git": "/usr/bin/git"}
        });
        let file = dir.join("settings.json");
        std::fs::write(&file, settings.to_string()).unwrap();
        file
    }

    fn lab() -> (tempfile::TempDir, std::path::PathBuf) {
        let lab = tempfile::tempdir().unwrap();
        let root = lab.path().canonicalize().unwrap();
        for d in ["project", "private", "state", "exit", "home"] {
            std::fs::create_dir(root.join(d)).unwrap();
        }
        std::fs::set_permissions(root.join("private"), PermissionsExt::from_mode(0o700)).unwrap();
        (lab, root)
    }

    #[test]
    fn valid_settings_load() {
        let (_lab, root) = lab();
        let file = write(&root, &root.join("private"), &root.join("state"));
        let settings = Settings::load(&file).unwrap();
        assert_eq!(settings.inside(), root.join("project"));
        assert_eq!(settings.private().mount(), root.join("private/mnt"));
    }

    #[test]
    fn a_launcher_folder_others_can_enter_is_refused() {
        let (_lab, root) = lab();
        std::fs::set_permissions(root.join("private"), PermissionsExt::from_mode(0o755)).unwrap();
        let file = write(&root, &root.join("private"), &root.join("state"));
        let error = Settings::load(&file).unwrap_err();
        assert!(error.0.contains("mode 0700"), "{error}");
    }

    #[test]
    fn a_launcher_folder_inside_what_the_jail_shows_is_refused() {
        let (_lab, root) = lab();
        let private = root.join("state/private");
        std::fs::create_dir(&private).unwrap();
        std::fs::set_permissions(&private, PermissionsExt::from_mode(0o700)).unwrap();
        let file = write(&root, &private, &root.join("state"));
        let error = Settings::load(&file).unwrap_err();
        assert!(error.0.contains("one inside the other"), "{error}");
        let file = write(&root, &root.join("private"), &root.join("private"));
        assert!(Settings::load(&file).is_err());
    }

    #[test]
    fn unknown_fields_and_relative_paths_are_refused() {
        let (_lab, root) = lab();
        let file = root.join("s.json");
        std::fs::write(&file, r#"{"project": "p", "surprise": 1}"#).unwrap();
        assert!(Settings::load(&file).is_err());
        let good = write(&root, &root.join("private"), &root.join("state"));
        let text = std::fs::read_to_string(&good)
            .unwrap()
            .replace("/usr/bin/true", "true");
        std::fs::write(&good, text).unwrap();
        let error = Settings::load(&good).unwrap_err();
        assert!(error.0.contains("not an absolute path"), "{error}");
    }
}
