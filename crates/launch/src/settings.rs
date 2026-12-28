//! A bot's settings, read from a JSON file the caller writes, and the launcher's own folder.

use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::owner::{Error, Git, error};
pub use crate::tools::Tools;
use crate::tools::{check_path, default_path, joined};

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
    /// the bot's git directory, the mount point, the lock and its queue, the refusals and, while a
    /// start that takes no turn runs, a folder of its own.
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
    /// The provider's environment inside the jail: these variables, `PWD`, which bubblewrap sets
    /// to the project's path inside, and [`jail::PORT_ENV`] with the port the jail's entry
    /// listens on. Nothing of the caller's environment goes in.
    #[serde(default)]
    pub env: Vec<(String, String)>,
    /// The owner's own Claude Code login, the file on the host. When named, a session's provider
    /// gets the access token it holds then, as [`claude_login::TOKEN_VARIABLE`]: the bot can read
    /// it there and send it wherever it can send text. Nothing else of the file goes in, and a
    /// start that can run no turn gets no token. The jail shows the file nowhere, or the settings are
    /// refused.
    #[serde(default)]
    pub claude_login: Option<PathBuf>,
    /// The provider's program, as the jail sees it.
    pub provider: PathBuf,
    /// Project paths the bot may not change, relative to the project: an engine's own settings.
    /// The filter keeps each, and everything below it, read-only to the bot. Each is a plain
    /// relative path, with no empty, `.` or `..` part, or the settings are refused. The filter
    /// judges paths and follows no link, so the start stops when one of them, a folder above
    /// one or anything below a protected folder is a symbolic link, or a protected file that is not a folder
    /// has more than one hard link ([`crate::protected`]). A path that does not exist passes.
    #[serde(default)]
    pub protect: Vec<String>,
    /// The provider's tool servers by name, as `mcpServers` of its configuration holds them, and
    /// its only ones: none of the engine's reaches it, by an argument or on its standard input.
    /// Names are 1 to 64 letters, digits, `-` or `_`. They go on the provider's command line,
    /// which the bot reads: put no credential in one.
    #[serde(default)]
    pub mcp_servers: serde_json::Map<String, serde_json::Value>,
    /// The search path of the owner's git, the namespace's bubblewrap, the inner half and the
    /// filter: absolute folders at or below the system's ([`jail::SYSTEM`]). The caller's own
    /// `PATH` reaches none of them. `/usr/local/bin`, `/usr/bin` and `/bin` when absent.
    #[serde(default = "default_path")]
    pub path: Vec<PathBuf>,
    /// A value the namespace's bubblewrap, the inner half and the filter carry in their
    /// environment as [`LABEL_ENV`], so the caller can find them from the host. Every user of
    /// the host who can read their environment reads it: put no secret in it.
    #[serde(default)]
    pub label: Option<String>,
    /// How long a start waits for the bot's lock, in seconds: [`crate::queue::WAIT`] when absent.
    /// A test whose point is another than the limit sets one that a loaded machine does not reach.
    /// The service always writes the launcher's own, and refuses a bot's configuration that names it.
    #[serde(default = "default_wait")]
    pub wait_seconds: u16,
    pub tools: Tools,
}

fn default_wait() -> u16 {
    crate::queue::WAIT.as_secs() as u16
}

/// The largest settings file the launcher reads, in bytes: far above any bot's settings, and
/// a bound on what a file named by mistake, such as a device, makes it read.
pub const SETTINGS_BYTES: u64 = 1 << 20;

/// The folder in [`Settings::private`] that says what was refused, and why ([`crate::refused`]).
pub const REFUSED: &str = "refused";

/// The variable that carries [`Settings::label`].
pub const LABEL_ENV: &str = "FOLDBOTS_LAUNCH_LABEL";

impl Settings {
    pub fn load(path: &Path) -> Result<Settings, Error> {
        let settings: Settings = serde_json::from_slice(&read_settings(path)?)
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
            path: self.search_path(),
            caller: None,
        }
    }

    /// [`Settings::path`] as a `PATH` value.
    pub fn search_path(&self) -> std::ffi::OsString {
        joined(&self.path)
    }

    pub fn private(&self) -> Private<'_> {
        Private(&self.private)
    }

    /// The folders the bot writes besides the project, as they resolve: the launcher's folder,
    /// the state and the socket's folder.
    pub fn bot_places(&self) -> Result<Vec<PathBuf>, Error> {
        let socket_dir = self
            .socket
            .parent()
            .ok_or_else(|| error!("the socket {} has no folder", self.socket.display()))?;
        [self.private.as_path(), &self.state, socket_dir]
            .into_iter()
            .map(canonical)
            .collect()
    }

    /// Paths absolute, the launcher's folder private to this user and apart from every folder
    /// the jail shows or the bot writes, and the tools and the search path as [`crate::tools`]
    /// says.
    pub(crate) fn check(&self) -> Result<(), Error> {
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
        .chain(self.claude_login.as_ref())
        .chain(self.inside.as_ref())
        .chain(tools);
        for path in named {
            if !path.is_absolute() {
                return Err(error!("{} is not an absolute path", path.display()));
            }
        }
        if let Some(path) = self
            .protect
            .iter()
            .find(|p| gitfilter::policy::ProjectPath::parse(std::ffi::OsStr::new(p)).is_none())
        {
            return Err(error!(
                "protect names {path:?}, which is not a plain path relative to the project"
            ));
        }
        let private = private_folder(&self.private)?;
        let socket_dir = self
            .socket
            .parent()
            .ok_or_else(|| error!("the socket {} has no folder", self.socket.display()))?;
        let shown = [self.project.as_path(), self.state.as_path(), socket_dir]
            .into_iter()
            .chain(self.read_only.iter().map(PathBuf::as_path));
        let mut places = vec![private.clone()];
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
            places.push(path);
        }
        check_path(&self.path)?;
        if let Some(login) = &self.claude_login {
            self.check_login(login, &places)?;
        }
        let bot = crate::tools::Writes {
            places: self.bot_places()?,
            project: canonical(&self.project)?,
            own: private.join("mnt"),
        };
        self.tools.check(&self.path, &places, &bot)
    }
}

impl Settings {
    /// The owner's Claude login is a file the jail shows nowhere, apart from `places` and held to
    /// the rules of [`crate::tools`], as a tool is. One that is not a file, or not there, is left
    /// for the session to refuse ([`crate::run`]), which tells the owner: a start that runs no
    /// turn needs no login.
    fn check_login(&self, login: &Path, places: &[PathBuf]) -> Result<(), Error> {
        claude_login::supported().map_err(|why| error!("{why}"))?;
        let token = claude_login::TOKEN_VARIABLE;
        if self.env.iter().any(|(name, _)| name == token) {
            return Err(error!(
                "env names {token}, which the launcher sets from the Claude login"
            ));
        }
        match std::fs::symlink_metadata(login) {
            Ok(meta) if meta.is_file() => crate::tools::trusted("claude_login", login, places)
                .map_err(|e| error!("the Claude login: {e}")),
            _ => Ok(()),
        }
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

/// The text of the settings at `path`, [`SETTINGS_BYTES`] at most.
pub(crate) fn read_settings(path: &Path) -> Result<Vec<u8>, Error> {
    let cannot = |e| error!("cannot read the settings {}: {e}", path.display());
    let mut text = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(SETTINGS_BYTES + 1).read_to_end(&mut text))
        .map_err(cannot)?;
    if text.len() as u64 > SETTINGS_BYTES {
        return Err(error!(
            "the settings {} are larger than {SETTINGS_BYTES} bytes",
            path.display()
        ));
    }
    Ok(text)
}

/// The launcher's folder at `path`: this user's, private, and named as it resolves.
pub(crate) fn private_folder(path: &Path) -> Result<PathBuf, Error> {
    let at = path.display();
    let meta =
        std::fs::symlink_metadata(path).map_err(|e| error!("the launcher's folder {at}: {e}"))?;
    if !meta.is_dir() || meta.uid() != rustix::process::geteuid().as_raw() {
        return Err(error!(
            "the launcher's folder {at} must be a folder this user owns"
        ));
    }
    if meta.mode() & 0o077 != 0 {
        return Err(error!(
            "the launcher's folder {at} must be private to its owner (mode 0700)"
        ));
    }
    let private = canonical(path)?;
    if private != path {
        return Err(error!(
            "the launcher's folder {at} must be named as it resolves, {}",
            private.display()
        ));
    }
    Ok(private)
}

fn canonical(path: &Path) -> Result<PathBuf, Error> {
    path.canonicalize()
        .map_err(|e| error!("cannot resolve {}: {e}", path.display()))
}

/// The files of the launcher's own folder.
#[derive(Clone, Copy)]
pub struct Private<'a>(pub(crate) &'a Path);

impl<'a> Private<'a> {
    /// The launcher's folder at `root`.
    pub fn at(root: &'a Path) -> Private<'a> {
        Private(root)
    }
}

impl Private<'_> {
    /// The bot's git directory, which the filter shows as the project's `.git`.
    pub fn git(&self) -> PathBuf {
        self.0.join("git")
    }

    /// The filter's mount point. On the host it stays an empty folder.
    pub fn mount(&self) -> PathBuf {
        self.0.join("mnt")
    }

    /// Held locked while a session of this bot runs, by its launcher and by its namespace.
    pub fn lock(&self) -> PathBuf {
        self.0.join("lock")
    }

    /// Held locked by the start that waits at `place` for [`Private::lock`], 1 being the next to
    /// take it ([`crate::queue`]).
    pub fn waiting(&self, place: usize) -> PathBuf {
        self.0.join(format!("waiting-{place}"))
    }

    /// There once a session of a bot with no wall began ([`crate::open`]). One with a wall has
    /// [`Private::git`] by then.
    pub fn ran(&self) -> PathBuf {
        self.0.join("ran")
    }

    /// What was refused, and why ([`crate::refused`]).
    pub fn refused(&self) -> PathBuf {
        self.0.join(REFUSED)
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
            "tools": crate::tools::lab::json(dir),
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

    /// The launcher's folder named through a link is refused: every later check compares paths
    /// as they resolve.
    #[test]
    fn a_launcher_folder_not_named_as_it_resolves_is_refused() {
        let (_lab, root) = lab();
        std::os::unix::fs::symlink(&root, root.join("alias")).unwrap();
        let file = write(&root, &root.join("alias/private"), &root.join("state"));
        let error = Settings::load(&file).unwrap_err();
        assert!(error.0.contains("named as it resolves"), "{error}");
    }

    /// The launcher's folder below a read-only path is refused like one below the project: the
    /// jail would show the bot's git directory and the mount point.
    #[test]
    fn a_launcher_folder_inside_a_read_only_path_is_refused() {
        let (_lab, root) = lab();
        let shown = root.join("shown");
        let private = shown.join("private");
        std::fs::create_dir_all(&private).unwrap();
        std::fs::set_permissions(&private, PermissionsExt::from_mode(0o700)).unwrap();
        let file = write(&root, &private, &root.join("state"));
        Settings::load(&file).expect("the control, with no read-only path");
        let mut json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        json["read_only"] = serde_json::json!([shown]);
        std::fs::write(&file, json.to_string()).unwrap();
        let error = Settings::load(&file).unwrap_err();
        assert!(error.0.contains("one inside the other"), "{error}");
    }

    /// A tool the bot could replace, or a search path outside the system's folders, is refused
    /// when the settings load; the rules themselves are tested in `tools`.
    #[test]
    fn tools_and_the_search_path_are_checked_on_load() {
        let (_lab, root) = lab();
        let file = write(&root, &root.join("private"), &root.join("state"));
        let mut json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let planted = root.join("project/git");
        std::fs::write(&planted, "").unwrap();
        json["tools"]["git"] = serde_json::json!(planted);
        std::fs::write(&file, json.to_string()).unwrap();
        let error = Settings::load(&file).unwrap_err();
        assert!(error.0.contains("which the bot writes"), "{error}");
        json["tools"]["git"] = serde_json::json!("/usr/bin/git");
        json["path"] = serde_json::json!([root.join("project"), "/usr/bin"]);
        std::fs::write(&file, json.to_string()).unwrap();
        let error = Settings::load(&file).unwrap_err();
        assert!(error.0.contains("at or below one of"), "{error}");
    }

    /// Settings that held a field of the removed git config list, `refuse_warn`,
    /// `refuse_reported` or `inert_programs`, are refused by name, never read as if the field
    /// meant nothing.
    #[test]
    fn a_field_of_the_removed_config_list_is_refused_by_name() {
        let (_lab, root) = lab();
        let file = write(&root, &root.join("private"), &root.join("state"));
        Settings::load(&file).expect("the control");
        for (field, value) in [
            ("refuse_warn", serde_json::json!(true)),
            ("refuse_warn", serde_json::json!(false)),
            ("refuse_reported", serde_json::json!(true)),
            ("inert_programs", serde_json::json!(["less"])),
        ] {
            let mut json: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            json[field] = value;
            let old = root.join("old.json");
            std::fs::write(&old, json.to_string()).unwrap();
            let error = Settings::load(&old).unwrap_err();
            assert!(
                error.0.contains(&format!("unknown field `{field}`")),
                "{field}: {error}"
            );
        }
    }

    /// A Claude login the jail would show, one anyone else could swap, and a token already in the
    /// settings are refused at load. One that is not there loads: the session says so.
    #[test]
    fn a_claude_login_the_bot_could_see_or_change_is_refused() {
        let (_lab, root) = lab();
        let file = write(&root, &root.join("private"), &root.join("state"));
        let load = |login: &Path, more: serde_json::Value| {
            let mut json: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            json["claude_login"] = serde_json::json!(login);
            for (name, value) in more.as_object().unwrap() {
                json[name] = value.clone();
            }
            let at = root.join("login.json");
            std::fs::write(&at, json.to_string()).unwrap();
            Settings::load(&at).map(drop).map_err(|e| e.0)
        };
        let none = serde_json::json!({});
        let put = |folder: &str| {
            let folder = root.join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            let login = folder.join(claude_login::FILE);
            std::fs::write(&login, "{}").unwrap();
            std::fs::set_permissions(&login, PermissionsExt::from_mode(0o600)).unwrap();
            login
        };
        let good = put("home/.claude");
        load(&good, none.clone()).expect("the control");
        load(&root.join("home/none"), none.clone()).expect("one that is not there");
        for folder in ["project/x", "state/x", "private/x", "exit/x"] {
            let error = load(&put(folder), none.clone()).unwrap_err();
            assert!(error.contains("the Claude login"), "{folder}: {error}");
        }
        let shown = serde_json::json!({"read_only": [root.join("home/.claude")]});
        let error = load(&good, shown).unwrap_err();
        assert!(error.contains("the Claude login"), "{error}");
        let error = load(Path::new("home/x"), none.clone()).unwrap_err();
        assert!(error.contains("not an absolute path"), "{error}");
        let named = serde_json::json!({"env": [[claude_login::TOKEN_VARIABLE, "x"]]});
        let error = load(&good, named).unwrap_err();
        assert!(error.contains(claude_login::TOKEN_VARIABLE), "{error}");
        std::fs::set_permissions(good.parent().unwrap(), PermissionsExt::from_mode(0o777)).unwrap();
        let error = load(&good, none).unwrap_err();
        assert!(error.contains("the Claude login"), "{error}");
    }

    /// Each `protect` path is a plain path relative to the project, as the filter takes it.
    #[test]
    fn a_protect_path_that_is_not_plain_and_relative_is_refused() {
        let (_lab, root) = lab();
        let file = write(&root, &root.join("private"), &root.join("state"));
        let mut json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        json["protect"] = serde_json::json!(["t3.json", "config/app.json"]);
        std::fs::write(&file, json.to_string()).unwrap();
        Settings::load(&file).expect("the control");
        for bad in ["", "/etc/passwd", "../t3.json", "a/./b", "a//b", "a/.."] {
            json["protect"] = serde_json::json!(["t3.json", bad]);
            std::fs::write(&file, json.to_string()).unwrap();
            let error = Settings::load(&file).unwrap_err();
            assert!(error.0.contains("not a plain path"), "{bad:?}: {error}");
        }
    }

    /// An unknown field is refused by name, in settings that hold every required field, and so
    /// is a relative path.
    #[test]
    fn unknown_fields_and_relative_paths_are_refused() {
        let (_lab, root) = lab();
        let good = write(&root, &root.join("private"), &root.join("state"));
        Settings::load(&good).expect("the control");
        let mut json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&good).unwrap()).unwrap();
        json["surprise"] = serde_json::json!(1);
        let file = root.join("s.json");
        std::fs::write(&file, json.to_string()).unwrap();
        let error = Settings::load(&file).unwrap_err();
        assert!(error.0.contains("unknown field `surprise`"), "{error}");
        let text = std::fs::read_to_string(&good)
            .unwrap()
            .replace("/usr/bin/true", "true");
        std::fs::write(&good, text).unwrap();
        let error = Settings::load(&good).unwrap_err();
        assert!(error.0.contains("not an absolute path"), "{error}");
    }

    /// A settings file past [`super::SETTINGS_BYTES`] is refused before it is parsed; one at
    /// the cap is parsed.
    #[test]
    fn a_settings_file_past_the_cap_is_refused() {
        let (_lab, root) = lab();
        let file = write(&root, &root.join("private"), &root.join("state"));
        let text = std::fs::read_to_string(&file).unwrap();
        let cap = usize::try_from(super::SETTINGS_BYTES).unwrap();
        let padded = |len: usize| format!("{text}{}", " ".repeat(len - text.len()));
        std::fs::write(&file, padded(cap)).unwrap();
        Settings::load(&file).expect("at the cap");
        std::fs::write(&file, padded(cap + 1)).unwrap();
        let error = Settings::load(&file).unwrap_err();
        assert!(error.0.contains("larger than"), "{error}");
    }
}
