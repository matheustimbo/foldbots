//! The node's configuration: one JSON file the owner writes, read once at start.
//!
//! ```json
//! {
//!   "format": 1,
//!   "run": "/home/owner/.local/state/foldbots/run",
//!   "launcher": "/usr/local/bin/foldbots-launch",
//!   "policy": "/home/owner/.config/foldbots/policy.json",
//!   "upstream": {
//!     "origin": "https://api.anthropic.com",
//!     "credential": "/home/owner/.config/foldbots/model-key",
//!     "kind": "x-api-key"
//!   },
//!   "bots": [
//!     {
//!       "id": "green",
//!       "provider": "claude-code",
//!       "socket_dir": "/home/owner/.local/state/foldbots/exits/green",
//!       "launch": { "project": "...", "private": "...", "state": "...", "...": "..." }
//!     }
//!   ],
//!   "engine": { }
//! }
//! ```
//!
//! - `run` is the service's own folder: per bot, the launcher settings it writes and the program
//!   the engine runs in place of the provider. Mode `0700`, this user's, apart from every place of
//!   every bot.
//! - `launch` is a bot's launcher settings ([`launch::settings::Settings`]) less the fields the
//!   service owns: `socket`, `port` and `strip_mcp_servers`.
//! - `engine` is the engine's own section, which the engine reads with its own rules.
//!
//! The file holds no credential, only the path of one. It is read like the launcher reads its
//! settings, and stricter: a regular file of this user, not a link, closed to group and others,
//! at most [`MAX_CONFIG_FILE`] bytes, every field known, every path absolute.
//!
//! What fails here falls in two kinds. A file that cannot be read or parsed, or two bots that
//! share a place, refuse the whole file ([`ConfigError`]): which bot is right is the owner's to
//! say. A bot whose own places cannot be resolved, or whose provider is not supported confined,
//! is refused alone ([`Refusal`]) and the others run.

use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use node::{BotId, CredentialKind};
use rustix::fs::OFlags;
use serde::Deserialize;
use serde_json::{Map, Value};

/// The one format this service reads.
pub const CONFIG_FORMAT: u64 = 1;

/// A configuration file over this many bytes is not read.
pub const MAX_CONFIG_FILE: u64 = 1 << 20;

/// The most bytes a bot's id may have. It names the bot's folder in `run` and its git namespace,
/// as the broker's policy does (`broker::git::MAX_BOT_NAME`).
pub const MAX_BOT_ID: usize = 32;

/// The launcher settings the service writes itself. A bot's `launch` that names one is refused.
pub const SERVICE_OWNED: [&str; 3] = ["socket", "port", "strip_mcp_servers"];

/// The provider kinds a confined bot may run, by the name the configuration gives them.
///
/// Only one: a provider that takes the engine's tool servers in a `--mcp-config` argument, which
/// the launcher strips before the provider starts. The launcher's end-to-end suite drives that
/// form with a synthetic token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    /// `claude-code`: Anthropic's command-line agent. Its MCP servers come in `--mcp-config`, its
    /// model API in `ANTHROPIC_BASE_URL`.
    ClaudeCode,
}

impl ProviderKind {
    fn parse(name: &str) -> Result<Self, String> {
        match name {
            "claude-code" => Ok(Self::ClaudeCode),
            other => Err(format!(
                "the provider kind {other:?} is not supported for a confined bot. The engine hands \
                 each provider a token for its own tool server, and that token is treated as \
                 reaching everything: only a provider that takes it in a --mcp-config argument, \
                 which the launcher strips, can run confined. One that takes it on standard \
                 input, in a file or in its environment would hand it to the bot. Supported: \
                 \"claude-code\""
            )),
        }
    }
}

/// The whole file is refused.
#[derive(Debug, PartialEq, Eq)]
pub struct ConfigError(pub String);

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

/// One bot is refused, and the others run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub bot: String,
    pub reason: String,
}

/// The node's configuration, checked.
#[derive(Debug)]
pub struct Config {
    /// The service's own folder, canonical.
    pub run: PathBuf,
    pub launcher: PathBuf,
    pub policy: PathBuf,
    pub upstream: UpstreamConfig,
    /// The bots that passed every check here, in the file's order.
    pub bots: Vec<BotConfig>,
    /// The bots refused alone.
    pub refused: Vec<Refusal>,
    pub engine: Value,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpstreamConfig {
    pub origin: String,
    /// The path of the credential, never the credential.
    pub credential: PathBuf,
    pub kind: Kind,
    /// One more root certificate the upstream's chain may end in.
    #[serde(default)]
    pub extra_root: Option<PathBuf>,
}

/// How the upstream takes the credential.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Kind {
    #[serde(rename = "x-api-key")]
    ApiKey,
    #[serde(rename = "bearer")]
    Bearer,
}

impl From<Kind> for CredentialKind {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::ApiKey => CredentialKind::ApiKey,
            Kind::Bearer => CredentialKind::Bearer,
        }
    }
}

/// One bot, as the file names it, with its places resolved.
#[derive(Clone, Debug)]
pub struct BotConfig {
    pub id: BotId,
    pub provider: ProviderKind,
    /// The exit's socket folder, canonical: its parent resolved, its own name kept.
    pub socket_dir: PathBuf,
    /// The bot's launcher settings, less the fields the service owns.
    pub launch: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: u64,
    run: PathBuf,
    launcher: PathBuf,
    policy: PathBuf,
    upstream: UpstreamConfig,
    bots: Vec<BotFile>,
    #[serde(default)]
    engine: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BotFile {
    id: String,
    provider: String,
    socket_dir: PathBuf,
    launch: Map<String, Value>,
}

/// The fields of a bot's launcher settings that say where it reaches. The launcher checks them
/// again, with the rest, when the service hands it the settings.
#[derive(Deserialize)]
struct Reach {
    project: PathBuf,
    private: PathBuf,
    state: PathBuf,
    #[serde(default)]
    read_only: Vec<PathBuf>,
}

/// What a place is to its bot, for the rule on what two bots may share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    /// The exit's socket folder.
    Socket,
    /// The launcher's folder: the bot's git directory, the mount point, the lock.
    Private,
    /// The bot's state folder, which it writes.
    State,
    /// The owner's project, which the bot writes through the filter.
    Project,
    /// A folder or file the jail shows read-only.
    ReadOnly,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Role::Socket => "socket folder",
            Role::Private => "launcher folder",
            Role::State => "state folder",
            Role::Project => "project",
            Role::ReadOnly => "read-only path",
        }
    }
}

/// What two different bots may share. Two projects may be one, so two bots can work in the same
/// project, each through its own filter; two read-only paths may meet, such as one install of the
/// provider. Every other pair is apart: neither is the other, inside it, or above it. So no bot
/// sees, writes or reaches through its jail what is another's own.
fn may_share(a: Role, b: Role) -> Share {
    match (a, b) {
        (Role::Project, Role::Project) => Share::EqualOrApart,
        (Role::ReadOnly, Role::ReadOnly) => Share::Anything,
        _ => Share::Apart,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Share {
    Apart,
    EqualOrApart,
    Anything,
}

fn nested(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// A bot that passed its own checks, with its places as they resolve.
struct Placed {
    config: BotConfig,
    places: Vec<(Role, PathBuf)>,
}

impl Config {
    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        let text = read_private(path)?;
        let file: File = serde_json::from_slice(&text)
            .map_err(|e| ConfigError(format!("{} is not valid: {e}", path.display())))?;
        if file.format != CONFIG_FORMAT {
            return Err(ConfigError(format!(
                "{} has format {}; this service reads format {CONFIG_FORMAT}",
                path.display(),
                file.format
            )));
        }
        let mut absolute = vec![
            ("run", &file.run),
            ("launcher", &file.launcher),
            ("policy", &file.policy),
            ("upstream.credential", &file.upstream.credential),
        ];
        absolute.extend(
            file.upstream
                .extra_root
                .iter()
                .map(|p| ("upstream.extra_root", p)),
        );
        absolute.extend(file.bots.iter().map(|b| ("socket_dir", &b.socket_dir)));
        for (field, path) in absolute {
            if !path.is_absolute() {
                return Err(ConfigError(format!(
                    "{field} {} is not an absolute path",
                    path.display()
                )));
            }
        }
        let run = private_folder(&file.run)?;

        let mut ids = HashSet::new();
        let mut placed = Vec::new();
        let mut refused = Vec::new();
        for bot in file.bots {
            check_id(&bot.id)?;
            if !ids.insert(bot.id.to_ascii_lowercase()) {
                return Err(ConfigError(format!(
                    "two bots are named {:?}, in this or another letter case",
                    bot.id
                )));
            }
            if let Some(field) = SERVICE_OWNED.iter().find(|f| bot.launch.contains_key(**f)) {
                return Err(ConfigError(format!(
                    "bot {}: launch names {field:?}, which the service writes itself",
                    bot.id
                )));
            }
            match place(bot) {
                Ok(bot) => placed.push(bot),
                Err(refusal) => refused.push(refusal),
            }
        }
        apart(&run, &placed)?;
        Ok(Config {
            run,
            launcher: file.launcher,
            policy: file.policy,
            upstream: file.upstream,
            bots: placed.into_iter().map(|p| p.config).collect(),
            refused,
            engine: file.engine,
        })
    }
}

/// The file's bytes, if it is a regular file of this user, not a link, closed to group and
/// others, and within [`MAX_CONFIG_FILE`].
fn read_private(path: &Path) -> Result<Vec<u8>, ConfigError> {
    let fail = |what: String| ConfigError(format!("the configuration {}: {what}", path.display()));
    // As the exit reads a credential: no link followed, no FIFO waited on, no terminal taken.
    let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(path)
        .map_err(|e| fail(format!("cannot open it: {e}")))?;
    let meta = file
        .metadata()
        .map_err(|e| fail(format!("cannot read it: {e}")))?;
    if !meta.file_type().is_file() {
        return Err(fail("not a regular file".into()));
    }
    if meta.uid() != rustix::process::geteuid().as_raw() {
        return Err(fail("belongs to another user".into()));
    }
    if meta.mode() & 0o077 != 0 {
        return Err(fail(
            "group or others have access to it; make it private (mode 0600)".into(),
        ));
    }
    let mut text = Vec::new();
    file.take(MAX_CONFIG_FILE + 1)
        .read_to_end(&mut text)
        .map_err(|e| fail(format!("cannot read it: {e}")))?;
    if text.len() as u64 > MAX_CONFIG_FILE {
        return Err(fail(format!("larger than {MAX_CONFIG_FILE} bytes")));
    }
    Ok(text)
}

/// The service's own folder, as it resolves: this user's, closed to group and others, and named
/// as it resolves, so no link moves it.
fn private_folder(path: &Path) -> Result<PathBuf, ConfigError> {
    let fail = |what: &str| ConfigError(format!("run {}: {what}", path.display()));
    let meta = std::fs::symlink_metadata(path).map_err(|e| fail(&e.to_string()))?;
    if !meta.is_dir() || meta.uid() != rustix::process::geteuid().as_raw() {
        return Err(fail("must be a folder this user owns"));
    }
    if meta.mode() & 0o077 != 0 {
        return Err(fail("must be private to its owner (mode 0700)"));
    }
    let canonical = path.canonicalize().map_err(|e| fail(&e.to_string()))?;
    if canonical != path {
        return Err(fail("must be named as it resolves"));
    }
    Ok(canonical)
}

/// 1 to [`MAX_BOT_ID`] ASCII letters, digits, `-` and `_`, the first a letter or a digit.
fn check_id(id: &str) -> Result<(), ConfigError> {
    let fits = (1..=MAX_BOT_ID).contains(&id.len())
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if fits {
        Ok(())
    } else {
        Err(ConfigError(format!(
            "the bot id {id:?} is not 1 to {MAX_BOT_ID} ASCII letters, digits, - and _, starting \
             with a letter or a digit"
        )))
    }
}

/// The bot's provider kind and its places, as they resolve. A bot whose places do not all
/// exist yet, or whose provider cannot run confined, is refused alone.
fn place(bot: BotFile) -> Result<Placed, Refusal> {
    let refuse = |reason: String| Refusal {
        bot: bot.id.clone(),
        reason,
    };
    let provider = ProviderKind::parse(&bot.provider).map_err(refuse)?;
    let reach: Reach = serde_json::from_value(Value::Object(bot.launch.clone()))
        .map_err(|e| refuse(format!("its launch settings are not valid: {e}")))?;
    let resolve = |path: &Path| {
        path.canonicalize()
            .map_err(|e| refuse(format!("cannot resolve {}: {e}", path.display())))
    };
    let socket_dir = {
        let (Some(parent), Some(name)) = (bot.socket_dir.parent(), bot.socket_dir.file_name())
        else {
            return Err(refuse(format!(
                "socket_dir {} does not end in a folder name",
                bot.socket_dir.display()
            )));
        };
        resolve(parent)?.join(name)
    };
    let mut places = vec![
        (Role::Socket, socket_dir.clone()),
        (Role::Private, resolve(&reach.private)?),
        (Role::State, resolve(&reach.state)?),
        (Role::Project, resolve(&reach.project)?),
    ];
    for path in &reach.read_only {
        places.push((Role::ReadOnly, resolve(path)?));
    }
    Ok(Placed {
        config: BotConfig {
            id: BotId::new(bot.id.clone()),
            provider,
            socket_dir,
            launch: bot.launch,
        },
        places,
    })
}

/// Every pair of different bots keeps apart what [`may_share`] says, and the service's own
/// folder is apart from every place of every bot.
fn apart(run: &Path, bots: &[Placed]) -> Result<(), ConfigError> {
    for bot in bots {
        for (role, path) in &bot.places {
            if nested(run, path) {
                return Err(ConfigError(format!(
                    "run {} and bot {}'s {} {} are one inside the other",
                    run.display(),
                    bot.config.id,
                    role.name(),
                    path.display()
                )));
            }
        }
    }
    for (i, a) in bots.iter().enumerate() {
        for b in &bots[i + 1..] {
            for (role_a, path_a) in &a.places {
                for (role_b, path_b) in &b.places {
                    let clash = match may_share(*role_a, *role_b) {
                        Share::Anything => false,
                        Share::EqualOrApart => path_a != path_b && nested(path_a, path_b),
                        Share::Apart => nested(path_a, path_b),
                    };
                    if clash {
                        return Err(ConfigError(format!(
                            "bots {} and {} share a place: {}'s {} {} and {}'s {} {} are the \
                             same or one inside the other",
                            a.config.id,
                            b.config.id,
                            a.config.id,
                            role_a.name(),
                            path_a.display(),
                            b.config.id,
                            role_b.name(),
                            path_b.display()
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
