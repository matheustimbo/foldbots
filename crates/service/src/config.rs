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
//!       "launch": { "project": "...", "private": "...", "state": "...", "tools": {}, "...": "..." }
//!     }
//!   ],
//!   "engine": { }
//! }
//! ```
//!
//! - `run` is the service's own folder: per bot, the launcher settings it writes and the program
//!   the engine runs in place of the provider. Mode `0700`, this user's.
//! - `launch` is a bot's launcher settings ([`launch::settings::Settings`]) less the fields the
//!   service owns: `socket`, `port` and `strip_mcp_servers`.
//! - `engine` is the engine's own section, which the engine reads with its own rules, its paths
//!   through [`Owner::check`].
//!
//! The file holds no credential, only the path of one. It is read like the launcher reads its
//! settings, and stricter: a regular file of this user, not a link, closed to group and others,
//! at most [`MAX_CONFIG_FILE`] bytes, every field known, every path absolute.
//!
//! # Two kinds of path
//!
//! Every path the service names on the host is the owner's or a bot's.
//!
//! - **A bot's places**: its socket folder, launcher folder, state, project and read-only paths.
//!   Each is named as it resolves, with no link in any part. Two bots share none of them, a read-
//!   only path with another read-only path aside; within one bot they are apart from each other,
//!   again but for two read-only paths, which may meet (one install of the provider and a folder
//!   of it). Two bots never share a project: a shared work tree lets one bot plant scripts, hooks
//!   and settings the other runs in its own jail, with its own identity. Each bot works on its own
//!   checkout.
//! - **The owner's paths** ([`OwnerPath`], made only by [`Owner::check`]): `run`, `launcher`,
//!   `policy`, the credential, `upstream.extra_root`, this file, every bot's `launch.tools`, and
//!   the paths of the engine's section. Each is named as it resolves; it and every folder above
//!   it belong to this user or root and are closed to others' writes, as the launcher judges its
//!   own tools ([`launch::tools::trusted`]); a file of this user's has one name; and it is apart
//!   from every place of every bot, both ways.
//!
//! "Apart" is judged on disk, never by comparing path strings alone: by the device and inode of
//! each folder above a path, and by `mountinfo`, which sees the folder a bind mount shows and the
//! mounts below each path ([`launch::mounts`]).
//!
//! What fails here falls in two kinds. A file that cannot be read or parsed, an owner's path every
//! bot shares that fails its check, or two bots that share a place, refuse the whole file
//! ([`ConfigError`]): which bot is right is the owner's to say. A bot whose own places cannot be
//! resolved or are not apart from each other, whose tools fail their check, or whose provider is
//! not supported confined, is refused alone ([`Refusal`]) and the others run.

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

/// What an owner's path must be, besides what every owner's path is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerKind {
    /// A program run outside every jail.
    Program,
    /// A folder.
    Folder,
    /// A regular file of this user's that others may read and never write: at most mode `0644`.
    File,
    /// A regular file of this user's closed to everyone else: at most mode `0600`.
    Secret,
}

/// A path of the owner's, checked. [`Owner::check`] is the only way to make one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnerPath(PathBuf);

impl OwnerPath {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for OwnerPath {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

/// Every place of every bot in the file, against which an owner's path is checked.
#[derive(Clone, Debug)]
pub struct Owner {
    places: Vec<Place>,
}

#[derive(Clone, Debug)]
struct Place {
    bot: String,
    role: Role,
    path: PathBuf,
}

impl Owner {
    /// `path` as an owner's path of `kind`, or why not. `field` names it in the answer.
    pub fn check(&self, field: &str, path: &Path, kind: OwnerKind) -> Result<OwnerPath, String> {
        let fail = |what: String| format!("{field} {}: {what}", path.display());
        if !path.is_absolute() {
            return Err(fail("is not an absolute path".into()));
        }
        let places: Vec<PathBuf> = self.places.iter().map(|p| p.path.clone()).collect();
        launch::tools::trusted(field, path, &places).map_err(|e| fail(e.0))?;
        let meta = std::fs::metadata(path).map_err(|e| fail(e.to_string()))?;
        let mine = meta.uid() == rustix::process::geteuid().as_raw();
        let wrong = match kind {
            OwnerKind::Program => (!meta.is_file()).then_some("must be a regular file"),
            OwnerKind::Folder => (!meta.is_dir()).then_some("must be a folder"),
            OwnerKind::File => (!meta.is_file() || !mine || meta.mode() & 0o7133 != 0)
                .then_some("must be a regular file of this user's, at most mode 0644"),
            OwnerKind::Secret => (!meta.is_file() || !mine || meta.mode() & 0o7177 != 0)
                .then_some("must be a regular file of this user's, at most mode 0600"),
        };
        if let Some(wrong) = wrong {
            return Err(fail(wrong.into()));
        }
        let info = mountinfo().map_err(|e| fail(e.0))?;
        for place in &self.places {
            if !apart(&info, path, &place.path).map_err(fail)? {
                return Err(fail(format!(
                    "is, holds or is held by bot {}'s {} {} on disk",
                    place.bot,
                    place.role.name(),
                    place.path.display()
                )));
            }
        }
        Ok(OwnerPath(path.to_owned()))
    }
}

/// The node's configuration, checked.
#[derive(Debug)]
pub struct Config {
    /// This file.
    pub file: OwnerPath,
    /// The service's own folder.
    pub run: OwnerPath,
    pub launcher: OwnerPath,
    pub policy: OwnerPath,
    pub upstream: UpstreamConfig,
    /// The bots that passed every check here, in the file's order.
    pub bots: Vec<BotConfig>,
    /// The bots refused alone.
    pub refused: Vec<Refusal>,
    pub engine: Value,
    /// Every bot's places: the engine checks its own paths with it.
    pub owner: Owner,
}

#[derive(Clone, Debug)]
pub struct UpstreamConfig {
    pub origin: String,
    /// The path of the credential, never the credential.
    pub credential: OwnerPath,
    pub kind: Kind,
    /// One more root certificate the upstream's chain may end in.
    pub extra_root: Option<OwnerPath>,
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
    /// The exit's socket folder, named as it resolves.
    pub socket_dir: PathBuf,
    /// The bot's launcher settings, less the fields the service owns and less `tools`.
    pub launch: Map<String, Value>,
    /// The programs the launcher runs, by their name in `launch.tools`.
    pub tools: Vec<(&'static str, OwnerPath)>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: u64,
    run: PathBuf,
    launcher: PathBuf,
    policy: PathBuf,
    upstream: UpstreamFile,
    bots: Vec<BotFile>,
    #[serde(default)]
    engine: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpstreamFile {
    origin: String,
    credential: PathBuf,
    kind: Kind,
    #[serde(default)]
    extra_root: Option<PathBuf>,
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

/// `launch.tools`, as the launcher reads it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolsFile {
    bwrap: PathBuf,
    gitfilter: PathBuf,
    entry: PathBuf,
    git: PathBuf,
    #[serde(default)]
    fusermount: Option<PathBuf>,
}

/// What a place is to its bot.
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

/// Whether two places, of one bot or of two, must be apart: all but two read-only paths.
fn kept_apart(a: Role, b: Role) -> bool {
    !(a == Role::ReadOnly && b == Role::ReadOnly)
}

/// A bot that passed its own checks, with its places as they resolve.
struct Placed {
    id: BotId,
    provider: ProviderKind,
    socket_dir: PathBuf,
    launch: Map<String, Value>,
    tools: ToolsFile,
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
        let info = mountinfo()?;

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
            match place(&info, bot) {
                Ok(bot) => placed.push(bot),
                Err(refusal) => refused.push(refusal),
            }
        }
        apart_bots(&info, &placed)?;
        let owner = Owner {
            places: placed
                .iter()
                .flat_map(|bot| {
                    bot.places.iter().map(|(role, path)| Place {
                        bot: bot.id.to_string(),
                        role: *role,
                        path: path.clone(),
                    })
                })
                .collect(),
        };
        let shared =
            |field: &str, path: &Path, kind| owner.check(field, path, kind).map_err(ConfigError);
        let config_file = std::path::absolute(path)
            .map_err(|e| ConfigError(format!("{}: {e}", path.display())))?;
        let config_file = shared("the configuration", &config_file, OwnerKind::Secret)?;
        let run = shared("run", &file.run, OwnerKind::Folder)?;
        private_folder(run.path())?;
        let upstream = UpstreamConfig {
            origin: file.upstream.origin,
            credential: shared(
                "upstream.credential",
                &file.upstream.credential,
                OwnerKind::Secret,
            )?,
            kind: file.upstream.kind,
            extra_root: file
                .upstream
                .extra_root
                .map(|root| shared("upstream.extra_root", &root, OwnerKind::File))
                .transpose()?,
        };
        let launcher = shared("launcher", &file.launcher, OwnerKind::Program)?;
        let policy = shared("policy", &file.policy, OwnerKind::File)?;

        let mut bots = Vec::new();
        for bot in placed {
            match tools(&owner, &bot.tools) {
                Ok(tools) => bots.push(BotConfig {
                    id: bot.id,
                    provider: bot.provider,
                    socket_dir: bot.socket_dir,
                    launch: bot.launch,
                    tools,
                }),
                Err(reason) => refused.push(Refusal {
                    bot: bot.id.to_string(),
                    reason,
                }),
            }
        }
        Ok(Config {
            file: config_file,
            run,
            launcher,
            policy,
            upstream,
            bots,
            refused,
            engine: file.engine,
            owner,
        })
    }
}

/// A bot's tools, each an owner's program.
fn tools(owner: &Owner, tools: &ToolsFile) -> Result<Vec<(&'static str, OwnerPath)>, String> {
    let named = [
        ("bwrap", Some(&tools.bwrap)),
        ("gitfilter", Some(&tools.gitfilter)),
        ("entry", Some(&tools.entry)),
        ("git", Some(&tools.git)),
        ("fusermount", tools.fusermount.as_ref()),
    ];
    named
        .into_iter()
        .filter_map(|(name, path)| path.map(|path| (name, path)))
        .map(|(name, path)| {
            owner
                .check(&format!("launch.tools.{name}"), path, OwnerKind::Program)
                .map(|checked| (name, checked))
        })
        .collect()
}

fn mountinfo() -> Result<Vec<u8>, ConfigError> {
    launch::mounts::own_mountinfo().map_err(|e| ConfigError(e.0))
}

/// Whether `a` and `b` are apart on disk: neither is the other or holds it, by the device and
/// inode of each folder above each of them, by `mountinfo`'s view of where each lives, and with
/// no mount below either that shows the other.
fn apart(info: &[u8], a: &Path, b: &Path) -> Result<bool, String> {
    if within(a, b) || within(b, a) {
        return Ok(false);
    }
    let nested =
        |x: &Path, y: &Path| launch::mounts::one_inside_the_other(info, x, y).map_err(|e| e.0);
    if nested(a, b)? {
        return Ok(false);
    }
    for (holder, other) in [(a, b), (b, a)] {
        for point in launch::mounts::points_within(info, holder) {
            if nested(&point, other)? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Whether `a` or a folder above it is `b`, by device and inode.
fn within(a: &Path, b: &Path) -> bool {
    let Ok(b) = std::fs::metadata(b) else {
        return false;
    };
    a.ancestors()
        .any(|at| std::fs::metadata(at).is_ok_and(|m| (m.dev(), m.ino()) == (b.dev(), b.ino())))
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

/// The service's own folder is this user's and closed to group and others.
fn private_folder(path: &Path) -> Result<(), ConfigError> {
    let fail = |what: &str| ConfigError(format!("run {}: {what}", path.display()));
    let meta = std::fs::symlink_metadata(path).map_err(|e| fail(&e.to_string()))?;
    if !meta.is_dir() || meta.uid() != rustix::process::geteuid().as_raw() {
        return Err(fail("must be a folder this user owns"));
    }
    if meta.mode() & 0o077 != 0 {
        return Err(fail("must be private to its owner (mode 0700)"));
    }
    Ok(())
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

/// The bot's provider kind, its tools as named, and its places, each named as it resolves and
/// apart from the others. A bot whose places do not all exist yet, are named through a link,
/// meet each other, or whose provider cannot run confined, is refused alone.
fn place(info: &[u8], bot: BotFile) -> Result<Placed, Refusal> {
    let refuse = |reason: String| Refusal {
        bot: bot.id.clone(),
        reason,
    };
    let provider = ProviderKind::parse(&bot.provider).map_err(refuse)?;
    let mut launch = bot.launch.clone();
    let tools: ToolsFile = launch
        .remove("tools")
        .ok_or_else(|| refuse("its launch settings name no tools".into()))
        .and_then(|tools| {
            serde_json::from_value(tools)
                .map_err(|e| refuse(format!("its launch.tools are not valid: {e}")))
        })?;
    let reach: Reach = serde_json::from_value(Value::Object(launch.clone()))
        .map_err(|e| refuse(format!("its launch settings are not valid: {e}")))?;
    let as_resolves = |field: &str, path: &Path| {
        let real = path.canonicalize().map_err(|e| {
            refuse(format!(
                "cannot resolve its {field} {}: {e}",
                path.display()
            ))
        })?;
        if real != path {
            return Err(refuse(format!(
                "its {field} {} must be named as it resolves, {}",
                path.display(),
                real.display()
            )));
        }
        Ok(real)
    };
    let socket_dir = {
        let Some(parent) = bot
            .socket_dir
            .parent()
            .filter(|_| bot.socket_dir.file_name().is_some())
        else {
            return Err(refuse(format!(
                "socket_dir {} does not end in a folder name",
                bot.socket_dir.display()
            )));
        };
        as_resolves("socket folder's parent", parent)?;
        if std::fs::symlink_metadata(&bot.socket_dir).is_ok() {
            as_resolves("socket folder", &bot.socket_dir)?;
        }
        bot.socket_dir.clone()
    };
    let mut places = vec![
        (Role::Socket, socket_dir.clone()),
        (
            Role::Private,
            as_resolves("launcher folder", &reach.private)?,
        ),
        (Role::State, as_resolves("state folder", &reach.state)?),
        (Role::Project, as_resolves("project", &reach.project)?),
    ];
    for path in &reach.read_only {
        places.push((Role::ReadOnly, as_resolves("read-only path", path)?));
    }
    for (i, (role_a, a)) in places.iter().enumerate() {
        for (role_b, b) in &places[i + 1..] {
            if kept_apart(*role_a, *role_b) && !apart(info, a, b).map_err(refuse)? {
                return Err(refuse(format!(
                    "its {} {} and its {} {} are the same or one inside the other on disk",
                    role_a.name(),
                    a.display(),
                    role_b.name(),
                    b.display()
                )));
            }
        }
    }
    Ok(Placed {
        id: BotId::new(bot.id.clone()),
        provider,
        socket_dir,
        launch,
        tools,
        places,
    })
}

/// Every pair of different bots keeps its places apart, two read-only paths aside.
fn apart_bots(info: &[u8], bots: &[Placed]) -> Result<(), ConfigError> {
    for (i, a) in bots.iter().enumerate() {
        for b in &bots[i + 1..] {
            for (role_a, path_a) in &a.places {
                for (role_b, path_b) in &b.places {
                    if kept_apart(*role_a, *role_b)
                        && !apart(info, path_a, path_b).map_err(ConfigError)?
                    {
                        return Err(ConfigError(format!(
                            "bots {} and {} share a place: {}'s {} {} and {}'s {} {} are the \
                             same or one inside the other on disk",
                            a.id,
                            b.id,
                            a.id,
                            role_a.name(),
                            path_a.display(),
                            b.id,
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
