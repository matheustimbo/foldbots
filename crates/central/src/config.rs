//! The configuration file: read once, at the start, and judged whole before the service touches
//! anything else.

use crate::bots::{Bots, Named};
use crate::origin::Address;
use crate::private::{self, NotPrivate};
use client_contract::Text;
use client_contract::bounds::{NAME_MAX, SPACE_NAME_MAX};
use serde::{Deserialize, Deserializer};
use std::fmt;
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
    /// The folder the web app was built into: an absolute path. The service serves what it holds, and
    /// no other page may connect. Without it only clients that are no page are served. Keep it out of
    /// every folder a bot can write to: a bot could else change the page that shows its own requests.
    pub web: Option<PathBuf>,
    /// The address other devices call this computer by, over Tailscale: `https://`, its whole name in small
    /// letters, a port only when it is not 443, and nothing after. Without it the service answers to this
    /// computer's own names alone.
    #[serde(default, deserialize_with = "written")]
    pub address: Option<Address>,
    /// How many bytes the store may hold, in place of the default
    /// ([`Limits::stored_bytes`](crate::Limits::stored_bytes)).
    pub stored_bytes: Option<u64>,
    /// The name of the first space of a new store. Used only when the store holds none.
    pub space: Text<SPACE_NAME_MAX>,
    /// The name of the machine the bots work on. Used only when the store holds no space.
    pub machine: Text<NAME_MAX>,
    /// The bots of the space. The file is the truth: each start gives every bot what the file says
    /// of it, over a name it got in the app, and pauses one the file no longer names. May be left out
    /// only while the space has no bots, or with `foldbots-central --lab`, which then leaves them as
    /// they are.
    #[serde(default, deserialize_with = "written")]
    pub bots: Option<Bots>,
    /// The updater that brings a newer version of FoldBots when a device asks for it. Without this section
    /// nobody can ask from the app, and the service is what it is without one.
    #[serde(default, deserialize_with = "written")]
    pub update: Option<UpdateSection>,
    /// What the engine is to know. The service passes it on and does not read it.
    #[serde(default)]
    pub engine: EngineSection,
}

/// Where the service meets the updater. It names no version, no address and no branch: those are the
/// updater's own business, and no client and no file of the service has a say in them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UpdateSection {
    /// The folder of the two files, `asked` and `state`: an absolute path, of mode 0700. While it is not there
    /// the service runs, and says that there is nobody to ask.
    pub folder: PathBuf,
}

/// Reads a field that is there, so that `null` is a mistake in it and not the same as none.
fn written<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// The `engine` section as the file has it, `null` when it has none. Only the engine knows what is in
/// it, so its `Debug` shows nothing.
#[derive(Clone, Default, Deserialize)]
#[serde(transparent)]
pub struct EngineSection(serde_json::Value);

impl EngineSection {
    pub fn into_value(self) -> serde_json::Value {
        self.0
    }
}

impl fmt::Debug for EngineSection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EngineSection(not shown)")
    }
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
    Invalid(PathBuf, String),
    /// A field of the builds before the door asked for a credential.
    #[error(
        "{0}: take `origins` out of it. No page of another origin may connect any more, only the one the service serves from the folder that `web` names"
    )]
    Origins(PathBuf),
    #[error("{0} is not a loopback address, and the service listens for this computer alone")]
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
        let Named(config): Named<Self> = serde_json::from_str(&text).map_err(|e| {
            if has_origins(&text) {
                return ConfigError::Origins(path.to_owned());
            }
            ConfigError::Invalid(path.to_owned(), without_values(&e))
        })?;
        if !config.store.is_absolute() {
            return Err(ConfigError::NotAbsolute(config.store));
        }
        if let Some(web) = config.web.as_ref().filter(|web| !web.is_absolute()) {
            return Err(ConfigError::NotAbsolute(web.clone()));
        }
        if let Some(update) = config.update.as_ref().filter(|u| !u.folder.is_absolute()) {
            return Err(ConfigError::NotAbsolute(update.folder.clone()));
        }
        if !config.listen.ip().is_loopback() {
            return Err(ConfigError::NotLoopback(config.listen));
        }
        Ok(config)
    }
}

fn has_origins(text: &str) -> bool {
    let file: Result<serde_json::Value, _> = serde_json::from_str(text);
    file.is_ok_and(|file| file.get("origins").is_some())
}

/// What is wrong with the file and where, without what the file holds there: a secret may stand in
/// the wrong place. serde quotes a value of the wrong type, and a field it does not know, between the
/// kind of the mistake and what it expected. The other errors of this module and those of the web app
/// come once the file was read whole, and they do show a value: the path in `store` or `web`, and the
/// address in `listen`.
fn without_values(error: &serde_json::Error) -> String {
    let said = error.to_string();
    let quoting = ["invalid type", "invalid value", "unknown field"];
    let kind = quoting.iter().find(|kind| said.starts_with(*kind));
    match (kind, said.rfind(", expected ")) {
        (Some(kind), Some(expected)) => format!("{kind}{}", &said[expected..]),
        (Some(kind), None) => format!("{kind} at line {}", error.line()),
        (None, _) => said,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    const GOOD: &str = r#"{"store":"/srv/central.db","listen":"127.0.0.1:0",
        "space":"Lume","machine":"torre"}"#;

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
        assert_eq!(config.stored_bytes, None);
        assert_eq!(config.address, None);
        assert_eq!(config.bots, None);
        assert!(config.engine.into_value().is_null());
    }

    const LIA: &str = r#"{"id":"lia","name":"Lia","job":"Code","role":"Helps","look":{"shape":"cat",
        "color":"mint","eyes":"round","mouth":"none","cheek":"plain","temperament":"curious"}}"#;
    const LOOK: &str = r#"{"shape":"cat",
        "color":"mint","eyes":"round","mouth":"none","cheek":"plain","temperament":"curious"}"#;

    /// Reads a good file with more fields at its end.
    fn read_with(more: &str) -> Result<Config, ConfigError> {
        let text = GOOD.strip_suffix('}').expect("an object");
        read(&format!("{text},{more}}}"), 0o600)
    }

    #[test]
    fn the_bots_and_the_section_of_the_engine_are_read() {
        let max = LIA
            .replace("\"lia\"", "\"Max-2_\"")
            .replace(r#""job":"Code","#, "");
        let section = r#"{"node":"/a","deep":[{"x":null}, 1.5, "SECRET"]}"#;
        let config = read_with(&format!(r#""bots":[{LIA},{max}],"engine":{section}"#));
        let config = config.expect("a good file");
        assert!(!format!("{config:?}").contains("SECRET"));
        let bots = config.bots.expect("a list");
        let found: Vec<_> = bots.iter().map(|b| (&*b.id.0, b.job.as_deref())).collect();
        assert_eq!(found, [("lia", Some("Code")), ("Max-2_", None)]);
        let given: serde_json::Value = serde_json::from_str(section).expect("json");
        assert_eq!(config.engine.into_value(), given);
        // What joins an emoji shows, and a role may have more than one line.
        let shown = LIA
            .replace("\"Lia\"", "\"Lia 👩\u{200d}💻\"")
            .replace("\"Helps\"", "\"Helps\\nwith tests\"");
        read_with(&format!(r#""bots":[{shown}]"#)).expect("a good file");
        // No bots at all is a list too.
        let none = read_with(r#""bots":[]"#).expect("a good file").bots;
        assert_eq!(none, Some(Bots::default()));
    }

    #[test]
    fn a_bad_list_of_bots_refuses_the_file_and_the_reason_quotes_nothing_of_it() {
        // The second of two bots, with one thing about it changed.
        let second = |from: &str, to: &str| {
            let other = LIA.replace("\"lia\"", "\"max\"");
            let bad = other.replacen(from, to, 1);
            assert_ne!(bad, other, "{from}");
            format!("[{LIA},{bad}]")
        };
        let long = |more: usize| format!("\"SECRET{}\"", "x".repeat(more));
        let id = |text: &str| second("\"max\"", text);
        let name = |text: &str| second("\"Lia\"", text);
        let role = |text: &str| second("\"Helps\"", text);
        let job = |text: &str| second("\"Code\"", text);
        let gone = |field: &str| second(field, "");
        let secret = "\"SECRET\"";
        let many: Vec<_> = (0..51)
            .map(|n| LIA.replace("\"lia\"", &format!("\"b{n}\"")))
            .collect();
        let bad_id = "bot 2 of `bots`: its `id` is not 1 to 32";
        let same_id = "bots 1 and 2 of `bots` have the same id";
        let no_list = "invalid type, expected a sequence";
        let no_bot = "invalid type, expected an object";
        let cases = [
            (secret.to_owned(), no_list),
            ("null".to_owned(), no_list),
            ("{}".to_owned(), no_list),
            (format!("[{secret}]"), no_bot),
            ("[\"a, expected SECRET\"]".to_owned(), no_bot),
            (format!("[{}]", many.join(",")), "`bots` holds more than 50"),
            (id("\"lia\""), same_id),
            (id("\"LIA\""), same_id),
            (
                format!("[{LIA},{},{LIA}]", LIA.replace("\"lia\"", "\"max\"")),
                "bots 1 and 3 of `bots` have the same id",
            ),
            (id("\"\""), bad_id),
            (id("\"-SECRET\""), bad_id),
            (id("\"SECRET/x\""), bad_id),
            (id("\"SECRETé\""), bad_id),
            (id(&long(27)), bad_id),
            (id(&long(99)), "expected at most 64"),
            (gone("\"id\":\"max\","), "missing field `id`"),
            (gone("\"name\":\"Lia\","), "missing field `name`"),
            (gone("\"role\":\"Helps\","), "missing field `role`"),
            (gone("\"eyes\":\"round\","), "missing field `eyes`"),
            (id("\"max\",\"id\":\"SECRET\""), "duplicate field `id`"),
            (
                second("\"round\"", "\"round\",\"eyes\":\"SECRET\""),
                "duplicate field `eyes`",
            ),
            (
                second("\"id\"", "\"SECRET\":1,\"id\""),
                "unknown field, expected one of `id`",
            ),
            (
                second("\"eyes\"", "\"SECRET\":1,\"eyes\""),
                "unknown field, expected one of `shape`",
            ),
            (name("7351946028"), "invalid type, expected a string"),
            (name("[\"SECRET\"]"), "invalid type, expected a string"),
            (
                name("\" \\u0085 \""),
                "bot 2 of `bots`: its `name` is blank",
            ),
            (name("\"SECRET\\nb\""), "bot 2 of `bots`: its `name`"),
            (name("\"SECRET\\u001b[2J\""), "bot 2 of `bots`: its `name`"),
            (name("\"SECRET\\u0000\""), "bot 2 of `bots`: its `name`"),
            (name(&long(35)), "expected at most 40"),
            (role("\"\""), "bot 2 of `bots`: its `role` is blank"),
            (role("\"SECRET\\u001b[2J\""), "bot 2 of `bots`: its `role`"),
            (role("\"SECRET\\u202e\""), "bot 2 of `bots`: its `role`"),
            (name("\"SECRET\\u202e\""), "bot 2 of `bots`: its `name`"),
            (name("\"SECRET\\u2066\""), "bot 2 of `bots`: its `name`"),
            (name("\"\\u200b\""), "bot 2 of `bots`: its `name`"),
            (name("\"SECRET\\ufeff\""), "bot 2 of `bots`: its `name`"),
            (job("\"SECRET\\u200b\""), "bot 2 of `bots`: its `job`"),
            (role(&long(115)), "expected at most 120"),
            (job("\"\""), "bot 2 of `bots`: its `job`"),
            (job("\"SECRET\\nb\""), "bot 2 of `bots`: its `job`"),
            (job("\"SECRET\\u001b[2J\""), "bot 2 of `bots`: its `job`"),
            (job(&long(19)), "expected at most 24"),
            (format!(r#"[["SECRET","Lia","Helps",null,{LOOK}]]"#), no_bot),
            (
                second(LOOK, r#"["cat","mint","round","none","plain","curious"]"#),
                no_bot,
            ),
            (second("\"cat\"", secret), "bot 2 of `bots`: no `shape`"),
            (second("\"mint\"", secret), "bot 2 of `bots`: no `color`"),
            (second("\"round\"", secret), "bot 2 of `bots`: no `eyes`"),
            (second("\"none\"", secret), "bot 2 of `bots`: no `mouth`"),
            (second("\"plain\"", secret), "bot 2 of `bots`: no `cheek`"),
            (
                second("\"curious\"", secret),
                "bot 2 of `bots`: no `temperament`",
            ),
        ];
        for (list, why) in cases {
            let refused = read_with(&format!("\"engine\":{secret},\"bots\":{list}"));
            let said = refused.expect_err(&list).to_string();
            assert!(said.contains(why), "{list}: {said}");
            assert!(said.contains(" at line "), "{said}");
            assert!(
                !said.contains("SECRET") && !said.contains("7351946028"),
                "{said}"
            );
        }
        // The same holds for a secret in the wrong place of the rest of the file.
        for wrong in [
            "\"SECRET\":1",
            "\"storedBytes\":\"SECRET\"",
            "\"web\":[\"SECRET\"]",
        ] {
            let said = read_with(wrong).expect_err(wrong).to_string();
            assert!(!said.contains("SECRET"), "{said}");
        }
    }

    #[test]
    fn an_address_is_read_and_a_wrong_one_refuses_the_file_and_is_not_quoted() {
        let good = "https://machine.example-tailnet.ts.net";
        let config = read_with(&format!("\"address\":\"{good}\"")).expect("a good file");
        assert_eq!(config.address.expect("an address").as_str(), good);
        for (wrong, why) in [
            ("\"http://secret.example-tailnet.ts.net\"", "write https://"),
            (
                "\"https://secret.example-tailnet.ts.net/\"",
                "nothing after",
            ),
            ("\"https://Secret.example-tailnet.ts.net\"", "small letters"),
            ("\"https://secret.example-tailnet.ts.net:443\"", "not 443"),
            ("\"https://secret\"", "whole name"),
            ("\"\"", "`address`"),
            ("null", "expected a string"),
            (
                "[\"https://secret.example-tailnet.ts.net\"]",
                "expected a string",
            ),
        ] {
            let refused = read_with(&format!("\"address\":{wrong}")).expect_err(wrong);
            let said = refused.to_string();
            assert!(said.contains(why) && said.contains(" at line "), "{said}");
            assert!(!said.to_lowercase().contains("secret"), "{said}");
        }
    }

    /// A file of the builds before had a list of origins. It says what to do about it, whatever stood there.
    #[test]
    fn a_file_that_still_has_origins_is_told_to_take_them_out() {
        for left in [
            r#""origins":["http://127.0.0.1:5173"]"#,
            r#""origins":[]"#,
            r#""origins":null"#,
            r#""origins":"SECRET""#,
            r#""SECRET":1,"origins":[]"#,
        ] {
            let refused = read_with(left).expect_err(left);
            assert!(matches!(refused, ConfigError::Origins(_)), "{left}");
            let said = refused.to_string();
            assert!(said.contains("take `origins` out of it"), "{said}");
            assert!(!said.contains("SECRET"), "{said}");
        }
        // The word elsewhere is no such field, and no field to choose from either.
        for other in [r#""space ":"origins""#, r#""engin":{"origins":1}"#] {
            let refused = read_with(other).expect_err(other);
            assert!(matches!(refused, ConfigError::Invalid(..)), "{other}");
            assert!(!refused.to_string().contains("origins"), "{refused}");
        }
        read_with(r#""engine":{"origins":[]}"#).expect("the engine's own business");
    }

    #[test]
    fn the_section_of_the_updater_names_a_folder_and_nothing_else() {
        assert_eq!(read(GOOD, 0o600).expect("a good file").update, None);
        let config = read_with(r#""update":{"folder":"/srv/update"}"#).expect("a good file");
        let folder = PathBuf::from("/srv/update");
        assert_eq!(config.update, Some(UpdateSection { folder }));
        for wrong in [
            "null",
            "{}",
            "\"/srv/update\"",
            r#"{"folder":"update"}"#,
            r#"{"folder":null}"#,
        ] {
            assert!(
                read_with(&format!("\"update\":{wrong}")).is_err(),
                "{wrong}"
            );
        }
        for other in [
            "version", "commit", "branch", "address", "url", "remote", "command",
        ] {
            let more = format!(r#""update":{{"folder":"/srv/update","{other}":"SECRET"}}"#);
            let said = read_with(&more).expect_err(other).to_string();
            assert!(said.contains("unknown field"), "{said}");
            assert!(!said.contains("SECRET"), "{said}");
        }
    }

    #[test]
    fn a_file_that_names_no_field_is_refused() {
        let by_place = r#"["/srv/central.db","127.0.0.1:0",null,null,"Lume","torre",[],null,null]"#;
        let said = read(by_place, 0o600).expect_err("a list").to_string();
        assert!(said.contains("expected an object"), "{said}");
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
        ] {
            let text = GOOD.replacen(from, to, 1);
            assert_ne!(text, GOOD);
            assert!(read(&text, 0o600).is_err(), "{text}");
        }
        assert!(read(&format!("{GOOD}{}", " ".repeat(70_000)), 0o600).is_err());
    }
}
