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
//!   service owns: `socket`, `port`, `mcp_servers`, `wait_seconds` and `claude_login`. The service
//!   reads every other field into a typed value and checks it ([`Launch`]); it never hands the
//!   launcher a field it did not read. Who checks each field:
//!   - `project`, `private`, `state`, `read_only`: a bot's places, here.
//!   - `home`: an owner's path with its own rule ([`OwnerKind::Home`]), here.
//!   - `tools.*`: owner's programs, here; the launcher judges them again at each start.
//!   - `env`: here, by name against [`crate::OWNER_VARIABLES`], and by the jail's own rule
//!     ([`jail::check_env`]) with a bound on each value and no line break.
//!   - `inside`, `provider`: paths inside the jail, spelled plainly here
//!     ([`jail::lexically_normal`]); the jail judges the rest.
//!   - `path`: the launcher's own rule ([`launch::tools::check_path`]), here.
//!   - `protect`: the launcher.
//!   - `label`: here, no NUL and no line break.
//!
//!   The launcher and the jail judge the settings whole twice: before the bot registers, when the
//!   service runs their checks on the file it wrote ([`launch::run::check`]), and at each start
//!   of the provider.
//! - `model_credential` says what pays for a bot's model calls. Without it, the credential of
//!   `upstream`, which the bot never sees: the exit sets it. `"claude-login-in-jail"`
//!   ([`CLAUDE_LOGIN`]) is the owner's own Claude Code login: the bot **gets its access token** and
//!   can read it, and its exit accepts that token alone. The login is the file
//!   [`claude_login::FILE`] of the folder `claude_config_dir` names, or of `<launch.home>/.claude`.
//!   Linux only. The token goes to `upstream.origin`, as every model call does, so with such a bot
//!   the origin is [`node::MODEL_API`] or a loopback address, or the file is refused.
//!
//!   **What that token opens is the owner's login, not model calls alone.** Claude Code asks for its
//!   login with several scopes, `user:mcp_servers` among them, with which it lists the connectors
//!   of the claude.ai account (read in its program, 2.1.354; no server was asked). So whoever gets
//!   a bot's token may reach, until it expires, what is connected there, such as mail, files or
//!   chat, besides spending the account's limits. This prints the names of a login's scopes and
//!   nothing else of it:
//!
//!   ```sh
//!   jq -r '.claudeAiOauth.scopes[]?' ~/.claude/.credentials.json
//!   ```
//!
//!   Such a bot is refused where the kernel would hand a crash of one of its programs, the token in
//!   it, to a crash handler: where `/proc/sys/kernel/core_pattern` starts with `@`, or starts with
//!   `|` and this service or the engine runs with a hard core limit of 0. The refusal says what to
//!   change. No other bot is held to it ([`launch::run::check`]).
//! - `upstream.credential` and `upstream.kind` go together, and may be left out when every bot uses
//!   the login.
//! - `wall`, which may be left out, is `"jail"` or `"none"` ([`Wall`]). It is for the whole node, and no
//!   entry of a bot may name it. **With `"none"` a bot is the owner's user**: nothing is kept from it. The
//!   file then has no `upstream`, for there is no exit, and a bot's entry no `model_credential`: its
//!   provider reads and renews the owner's own login, which the service never opens. `claude_config_dir`
//!   then only names the folder that provider keeps it in. `launch` has no field of the jail's
//!   ([`JAIL_ONLY`]), `launch.env` names variables of [`crate::OPEN_VARIABLES`], and
//!   `launch.provider` is a program on the host, checked as the owner's. Every rule for places stays,
//!   and says where a bot is put, not what it can reach. The socket and state folders stay empty.
//! - `engine` is the engine's own section, which the engine reads with its own rules, its paths
//!   through [`Owner::check`].
//! - `app`, which may be left out, is what bots made while the node runs are made from ([`App`]).
//!
//! The file holds no credential, only the paths of some. It is read like the launcher reads its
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
//!   `policy`, the credential, `upstream.extra_root`, this file, every bot's `launch.tools` and
//!   `launch.home`, and the paths of the engine's section (`cli`, `session`, `base_dir`). Each is
//!   named as it resolves, byte for byte; it and every folder above it belong to this user or
//!   root and are closed to others' writes, as the launcher judges its own tools
//!   ([`launch::tools::trusted`]); the folder that holds it is closed to others' writes even
//!   with the sticky bit, so no other user can rename in it or plant a name there after the
//!   check; a file of this user's has one name; none sits on, or holds, an overlay or FUSE
//!   mount; and it is apart from every place of every bot, both ways, but for a project in one of
//!   the engine's own work trees, which its base folder may hold ([`Owner::check_base`]). A home
//!   is judged by a rule
//!   of its own: never at or below a bot's place, while a bot's place may sit below it, and never
//!   on an overlay or FUSE mount, while it may hold one, as homes do. A home its group can write
//!   (mode `0775`) refuses the bot, on purpose: whoever writes there changes the owner's git.
//!
//! "Apart" is judged on disk, never by comparing path strings alone: by the device and inode of
//! each folder above a path, and by `mountinfo`, which sees the folder a bind mount shows: two
//! paths are apart when neither shows the other's subtree, and when no mount at or below one
//! shows the same subtree as a mount at or below the other ([`launch::mounts`]). A place or an
//! owner's path on an overlay, FUSE or eCryptfs mount, or holding one, is refused: such a mount shows
//! folders of another, a lower or upper folder or a program's, which neither device numbers nor
//! `mountinfo` tie back to it. The filter's mount at a bot's launcher folder is not a place: the
//! launcher makes it at each start, in its own mount namespace, after this check; the place is
//! the launcher folder, which is checked.
//!
//! What fails here falls in two kinds. The whole file is refused ([`ConfigError`]) when which bot
//! is right is the owner's to say, or when no bot can run:
//!
//! - the file cannot be read, is not private, is past its size, does not parse, has a field not
//!   known or another format, or names a path that is not absolute;
//! - a bot's id is not a plain name, or two ids differ only in letter case;
//! - a bot's `launch` names a field the service writes itself;
//! - a bot's places cannot be read or compared, or two bots share one;
//! - a place is named through a link that sits where a bot writes, one of its own places
//!   included: that bot could point it at another bot's place, and so refuse the whole file at a
//!   later start. It is refused from the first one;
//! - an owner's path every bot shares fails its check: this file, `run`, the launcher, the
//!   policy, the credential, the extra root. `run` must also be private.
//!
//! One bot is refused alone ([`Refusal`]), and the others run, when:
//!
//! - its provider cannot run confined;
//! - its launcher settings do not read, name no tools, or hold a variable, a path inside the jail,
//!   a search path or a label that fails its check;
//! - a place of its own is not named as it resolves, does not exist (its socket folder may be
//!   missing, never the folder above it), sits on or holds an overlay, FUSE or eCryptfs mount, or
//!   is not apart from its other places;
//! - its home or one of its tools fails its check as an owner's path;
//! - it uses the owner's Claude login, and that is missing, is not one, or fails its check as an
//!   owner's path, or this system keeps none in a file; or its `model_credential` is another word;
//! - one of its places is or holds a Claude login ([`crate`]'s docs say which). A folder below, such
//!   as `~/.claude/skills`, may be shown.
//!
//! The rest of a bot's refusals come at its start, each for it alone ([`crate::Node::refused`]): its
//! folder in `run`, no room for its descriptors or its memory, a registration of another's, an
//! engine that cannot run it, its exit, the launcher's own checks, and the engine's refusal to
//! register it. The engine's own paths are checked when the engine is made, and one that fails
//! stops the node. So does a bot's place in the engine's base folder, but for a project in the place
//! of one of its work trees: one that is gone or broken there refuses its bot alone
//! ([`Owner::check_base`]).
//!
//! A bot refused alone keeps its places: its provider from an earlier run may still be alive. So
//! every bot's places are read and compared before anything else of a bot is judged, and every
//! owner's path is checked against them too. A place named through a link is compared where the
//! link leads, and the link itself where it sits; one that does not exist yet where it would be. One that cannot be compared (missing
//! from `launch`, no absolute path, a link that leads nowhere) refuses the whole file. A refused
//! bot's place on an overlay, FUSE or eCryptfs mount is compared by its path and that mount alone:
//! what the mount takes from another folder is not seen.
//!
//! A bot from the app is judged by the same rules, alone and against all of this, and a fault that
//! would refuse the whole file refuses that bot: of it and the file's bot, the file's is right.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use node::{BotId, CredentialKind, Upstream, UpstreamAuth};
use rustix::fs::OFlags;
use serde::Deserialize;
use serde_json::{Map, Value};

mod app;
pub use app::{App, MAX_GENERATION, Models};
pub(crate) use app::{Claim, InReach, check_app_id};

/// The one format this service reads.
pub const CONFIG_FORMAT: u64 = 1;

/// A configuration file over this many bytes is not read.
pub const MAX_CONFIG_FILE: u64 = 1 << 20;

/// The most bytes a bot's id may have. It names the bot's folder in `run` and its git namespace,
/// as the broker's policy does (`broker::git::MAX_BOT_NAME`).
pub const MAX_BOT_ID: usize = 32;

/// The most links [`links_on`] follows, the kernel's own bound for one path.
const MAX_LINKS: usize = 40;

/// The launcher settings the service writes itself. A bot's `launch` that names one is refused.
pub const SERVICE_OWNED: [&str; 5] = [
    "socket",
    "port",
    "mcp_servers",
    "wait_seconds",
    "claude_login",
];

/// The fields of a bot's `launch` that only the jail gives a meaning to. Refused with no wall.
pub const JAIL_ONLY: [&str; 5] = ["tools", "inside", "read_only", "protect", "path"];

/// What stands between every bot of the node and the owner's computer. Only the owner's file says it.
/// Nothing makes [`Wall::None`] of [`Wall::Jail`], a jail that cannot start least of all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum Wall {
    /// Each bot in its own jail, over the `.git` filter, with its exit.
    #[default]
    #[serde(rename = "jail")]
    Jail,
    /// Nothing: each bot can do what the owner's user can ([`launch::open`]).
    #[serde(rename = "none")]
    None,
}

/// The provider kinds a confined bot may run, by the name the configuration gives them.
///
/// Only one: a provider that takes the engine's tool servers in a `--mcp-config` argument and in
/// JSON lines on its standard input, the two channels whose every form the launcher knows and
/// closes ([`launch::args`], [`launch::input`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    /// `claude-code`: Anthropic's command-line agent. Its MCP servers come in `--mcp-config` and
    /// on its standard input, its model API in `ANTHROPIC_BASE_URL`.
    ClaudeCode,
}

impl ProviderKind {
    fn parse(name: &str) -> Result<Self, String> {
        match name {
            "claude-code" => Ok(Self::ClaudeCode),
            other => Err(format!(
                "the provider kind {other:?} is not supported for a confined bot. The engine hands \
                 each provider a token for its own tool server, and that token is treated as \
                 reaching everything: only a provider whose arguments and standard input the \
                 launcher knows line by line can run confined. Any other would hand it to the \
                 bot. Supported: \"claude-code\""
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
    /// The owner's home, which the owner's git reads its settings from outside every jail: a
    /// folder, never at or below a bot's place. A bot's place may sit below it.
    Home,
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
    /// Every path that passed as the owner's, the engine's among them: a bot that comes later is
    /// judged against each. Clones share it.
    known: Arc<Mutex<Vec<Known>>>,
}

/// An owner's path that passed, as its field names it.
type Known = (String, PathBuf, OwnerKind);

#[derive(Clone, Debug)]
struct Place {
    bot: String,
    role: Role,
    path: PathBuf,
}

/// Where an engine keeps work trees in its base folder: `folder`, and below it, `depth` folders
/// down, one folder for each tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkTrees {
    pub folder: &'static str,
    pub depth: usize,
}

/// A link on the way to a place.
#[derive(Clone, Debug)]
struct Link {
    bot: String,
    role: Role,
    /// The place as the file names it.
    named: PathBuf,
    /// The link itself, in its folder as that resolves.
    at: PathBuf,
}

impl Owner {
    /// `path` as an owner's path of `kind`, or why not. `field` names it in the answer.
    pub fn check(&self, field: &str, path: &Path, kind: OwnerKind) -> Result<OwnerPath, String> {
        let checked = self.judge(field, path, kind, &self.places.iter().collect::<Vec<_>>())?;
        self.know(field, path, kind);
        Ok(checked)
    }

    fn know(&self, field: &str, path: &Path, kind: OwnerKind) {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if !known
            .iter()
            .any(|(_, p, k)| (p.as_path(), *k) == (path, kind))
        {
            known.push((field.to_owned(), path.to_owned(), kind));
        }
    }

    fn known(&self) -> Vec<Known> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.clone()
    }

    /// [`Owner::check`] against `places`.
    fn judge(
        &self,
        field: &str,
        path: &Path,
        kind: OwnerKind,
        places: &[&Place],
    ) -> Result<OwnerPath, String> {
        let fail = |what: String| format!("{field} {}: {what}", path.display());
        if !path.is_absolute() {
            return Err(fail("is not an absolute path".into()));
        }
        jail::canonical(path, "owner's path")
            .map_err(|e| fail(format!("must be named as it resolves, byte for byte: {e}")))?;
        let parent = path.parent().unwrap_or(path);
        let held = std::fs::symlink_metadata(parent).map_err(|e| fail(e.to_string()))?;
        if held.mode() & 0o022 != 0 {
            return Err(fail(format!(
                "its folder {} is one others can write or rename in, the sticky bit or not: \
                 another user could put another file in its place after this check",
                parent.display()
            )));
        }
        // A home holds bots' places by design; its own rule is below.
        let against: Vec<PathBuf> = places
            .iter()
            .filter(|_| kind != OwnerKind::Home)
            .map(|p| p.path.clone())
            .collect();
        launch::tools::trusted(field, path, &against).map_err(|e| fail(e.0))?;
        let meta = std::fs::metadata(path).map_err(|e| fail(e.to_string()))?;
        let mine = meta.uid() == rustix::process::geteuid().as_raw();
        let wrong = match kind {
            OwnerKind::Program => (!meta.is_file()).then_some("must be a regular file"),
            OwnerKind::Folder | OwnerKind::Home => (!meta.is_dir()).then_some("must be a folder"),
            OwnerKind::File => (!meta.is_file() || !mine || meta.mode() & 0o7133 != 0)
                .then_some("must be a regular file of this user's, at most mode 0644"),
            OwnerKind::Secret => (!meta.is_file() || !mine || meta.mode() & 0o7177 != 0)
                .then_some("must be a regular file of this user's, at most mode 0600"),
        };
        if let Some(wrong) = wrong {
            return Err(fail(wrong.into()));
        }
        let info = mountinfo().map_err(|e| fail(e.0))?;
        let layered = if kind == OwnerKind::Home {
            launch::mounts::layered(&info, path).map(|kind| (path.to_owned(), kind))
        } else {
            layered_at_or_below(&info, path)
        };
        if let Some((at, kind)) = layered {
            return Err(fail(format!(
                "{} is on a mount of type {kind}, whose files another folder or a program supplies",
                at.display()
            )));
        }
        for place in places {
            if !kept_from(&info, path, kind, place).map_err(fail)? {
                let how = if kind == OwnerKind::Home {
                    "is or is held by"
                } else {
                    "is, holds or is held by"
                };
                return Err(fail(format!(
                    "{how} bot {}'s {} {} on disk",
                    place.bot,
                    place.role.name(),
                    place.path.display()
                )));
            }
        }
        Ok(OwnerPath(path.to_owned()))
    }
}

impl Owner {
    /// `path` as the engine's base folder: an owner's folder, apart from every place but a bot's
    /// project that is one of the engine's own work trees there. The engine keeps its state, its
    /// secrets and programs it runs in the rest of the base, so everything else in it is refused,
    /// a name that is not there yet too. Such a project is
    ///
    /// - exactly at `<base>/<trees.folder>/`, `trees.depth` folders down, neither above nor below;
    /// - a folder of this user's whose `.git` is a file of this user's, as a linked work tree's is: a
    ///   repository of its own there is not the engine's making;
    /// - with no mount between the base and it, at it or below it, and shown by no other mount in
    ///   the base: one could show the rest of the base there.
    ///
    /// Two bots share no work tree, as they share no place.
    ///
    /// A project of another place in the base, or with such a mount, may be the engine's own files:
    /// it is an error, and the node does not start. One in a work tree's place that is not there,
    /// or not such a folder, only its own bot can use: it comes back as that bot's refusal
    /// ([`Config::refuse`]), and the others run.
    pub fn check_base(
        &self,
        field: &str,
        path: &Path,
        trees: WorkTrees,
    ) -> Result<(OwnerPath, Vec<Refusal>), String> {
        let info = mountinfo().map_err(|e| format!("{field} {}: {}", path.display(), e.0))?;
        let (inside, others): (Vec<&Place>, Vec<&Place>) =
            self.places.iter().partition(|p| p.path.starts_with(path));
        let mut refused = Vec::new();
        for place in inside {
            let broken = work_tree(&info, path, place, trees).map_err(|why| {
                format!(
                    "{field} {}: holds bot {}'s {} {}: {why}. In the engine's own folder a bot may \
                     have only a project that is one of its work trees, {}/{}{}",
                    path.display(),
                    place.bot,
                    place.role.name(),
                    place.path.display(),
                    path.display(),
                    trees.folder,
                    "/<name>".repeat(trees.depth)
                )
            })?;
            refused.extend(broken.map(|why| Refusal {
                bot: place.bot.clone(),
                reason: format!(
                    "its project {} is not a work tree of the engine's: {why}",
                    place.path.display()
                ),
            }));
        }
        let base = self.judge(field, path, OwnerKind::Folder, &others)?;
        self.know(field, path, OwnerKind::Folder);
        Ok((base, refused))
    }
}

/// Whether `place`, at or below `base`, is a project in one of the engine's work trees
/// ([`Owner::check_base`]), by a `mountinfo` text: an error when it is or may show another of the
/// engine's files, and why it is no work tree when it is in the place of one.
fn work_tree(
    info: &[u8],
    base: &Path,
    place: &Place,
    trees: WorkTrees,
) -> Result<Option<String>, String> {
    if place.role != Role::Project {
        return Err("it is not a project".into());
    }
    let path = &place.path;
    let below: Vec<Component> = path
        .strip_prefix(base)
        .map_err(|e| e.to_string())?
        .components()
        .collect();
    if below.len() != trees.depth + 1 || below[0].as_os_str() != trees.folder {
        return Err("it is another folder of the engine's".into());
    }
    // No link is on the way: the place is where the file's name led when it was read.
    if let Err(e) = std::fs::symlink_metadata(path) {
        return Ok(Some(match e.kind() {
            std::io::ErrorKind::NotFound => "it is not there".into(),
            _ => e.to_string(),
        }));
    }
    let mounts = launch::mounts::points_within(info, base);
    for point in mounts.iter().filter(|point| *point != base) {
        // On disk, a mount on the way to it holds it, as one that shows a folder above it does.
        if point.starts_with(path)
            || launch::mounts::one_inside_the_other(info, point, path).map_err(|e| e.0)?
        {
            return Err(format!(
                "a mount at {} is on the way to it, in it, or shows it",
                point.display()
            ));
        }
    }
    let me = rustix::process::geteuid().as_raw();
    let mine = |path: &Path, kind: fn(&std::fs::FileType) -> bool| {
        std::fs::symlink_metadata(path)
            .is_ok_and(|meta| meta.uid() == me && kind(&meta.file_type()))
    };
    if !mine(path, std::fs::FileType::is_dir) {
        return Ok(Some("it is not a folder of this user's".into()));
    }
    if !mine(&path.join(".git"), std::fs::FileType::is_file) {
        return Ok(Some(
            "its .git is not a file of this user's, as a linked work tree's is".into(),
        ));
    }
    Ok(None)
}

/// The policy file, checked at load, with what it was then: every later read judges the open
/// file against it ([`PolicyFile::open`]).
#[derive(Clone, Debug)]
pub struct PolicyFile {
    path: OwnerPath,
    stamp: Stamp,
}

/// What a file is, by its descriptor or its path: owner, mode, link count, type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    uid: u32,
    mode: u32,
    links: u64,
}

impl Stamp {
    fn of(meta: &std::fs::Metadata) -> Stamp {
        Stamp {
            uid: meta.uid(),
            mode: meta.mode(),
            links: meta.nlink(),
        }
    }
}

impl PolicyFile {
    /// The file at `path`, as it is now, with none of a load's checks.
    #[cfg(test)]
    pub(crate) fn unjudged(path: &Path) -> PolicyFile {
        PolicyFile {
            path: OwnerPath(path.to_owned()),
            stamp: Stamp::of(&std::fs::metadata(path).expect("a policy file")),
        }
    }

    pub fn path(&self) -> &Path {
        self.path.path()
    }

    /// The policy file, opened without following a link and judged by its descriptor: the same
    /// owner, mode, link count and file type as at load, or refused. The broker then reads that
    /// descriptor, so the file judged is the file read. A file another user planted after the
    /// owner's was removed, or one made writable to others since, is refused.
    pub fn open(&self) -> Result<std::fs::File, String> {
        let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(flags.bits() as i32)
            .open(self.path())
            .map_err(|e| format!("cannot open it: {e}"))?;
        let meta = file
            .metadata()
            .map_err(|e| format!("cannot read it: {e}"))?;
        let now = Stamp::of(&meta);
        if now != self.stamp {
            return Err(format!(
                "it is not the file checked at start: owner {} mode {:o} links {}, then owner {} \
                 mode {:o} links {}",
                now.uid, now.mode, now.links, self.stamp.uid, self.stamp.mode, self.stamp.links
            ));
        }
        Ok(file)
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
    pub policy: PolicyFile,
    pub wall: Wall,
    /// Where the exits send the model calls. `None` with no wall, and only then.
    pub upstream: Option<UpstreamConfig>,
    /// The bots that passed every check here, in the file's order.
    pub bots: Vec<BotConfig>,
    /// The bots refused alone.
    pub refused: Vec<Refusal>,
    /// Every bot whose entry has a `model_credential`, whatever it says, or a `claude_config_dir`,
    /// those refused too: such a bot may have had the owner's Claude login in an earlier run, and
    /// have written its token in a project. Empty with no wall, where every bot can read the login and no
    /// policy keeps a bot from publishing it.
    pub asks_for_login: Vec<BotId>,
    pub engine: Value,
    /// The places of every bot of the file: the engine checks its own paths with it.
    pub owner: Owner,
    /// What bots from the app are made from. Without it there are none.
    pub app: Option<App>,
    /// Every link on the way to a place of the file's bots.
    links: Vec<Link>,
    /// Every folder a Claude login may be in, by what the file says.
    login_folders: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct UpstreamConfig {
    pub origin: String,
    /// What pays for the calls of every bot with [`ModelCredential::Host`]. `None` when there is no
    /// such bot and the owner names none.
    pub credential: Option<HostCredential>,
    /// One more root certificate the upstream's chain may end in.
    pub extra_root: Option<OwnerPath>,
}

/// The credential the exits set themselves.
#[derive(Clone, Debug)]
pub struct HostCredential {
    /// The path of the credential, never the credential.
    pub path: OwnerPath,
    pub kind: Kind,
}

/// The word that gives a bot the owner's own Claude Code login.
pub const CLAUDE_LOGIN: &str = "claude-login-in-jail";

/// What pays for a bot's model calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelCredential {
    /// The upstream's credential, which the exit sets and the bot never sees.
    Host,
    /// The owner's own Claude Code login, the file at this path. The bot gets its access token.
    ClaudeLogin(OwnerPath),
    /// With no wall: the provider's own matter, in this configuration folder of its, or in its usual one.
    Providers(Option<OwnerPath>),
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

/// One bot, as the file names it, every field read and checked.
#[derive(Clone, Debug)]
pub struct BotConfig {
    pub id: BotId,
    pub provider: ProviderKind,
    /// The exit's socket folder, named as it resolves.
    pub socket_dir: PathBuf,
    pub credential: ModelCredential,
    pub launch: Launch,
}

/// A bot's launcher settings, each field read into its own type and checked: what the service
/// writes for the launcher, with the fields it owns ([`SERVICE_OWNED`]).
#[derive(Clone, Debug)]
pub struct Launch {
    pub project: PathBuf,
    pub inside: Option<PathBuf>,
    pub private: PathBuf,
    pub state: PathBuf,
    pub home: OwnerPath,
    pub read_only: Vec<PathBuf>,
    pub env: Vec<(String, String)>,
    pub provider: PathBuf,
    pub protect: Vec<String>,
    pub path: Option<Vec<PathBuf>>,
    pub label: Option<String>,
    /// The programs the launcher runs, by their name in `launch.tools` ([`TOOLS`]).
    pub tools: Vec<(&'static str, OwnerPath)>,
}

/// The most bytes the value of one variable of `launch.env` may hold.
pub const MAX_ENV_VALUE: usize = 4096;

/// The fields of `launch.tools`, as [`launch::settings::Tools`] names them.
pub const TOOLS: [&str; 5] = ["bwrap", "gitfilter", "entry", "git", "fusermount"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: u64,
    run: PathBuf,
    launcher: PathBuf,
    policy: PathBuf,
    #[serde(default)]
    wall: Wall,
    #[serde(default)]
    upstream: Option<UpstreamFile>,
    bots: Vec<BotFile>,
    #[serde(default)]
    app: Option<app::AppFile>,
    #[serde(default)]
    engine: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpstreamFile {
    origin: String,
    #[serde(default)]
    credential: Option<PathBuf>,
    #[serde(default)]
    kind: Option<Kind>,
    #[serde(default)]
    extra_root: Option<PathBuf>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BotFile {
    id: String,
    provider: String,
    socket_dir: PathBuf,
    #[serde(default)]
    model_credential: Option<String>,
    #[serde(default)]
    claude_config_dir: Option<PathBuf>,
    launch: Map<String, Value>,
}

/// `launch` as the file holds it: every field of [`launch::settings::Settings`] but those of
/// [`SERVICE_OWNED`], and no other. A test holds the two lists equal, so a field the launcher
/// gains fails it until the service reads that field too.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LaunchFile {
    project: PathBuf,
    #[serde(default)]
    inside: Option<PathBuf>,
    private: PathBuf,
    state: PathBuf,
    home: PathBuf,
    #[serde(default)]
    read_only: Vec<PathBuf>,
    #[serde(default)]
    env: Vec<Value>,
    provider: PathBuf,
    #[serde(default)]
    protect: Vec<String>,
    #[serde(default)]
    path: Option<Vec<PathBuf>>,
    #[serde(default)]
    label: Option<String>,
    /// There whenever there is a wall.
    #[serde(default)]
    tools: Option<launch::settings::Tools>,
}

/// The places a bot's `launch` names, read before and apart from the rest of it: a bot whose other
/// settings do not read still has its places compared.
#[derive(Deserialize)]
struct PlacesFile {
    project: PathBuf,
    private: PathBuf,
    state: PathBuf,
    #[serde(default)]
    read_only: Vec<PathBuf>,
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

/// A bot that passed its own checks.
struct Placed {
    id: BotId,
    provider: ProviderKind,
    socket_dir: PathBuf,
    login: Login,
    launch: LaunchFile,
    env: Vec<(String, String)>,
}

/// What a bot's entry says of what pays for its model calls, by the folder it names.
enum Login {
    /// The upstream's credential.
    Host,
    /// The access token of the login in this folder.
    Token(PathBuf),
    /// With no wall, whatever its provider finds, in this folder when it is named one.
    Providers(Option<PathBuf>),
}

impl Config {
    /// Takes a bot out of those that run, for a reason found after the file was read. A bot refused
    /// already keeps its first reason.
    pub fn refuse(&mut self, refusal: Refusal) {
        self.bots.retain(|bot| bot.id.as_str() != refusal.bot);
        if self.refused.iter().all(|r| r.bot != refusal.bot) {
            self.refused.push(refusal);
        }
    }

    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        let text = read_private("the configuration", path)?;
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
        ];
        match (file.wall, &file.upstream) {
            (Wall::Jail, None) => {
                return Err(ConfigError(format!(
                    "{} is not valid: missing field `upstream`",
                    path.display()
                )));
            }
            (Wall::None, Some(_)) => {
                return Err(ConfigError(
                    "the file names an upstream, and \"wall\": \"none\": with no wall there is no exit, \
                     and each bot's provider makes its calls itself. Take one of the two out"
                        .into(),
                ));
            }
            _ => {}
        }
        if let Some(upstream) = &file.upstream {
            let credential = upstream.credential.iter();
            absolute.extend(credential.map(|p| ("upstream.credential", p)));
            let root = upstream.extra_root.iter();
            absolute.extend(root.map(|p| ("upstream.extra_root", p)));
        }
        absolute.extend(file.bots.iter().map(|b| ("socket_dir", &b.socket_dir)));
        for (field, path) in absolute {
            if !path.is_absolute() {
                return Err(ConfigError(format!(
                    "{field} {} is not an absolute path",
                    path.display()
                )));
            }
        }
        let mould = file.app.as_ref().map(|app| &app.bot);
        if let Some(upstream) = &file.upstream {
            pays_for_all(upstream, &file.bots, mould)?;
        }
        let info = mountinfo()?;

        // Every bot's places, compared before anything else of any bot is judged: a bot refused
        // below may still have a provider of an earlier run alive in them.
        let mut ids = HashSet::new();
        let mut places = Vec::new();
        let mut links = Vec::new();
        for bot in &file.bots {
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
            let (own, through) = declared(bot)?;
            places.extend(own);
            links.extend(through);
        }
        apart_bots(&info, &places)?;
        out_of_reach(&info, &links, &places)?;
        let owner = Owner {
            places,
            known: Arc::default(),
        };
        let mut login_folders: Vec<PathBuf> = file
            .bots
            .iter()
            .flat_map(|bot| {
                let home = bot.launch.get("home").and_then(Value::as_str);
                login_folders_of(bot.claude_config_dir.as_ref(), home.map(Path::new))
            })
            .collect();
        login_folders.extend(
            mould
                .into_iter()
                .flat_map(|bot| login_folders_of(bot.claude_config_dir.as_ref(), bot.home())),
        );
        let logins = logins(&login_folders);
        let asks_for_login = file
            .bots
            .iter()
            .filter(|_| file.wall == Wall::Jail)
            .filter(|bot| bot.model_credential.is_some() || bot.claude_config_dir.is_some())
            .map(|bot| BotId::new(bot.id.clone()))
            .collect();

        let mut placed = Vec::new();
        let mut refused = Vec::new();
        for bot in file.bots {
            match place(&info, bot, file.wall) {
                Ok(bot) => placed.push(bot),
                Err(refusal) => refused.push(refusal),
            }
        }
        let shared =
            |field: &str, path: &Path, kind| owner.check(field, path, kind).map_err(ConfigError);
        let config_file = std::path::absolute(path)
            .map_err(|e| ConfigError(format!("{}: {e}", path.display())))?;
        let config_file = shared("the configuration", &config_file, OwnerKind::Secret)?;
        let run = shared("run", &file.run, OwnerKind::Folder)?;
        private_folder("run", run.path())?;
        let upstream = |file: UpstreamFile| {
            Ok(UpstreamConfig {
                origin: file.origin,
                credential: file
                    .credential
                    .zip(file.kind)
                    .map(|(path, kind)| {
                        let path = shared("upstream.credential", &path, OwnerKind::Secret)?;
                        Ok(HostCredential { path, kind })
                    })
                    .transpose()?,
                extra_root: file
                    .extra_root
                    .map(|root| shared("upstream.extra_root", &root, OwnerKind::File))
                    .transpose()?,
            })
        };
        let upstream = file.upstream.map(upstream).transpose()?;
        let launcher = shared("launcher", &file.launcher, OwnerKind::Program)?;
        let policy = shared("policy", &file.policy, OwnerKind::File)?;
        let stamp = std::fs::symlink_metadata(policy.path())
            .map(|meta| Stamp::of(&meta))
            .map_err(|e| ConfigError(format!("policy {}: {e}", policy.path().display())))?;
        let policy = PolicyFile {
            path: policy,
            stamp,
        };
        let app = file
            .app
            .map(|app| App::check(app, &owner, file.wall))
            .transpose()?;

        let mut bots = Vec::new();
        for bot in placed {
            let id = bot.id.to_string();
            let bot = shows_no_login(&info, &owner, &logins, bot);
            match bot.and_then(|bot| owners_of(&owner, bot)) {
                Ok(bot) => bots.push(bot),
                Err(reason) => refused.push(Refusal { bot: id, reason }),
            }
        }
        Ok(Config {
            file: config_file,
            run,
            launcher,
            policy,
            wall: file.wall,
            upstream,
            bots,
            refused,
            asks_for_login,
            engine: file.engine,
            owner,
            app,
            links,
            login_folders,
        })
    }
}

/// Whether `upstream` can pay for the calls of every bot that leaves them to it, and may be sent the login
/// of every other.
fn pays_for_all(
    upstream: &UpstreamFile,
    bots: &[BotFile],
    mould: Option<&app::Mould>,
) -> Result<(), ConfigError> {
    if upstream.credential.is_some() != upstream.kind.is_some() {
        return Err(ConfigError(
            "upstream names only one of credential and kind: they go together".into(),
        ));
    }
    if upstream.credential.is_none() {
        if let Some(bot) = bots.iter().find(|b| b.model_credential.is_none()) {
            return Err(ConfigError(format!(
                "upstream names no credential and kind, which pay for the model calls of bot {}: \
                 it has no model_credential of its own",
                bot.id
            )));
        }
        if mould.is_some_and(|bot| bot.model_credential.is_none()) {
            return Err(ConfigError(
                "upstream names no credential and kind, which pay for the model calls of bots from \
                 the app: app.bot has no model_credential of its own"
                    .into(),
            ));
        }
    }
    let on_login = |mode: &Option<String>| mode.as_deref() == Some(CLAUDE_LOGIN);
    let bot = bots.iter().find(|b| on_login(&b.model_credential));
    let bot = bot.map(|bot| format!("bot {}", bot.id)).or_else(|| {
        mould
            .filter(|bot| on_login(&bot.model_credential))
            .map(|_| "app.bot".into())
    });
    if let Some(bot) = bot {
        let login = UpstreamAuth::ClaudeLogin(PathBuf::new());
        Upstream::new(&upstream.origin, login).map_err(|e| {
            ConfigError(format!(
                "upstream.origin {:?}, with {bot} on \"model_credential\": {CLAUDE_LOGIN:?}: {e}",
                upstream.origin
            ))
        })?;
    }
    Ok(())
}

/// Where a bot's entry says a Claude login may be: in its `claude_config_dir` and in its home's
/// `.claude`, whatever pays for its model calls.
fn login_folders_of(named: Option<&PathBuf>, home: Option<&Path>) -> Vec<PathBuf> {
    let default = home.map(|home| home.join(".claude"));
    named.cloned().into_iter().chain(default).collect()
}

/// Every Claude login that is there now in `folders`.
fn logins(folders: &[PathBuf]) -> Vec<PathBuf> {
    folders
        .iter()
        .filter_map(|folder| leads_to(&folder.join(claude_login::FILE)).ok())
        .filter(|login| login.exists())
        .collect()
}

/// `bot`, if none of its places is one of `logins` or holds one: it would read all of it, the
/// refresh token too.
fn shows_no_login(
    info: &[u8],
    owner: &Owner,
    logins: &[PathBuf],
    bot: Placed,
) -> Result<Placed, String> {
    for place in owner.places.iter().filter(|p| p.bot == bot.id.as_str()) {
        for login in logins {
            if !not_at_or_below(info, login, &place.path)? {
                return Err(format!(
                    "its {} {} is or holds a Claude Code login, {}, which the bot could read \
                     whole. Name a folder that holds none instead: a folder below it, such as \
                     .claude/skills, may be shown",
                    place.role.name(),
                    place.path.display(),
                    login.display()
                ));
            }
        }
    }
    Ok(bot)
}

/// A bot whose places passed, with its home and its tools checked as owner's paths.
fn owners_of(owner: &Owner, bot: Placed) -> Result<BotConfig, String> {
    let file = bot.launch;
    let home = owner.check("launch.home", &file.home, OwnerKind::Home)?;
    let credential = match bot.login {
        Login::Host => ModelCredential::Host,
        Login::Providers(folder) => {
            // Here it runs on the host, with everything the owner may do.
            owner.check("launch.provider", &file.provider, OwnerKind::Program)?;
            let check =
                |folder: PathBuf| owner.check("claude_config_dir", &folder, OwnerKind::Folder);
            ModelCredential::Providers(folder.map(check).transpose()?)
        }
        Login::Token(folder) => {
            // It says what the owner can do about a login that is not there or is not one.
            let path = folder.join(claude_login::FILE);
            claude_login::read(&path).map_err(|e| e.to_string())?;
            let path = owner.check("the Claude Code login", &path, OwnerKind::Secret)?;
            ModelCredential::ClaudeLogin(path)
        }
    };
    let named = |name: &str| {
        let tools = file.tools.as_ref()?;
        match name {
            "bwrap" => Some(&tools.bwrap),
            "gitfilter" => Some(&tools.gitfilter),
            "entry" => Some(&tools.entry),
            "git" => Some(&tools.git),
            "fusermount" => tools.fusermount.as_ref(),
            _ => None,
        }
    };
    let tools = TOOLS
        .into_iter()
        .filter_map(|name| named(name).map(|path| (name, path)))
        .map(|(name, path)| {
            owner
                .check(&format!("launch.tools.{name}"), path, OwnerKind::Program)
                .map(|checked| (name, checked))
        })
        .collect::<Result<_, _>>()?;
    Ok(BotConfig {
        id: bot.id,
        provider: bot.provider,
        socket_dir: bot.socket_dir,
        credential,
        launch: Launch {
            project: file.project,
            inside: file.inside,
            private: file.private,
            state: file.state,
            home,
            read_only: file.read_only,
            env: bot.env,
            provider: file.provider,
            protect: file.protect,
            path: file.path,
            label: file.label,
            tools,
        },
    })
}

/// What pays for the calls of `bot`. The folder of a login it asks for is `claude_config_dir`, or
/// `.claude` in `home`.
fn login(bot: &BotFile, home: &Path, wall: Wall) -> Result<Login, String> {
    let named = bot.claude_config_dir.as_ref();
    if wall == Wall::None {
        return match &bot.model_credential {
            None => Ok(Login::Providers(named.cloned())),
            Some(_) => Err(
                "it names a model_credential, and this node has no wall: its provider uses the \
                 owner's own login by itself"
                    .into(),
            ),
        };
    }
    match bot.model_credential.as_deref() {
        None if named.is_some() => Err(format!(
            "it names claude_config_dir, which means nothing without \
             \"model_credential\": {CLAUDE_LOGIN:?}"
        )),
        None => Ok(Login::Host),
        Some(CLAUDE_LOGIN) => {
            claude_login::supported()?;
            let folder = named.cloned().unwrap_or_else(|| home.join(".claude"));
            if !folder.is_absolute() {
                return Err(format!(
                    "claude_config_dir {} is not an absolute path",
                    folder.display()
                ));
            }
            Ok(Login::Token(folder))
        }
        Some(other) => Err(format!(
            "its model_credential {other:?} is not known. It may be {CLAUDE_LOGIN:?}, which gives \
             the bot the access token of the owner's own Claude Code login, or be left out: then \
             the exit sets the upstream's credential, and the bot never sees it"
        )),
    }
}

fn mountinfo() -> Result<Vec<u8>, ConfigError> {
    launch::mounts::own_mountinfo().map_err(|e| ConfigError(e.0))
}

/// `path` and the mount points below it.
fn points(info: &[u8], path: &Path) -> Vec<PathBuf> {
    let mut all = vec![path.to_owned()];
    all.extend(
        launch::mounts::points_within(info, path)
            .into_iter()
            .filter(|point| point != path),
    );
    all
}

/// The first of `path` and the mounts below it that is on an overlay or FUSE mount, with its
/// filesystem type.
fn layered_at_or_below(info: &[u8], path: &Path) -> Option<(PathBuf, String)> {
    points(info, path)
        .into_iter()
        .find_map(|at| launch::mounts::layered(info, &at).map(|kind| (at, kind)))
}

/// Whether `a` and `b` are apart on disk: neither is the other or holds it, by the device and
/// inode of each folder above each of them, by `mountinfo`'s view of where each lives, and no
/// mount at or below one shows the same subtree as one at or below the other.
fn apart(info: &[u8], a: &Path, b: &Path) -> Result<bool, String> {
    if within(a, b) || within(b, a) {
        return Ok(false);
    }
    let nested =
        |x: &Path, y: &Path| launch::mounts::one_inside_the_other(info, x, y).map_err(|e| e.0);
    if nested(a, b)? {
        return Ok(false);
    }
    for x in points(info, a) {
        for y in points(info, b) {
            if (x.as_path(), y.as_path()) != (a, b) && nested(&x, &y)? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Whether `home`, a login, or a folder that holds a link, is apart from `place` in the one way it
/// must be: not the place nor below it, by device and inode, and not at or below what the place or a mount
/// below it shows.
fn not_at_or_below(info: &[u8], home: &Path, place: &Path) -> Result<bool, String> {
    if within(home, place) {
        return Ok(false);
    }
    for at in points(info, place) {
        if launch::mounts::at_or_below(info, home, &at).map_err(|e| e.0)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether `path`, an owner's of `kind`, is apart from `place` as its kind must be: a home may hold
/// a place, and nothing else of the owner's may.
fn kept_from(info: &[u8], path: &Path, kind: OwnerKind, place: &Place) -> Result<bool, String> {
    match kind {
        OwnerKind::Home => not_at_or_below(info, path, &place.path),
        _ => apart(info, path, &place.path),
    }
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
/// others, and within [`MAX_CONFIG_FILE`]. `what` names it in the answer.
pub(crate) fn read_private(what: &str, path: &Path) -> Result<Vec<u8>, ConfigError> {
    let fail = |why: String| ConfigError(format!("{what} {}: {why}", path.display()));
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

/// A folder of the service's own, `field`, is this user's and closed to everyone else: no access for
/// group and others, and no set-id or sticky bit.
pub(crate) fn private_folder(field: &str, path: &Path) -> Result<(), ConfigError> {
    let fail = |what: &str| ConfigError(format!("{field} {}: {what}", path.display()));
    let meta = std::fs::symlink_metadata(path).map_err(|e| fail(&e.to_string()))?;
    if !meta.is_dir() || meta.uid() != rustix::process::geteuid().as_raw() {
        return Err(fail("must be a folder this user owns"));
    }
    if meta.mode() & 0o7077 != 0 {
        return Err(fail(
            "must be private to its owner (mode 0700), with no set-id or sticky bit",
        ));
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

/// The owner's `launch.env`: `[name, value]` pairs of strings, each name in
/// [`crate::OWNER_VARIABLES`], or with no wall in [`crate::OPEN_VARIABLES`], and given once, each value at most [`MAX_ENV_VALUE`] bytes with no
/// NUL and no line break. The jail's own rule judges the whole ([`jail::check_env`]).
fn owner_variables(env: Vec<Value>, wall: Wall) -> Result<Vec<(String, String)>, String> {
    use crate::bot::{OPEN_VARIABLES, OWNER_VARIABLES, SERVICE_VARIABLES};
    let (allowed, services) = match wall {
        Wall::Jail => (&OWNER_VARIABLES[..], &SERVICE_VARIABLES[..]),
        Wall::None => (&OPEN_VARIABLES[..], &[][..]),
    };
    let mut pairs = Vec::new();
    for pair in env {
        let Some([name, value]) = pair.as_array().map(Vec::as_slice) else {
            return Err("launch.env holds an entry that is not a [name, value] pair".into());
        };
        let Some(name) = name.as_str() else {
            return Err(format!(
                "launch.env names a variable that is not a string: {name}"
            ));
        };
        if name.contains(['=', '\0']) {
            return Err(format!(
                "launch.env names {:?}, which holds '=' or a NUL",
                name.escape_debug().to_string()
            ));
        }
        let Some(value) = value.as_str() else {
            return Err(format!(
                "launch.env gives {name} a value that is not a string"
            ));
        };
        if services.contains(&name) {
            return Err(format!(
                "launch.env sets {name}, which the service sets for the provider"
            ));
        }
        if !allowed.contains(&name) {
            return Err(format!(
                "launch.env sets {name}, which is not among the variables a bot's provider may \
                 be given: {}",
                allowed.join(", ")
            ));
        }
        if value.len() > MAX_ENV_VALUE {
            return Err(format!(
                "launch.env gives {name} a value of {} bytes, past {MAX_ENV_VALUE}",
                value.len()
            ));
        }
        if value.contains(['\n', '\r']) {
            return Err(format!("launch.env gives {name} a value with a line break"));
        }
        pairs.push((name.to_owned(), value.to_owned()));
    }
    let as_jail: Vec<(String, std::ffi::OsString)> = pairs
        .iter()
        .map(|(name, value)| (name.clone(), value.into()))
        .collect();
    jail::check_env(&as_jail).map_err(|e| format!("launch.env: {e}"))?;
    Ok(pairs)
}

/// Every place `bot` names, where it leads on disk, whatever else is wrong with the bot, and every
/// link on the way to one. A place that cannot be compared refuses the whole file.
fn declared(bot: &BotFile) -> Result<(Vec<Place>, Vec<Link>), ConfigError> {
    let fail = |what: String| {
        ConfigError(format!(
            "bot {}: its places cannot be compared with the other bots': {what}",
            bot.id
        ))
    };
    let launch: PlacesFile = serde_json::from_value(Value::Object(bot.launch.clone()))
        .map_err(|e| fail(e.to_string()))?;
    let own = [
        (Role::Socket, &bot.socket_dir),
        (Role::Private, &launch.private),
        (Role::State, &launch.state),
        (Role::Project, &launch.project),
    ];
    let named = own
        .into_iter()
        .chain(launch.read_only.iter().map(|path| (Role::ReadOnly, path)));
    let (mut places, mut links) = (Vec::new(), Vec::new());
    for (role, path) in named {
        places.push(Place {
            bot: bot.id.clone(),
            role,
            path: leads_to(path)
                .map_err(|e| fail(format!("{} {}: {e}", role.name(), path.display())))?,
        });
        links.extend(links_on(path).into_iter().map(|at| Link {
            bot: bot.id.clone(),
            role,
            named: path.clone(),
            at,
        }));
    }
    Ok((places, links))
}

/// Every link met on the way along `path`, those behind another link too, each by the folder that
/// holds it as that resolves and its own name. For a path [`leads_to`] took: the bound on links is
/// the kernel's, which it met already.
fn links_on(path: &Path) -> Vec<PathBuf> {
    follow(path).0
}

/// The links of [`links_on`], and where `path` ends, whether that is there or not.
pub(crate) fn follow(path: &Path) -> (Vec<PathBuf>, PathBuf) {
    let parts = |path: &Path| -> Vec<OsString> {
        path.components()
            .rev()
            .filter(|part| matches!(part, Component::Normal(_) | Component::ParentDir))
            .map(|part| part.as_os_str().to_owned())
            .collect()
    };
    let mut links = Vec::new();
    let mut at = PathBuf::from("/");
    let mut ahead = parts(path);
    while let Some(part) = ahead.pop() {
        if part == ".." {
            at.pop();
            continue;
        }
        let next = at.join(part);
        match std::fs::read_link(&next) {
            Ok(to) if links.len() < MAX_LINKS => {
                if to.is_absolute() {
                    at = PathBuf::from("/");
                }
                ahead.extend(parts(&to));
                links.push(next);
            }
            _ => at = next,
        }
    }
    (links, at)
}

/// Where `path` leads on disk, every link followed. What does not exist yet is named from the
/// closest folder above it that does. A link that leads nowhere is an error, and so is `..` after
/// a name that does not exist: neither says where it would be.
fn leads_to(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err("not an absolute path".into());
    }
    let absent = |at: &Path| {
        std::fs::symlink_metadata(at).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    };
    let mut real = Err("nothing above it exists".to_owned());
    for at in path.ancestors() {
        real = at
            .canonicalize()
            .map_err(|e| e.to_string())
            .and_then(|real| {
                let rest = path.strip_prefix(at).map_err(|e| e.to_string())?;
                if rest.components().any(|c| c == Component::ParentDir) {
                    return Err("holds `..` below a folder that does not exist".into());
                }
                // Joining an empty rest would add a trailing slash.
                Ok(real.components().chain(rest.components()).collect())
            });
        if !absent(at) {
            break;
        }
    }
    real
}

/// What a bot's entry says besides its places, read and checked by itself.
struct Said {
    provider: ProviderKind,
    launch: LaunchFile,
    env: Vec<(String, String)>,
    login: Login,
}

fn settings(bot: &BotFile, wall: Wall) -> Result<Said, String> {
    let provider = ProviderKind::parse(&bot.provider)?;
    match wall {
        Wall::Jail if bot.launch.get("tools").is_none_or(Value::is_null) => {
            return Err("its launch settings name no tools".into());
        }
        Wall::Jail => {}
        Wall::None => {
            if let Some(field) = JAIL_ONLY.iter().find(|f| bot.launch.contains_key(**f)) {
                return Err(format!(
                    "its launch settings name {field:?}, which is the jail's, and this node has no wall"
                ));
            }
        }
    }
    let mut launch: LaunchFile = serde_json::from_value(Value::Object(bot.launch.clone()))
        .map_err(|e| format!("its launch settings are not valid: {e}"))?;
    let env = owner_variables(std::mem::take(&mut launch.env), wall)?;
    let login = login(bot, &launch.home, wall)?;
    for (field, path) in [("launch.inside", launch.inside.as_ref())]
        .into_iter()
        .chain([("launch.provider", Some(&launch.provider))])
    {
        if let Some(path) = path {
            jail::lexically_normal(path, "path inside the jail")
                .map_err(|e| format!("its {field}: {e}"))?;
        }
    }
    if let Some(path) = &launch.path {
        launch::tools::check_path(path).map_err(|e| format!("its launch.path: {e}"))?;
    }
    if let Some(label) = &launch.label
        && label.contains(['\0', '\n', '\r'])
    {
        return Err("its launch.label holds a NUL or a line break".into());
    }
    Ok(Said {
        provider,
        launch,
        env,
        login,
    })
}

/// The bot's provider kind, its launcher settings read, and its places, each named as it
/// resolves and apart from the others. A bot whose places do not all exist yet, are named through
/// a link or otherwise than byte for byte as they resolve, sit on an overlay or FUSE mount, meet
/// each other, whose settings do not read, or whose provider cannot run confined, is refused
/// alone.
fn place(info: &[u8], bot: BotFile, wall: Wall) -> Result<Placed, Refusal> {
    let refuse = |reason: String| Refusal {
        bot: bot.id.clone(),
        reason,
    };
    let Said {
        provider,
        launch,
        env,
        login,
    } = settings(&bot, wall).map_err(refuse)?;
    let as_resolves = |field: &str, path: &Path| {
        let real = path.canonicalize().map_err(|e| {
            refuse(format!(
                "cannot resolve its {field} {}: {e}",
                path.display()
            ))
        })?;
        if real.as_os_str() != path.as_os_str() {
            return Err(refuse(format!(
                "its {field} {} must be named as it resolves, byte for byte, {}",
                path.display(),
                real.display()
            )));
        }
        Ok(real)
    };
    let socket_dir = {
        jail::lexically_normal(&bot.socket_dir, "socket folder")
            .map_err(|e| refuse(format!("its socket_dir: {e}")))?;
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
            as_resolves("launcher folder", &launch.private)?,
        ),
        (Role::State, as_resolves("state folder", &launch.state)?),
        (Role::Project, as_resolves("project", &launch.project)?),
    ];
    for path in &launch.read_only {
        places.push((Role::ReadOnly, as_resolves("read-only path", path)?));
    }
    for (role, path) in &places {
        // A socket folder not made yet will live on its parent's own mount: what else is mounted
        // below the parent is not the bot's.
        let found = if path.exists() {
            layered_at_or_below(info, path)
        } else {
            let parent = path.parent().unwrap_or(path);
            launch::mounts::layered(info, parent).map(|kind| (parent.to_owned(), kind))
        };
        if let Some((at, kind)) = found {
            return Err(refuse(format!(
                "its {} {} is on or holds a mount of type {kind} at {}, whose files another folder \
                 or a program supplies",
                role.name(),
                path.display(),
                at.display()
            )));
        }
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
        login,
        launch,
        env,
    })
}

/// No link on the way to a place sits where a bot writes, in its own places too. What such a link
/// leads to now says nothing of the next start: the bot could point it at another bot's place, and
/// the whole file would then be refused by that bot's doing. So it is refused from the first start,
/// for a reason only the owner's file gives. A bot writes in no read-only path.
fn out_of_reach(info: &[u8], links: &[Link], places: &[Place]) -> Result<(), ConfigError> {
    for link in links {
        let holder = link.at.parent().unwrap_or(&link.at);
        for place in places.iter().filter(|p| p.role != Role::ReadOnly) {
            if !not_at_or_below(info, holder, &place.path).map_err(ConfigError)? {
                return Err(ConfigError(format!(
                    "bot {}: its {} {} is named through {}, a link in bot {}'s {} {}, which that \
                     bot could point at another place",
                    link.bot,
                    link.role.name(),
                    link.named.display(),
                    link.at.display(),
                    place.bot,
                    place.role.name(),
                    place.path.display()
                )));
            }
        }
    }
    Ok(())
}

/// Every pair of places of different bots is apart, two read-only paths aside.
fn apart_bots(info: &[u8], places: &[Place]) -> Result<(), ConfigError> {
    for (i, a) in places.iter().enumerate() {
        for b in &places[i + 1..] {
            apart_pair(info, a, b)?;
        }
    }
    Ok(())
}

fn apart_pair(info: &[u8], a: &Place, b: &Place) -> Result<(), ConfigError> {
    if a.bot != b.bot
        && kept_apart(a.role, b.role)
        && !apart(info, &a.path, &b.path).map_err(ConfigError)?
    {
        return Err(ConfigError(format!(
            "bots {} and {} share a place: {}'s {} {} and {}'s {} {} are the same or one \
             inside the other on disk",
            a.bot,
            b.bot,
            a.bot,
            a.role.name(),
            a.path.display(),
            b.bot,
            b.role.name(),
            b.path.display()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
