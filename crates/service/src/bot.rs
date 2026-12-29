//! One bot's parts, put together in an order that never leaves it half confined: the launcher
//! settings and the exit, then the settings checked as the launcher checks them, then the program
//! the engine runs, and last the engine's registration. A step that fails undoes the ones before it
//! that would let the engine start the bot.
//!
//! In a node with no wall ([`Wall::None`]) the same steps are for the launcher's `open` in place of `run`:
//! settings of that kind, no exit, and no credential in anything written here.

use std::collections::HashSet;
use std::fs::{DirBuilder, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use broker::{ProviderStart, Provision, Sight, ToolServerChannel, Workplace};
use launch::owner::Waiting;
use launch::refused::{Record, What};
use node::{
    Credential, Exit, ExitConfig, Limits, ModelPolicy, SOCKET_NAME, ToolsEndpoint, Upstream,
    UpstreamAuth,
};
use serde_json::{Map, Value, json};

use crate::config::{BotConfig, Config, Launch, ModelCredential, ProviderKind, Wall};
use crate::steps::Steps;

/// The loopback port the jail's entry listens on inside every bot's jail. Each jail has its own
/// network namespace, so one fixed port serves them all.
pub const PROVIDER_PORT: u16 = 9480;

/// The name each bot's provider knows our tool server by, its only one. The exit answers it, and
/// knows the bot by the socket, so it takes no credential.
pub const TOOL_SERVER: &str = bot_tools::SERVER;

/// The variables the service gives the provider itself, some to a bot of one
/// [`ModelCredential`] only, and the launcher's own. Never the owner's to set.
pub const SERVICE_VARIABLES: [&str; 7] = [
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_API_KEY",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
    "CLAUDE_CODE_DISABLE_AUTO_MEMORY",
    "PATH",
    claude_login::TOKEN_VARIABLE,
    "FORCE_PROMPT_CACHING_5M",
];

/// The only variables a bot's `launch.env` may name. A list of what is refused cannot be
/// complete: a provider reads variables that move its model calls (`*_BASE_URL`, proxies, the
/// cloud switches), add headers, load code (`NODE_OPTIONS`, `LD_PRELOAD`), trust another
/// certificate or read its settings from elsewhere, and new ones come with each release. So only
/// these pass, each read for the locale, the terminal, the time zone, the home folder (the real
/// provider's turn ran with one in its state) or the model's name. `ANTHROPIC_MODEL` chooses a
/// model by name in the request's body; it moves no call, which goes to `ANTHROPIC_BASE_URL`, the
/// service's, whatever it names.
pub const OWNER_VARIABLES: [&str; 15] = [
    "HOME",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_COLLATE",
    "LC_CTYPE",
    "LC_MESSAGES",
    "LC_MONETARY",
    "LC_NUMERIC",
    "LC_TIME",
    "TERM",
    "COLORTERM",
    "NO_COLOR",
    "TZ",
    "ANTHROPIC_MODEL",
];

/// The only variables `launch.env` may name in a node with no wall: what a program finds around it in the
/// owner's own terminal, less what holds a key, moves the provider's calls or loads code in it. Those the
/// provider reads from the owner's own settings, as in a terminal. `HOME` is `launch.home`.
pub const OPEN_VARIABLES: [&str; 24] = [
    "PATH",
    "USER",
    "LOGNAME",
    "SHELL",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_COLLATE",
    "LC_CTYPE",
    "LC_MESSAGES",
    "LC_MONETARY",
    "LC_NUMERIC",
    "LC_TIME",
    "TZ",
    "TERM",
    "COLORTERM",
    "NO_COLOR",
    "XDG_RUNTIME_DIR",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
    "XDG_CACHE_HOME",
    "DBUS_SESSION_BUS_ADDRESS",
    "SSH_AUTH_SOCK",
];

/// The variable that names Claude Code's configuration folder, its login in it.
const CONFIG_DIR: &str = "CLAUDE_CONFIG_DIR";

/// What the provider sends as its key. Not a credential: the exit removes it and sets the host's.
const PLACEHOLDER_KEY: &str = "foldbots-the-exit-sets-the-key";

/// The files the service writes in a bot's folder of `run`, and their names while written.
const SETTINGS: &str = "launch.json";
const PROGRAM: &str = "provider";
const OWN_FILES: [&str; 4] = ["launch.json", "provider", "launch.json.new", "provider.new"];

/// The longest the launcher's checks of one bot may take at start. They run the owner's git four
/// times, each of which reads a few small files. Bots start one after another, so this is also the
/// most one bot delays the next.
pub const CHECK_LIMIT: Duration = Duration::from_secs(10);

/// A bot that runs: its exit is open, if the node has walls, and the engine starts its provider through the launcher.
pub struct Running {
    pub id: node::BotId,
    /// `None` in a node with no wall.
    pub exit: Option<Exit>,
    pub(crate) refused: Refused,
}

/// What the launcher refused of a bot, as it leaves it in the bot's `private` folder
/// ([`launch::refused`]), which no bot sees. The engine starts the launcher, so this is the one way
/// the service learns of it. A refusal is removed once it is told, so a later start of the service
/// does not tell it again, unless this one ended between the two: told twice is better than never.
pub(crate) struct Refused {
    folder: PathBuf,
    /// What was told and is still there: a file that is not the launcher's, or could not be
    /// removed.
    stays: HashSet<PathBuf>,
}

impl Running {
    /// How it runs, for the owner's terminal.
    pub(crate) fn how(&self) -> String {
        match &self.exit {
            Some(exit) => format!("bot {}: serving at {}", self.id, exit.socket().display()),
            None => format!("bot {}: runs with no wall", self.id),
        }
    }
}

impl Refused {
    fn of(launch: &Launch) -> Refused {
        Refused {
            folder: launch.private.join(launch::settings::REFUSED),
            stays: HashSet::new(),
        }
    }

    /// Gives `tell` what there is to tell since the last call, the oldest first: one line each, its
    /// control characters escaped. Each is still in its file while `tell` has it.
    pub(crate) fn untold(&mut self, mut tell: impl FnMut(&str)) {
        let found = launch::refused::read(&self.folder)
            .unwrap_or_else(|e| vec![(self.folder.clone(), Err(e))]);
        self.stays
            .retain(|path| found.iter().any(|(p, _)| p == path));
        for (path, record) in found {
            if self.stays.contains(&path) {
                continue;
            }
            let line = match &record {
                Ok(Record {
                    at, reason, what, ..
                }) => match what {
                    What::Run => format!(
                        "its run was ended {}: the launcher refused what the engine sent: {reason}",
                        ago(*at)
                    ),
                    What::Session => {
                        format!("a session was not started {}: {reason}", ago(*at))
                    }
                },
                Err(e) => format!("why the launcher refused a run cannot be read: {e}"),
            };
            tell(&crate::one_line(line.chars()));
            if record.is_err() || remove(&path).is_err() {
                self.stays.insert(path);
            }
        }
    }
}

/// How long ago `at` was, in milliseconds since 1970, in its largest whole unit.
fn ago(at: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    let seconds = now.saturating_sub(at) / 1000;
    match seconds {
        0..5 => "just now".into(),
        5..120 => format!("{seconds} s ago"),
        120..7200 => format!("{} min ago", seconds / 60),
        7200..172_800 => format!("{} h ago", seconds / 3600),
        _ => format!("{} days ago", seconds / 86_400),
    }
}

/// The program the engine runs for `id`, in this node's `run`.
pub fn program(run: &Path, id: &str) -> PathBuf {
    run.join(id).join(PROGRAM)
}

/// Every [`ExitConfig`] the service makes is made here. `credential` is the upstream's, which a bot
/// with a login of its own does not use. With no wall there is none to make.
pub fn exit_config(
    bot: &BotConfig,
    config: &Config,
    credential: Option<Credential>,
) -> Result<ExitConfig, String> {
    let Some(to) = &config.upstream else {
        return Err("this node has no wall, and so no exits".into());
    };
    let auth = match (&bot.credential, credential) {
        (ModelCredential::ClaudeLogin(path), _) => {
            UpstreamAuth::ClaudeLogin(path.path().to_owned())
        }
        (ModelCredential::Host, Some(credential)) => UpstreamAuth::HostCredential(credential),
        (ModelCredential::Host, None) => return Err("the upstream has no credential".into()),
        (ModelCredential::Providers(_), _) => {
            return Err(
                "its provider pays for its calls itself, which only one with no wall does".into(),
            );
        }
    };
    let mut upstream = Upstream::new(&to.origin, auth).map_err(|e| format!("the upstream: {e}"))?;
    if let Some(root) = &to.extra_root {
        upstream = upstream.with_extra_root(root.path());
    }
    Ok(ExitConfig {
        bot: bot.id.clone(),
        dir: bot.socket_dir.clone(),
        upstream,
        limits: Limits::default(),
        // The default opens no server tool. A per-bot model policy is not configurable yet.
        policy: ModelPolicy::default(),
    })
}

/// The upstream's credential, if it has one, read once for every bot of one start.
pub fn credential(config: &Config) -> Result<Option<Credential>, String> {
    let upstream = config.upstream.as_ref();
    let credential = upstream.and_then(|upstream| upstream.credential.as_ref());
    credential
        .map(|c| Credential::from_file(c.path.path(), c.kind.into()))
        .transpose()
        .map_err(|e| format!("the credential: {e}"))
}

/// Why a bot did not start.
pub struct Failed {
    pub why: String,
    /// The launcher's checks refused it, which look at the folder it works in.
    pub checked: bool,
}

impl From<String> for Failed {
    fn from(why: String) -> Failed {
        Failed {
            why,
            checked: false,
        }
    }
}

/// Starts one bot in `folder`, its own in `run` ([`folder`]), or says why it does not run. The
/// caller clears what a failure leaves ([`clear`]).
pub async fn start<T: ToolsEndpoint, E: Provision>(
    bot: &BotConfig,
    folder: &Path,
    config: &Config,
    credential: Option<Credential>,
    tools: T,
    engine: &E,
    steps: &Steps,
) -> Result<Running, Failed> {
    let program = folder.join(PROGRAM);
    // A program left by an earlier run goes first: until the registration below, the engine has
    // nothing of this run's to start, and nothing of an earlier one's.
    remove(&program)?;
    steps.done();
    let settings = settings(bot, engine, config.wall)?;
    let settings_path = folder.join(SETTINGS);
    write(
        folder,
        SETTINGS,
        settings.to_string().as_bytes(),
        0o600,
        steps,
    )?;
    // The exit first: the launcher's checks resolve the socket's folder, which the exit makes.
    // Dropped on any failure below, it takes its socket with it.
    let exit = match config.wall {
        Wall::Jail => {
            let exit = Exit::open(exit_config(bot, config, credential)?, tools)
                .map_err(|e| format!("the exit: {e}"))?;
            steps.done();
            Some(exit)
        }
        Wall::None => None,
    };
    check(settings_path.clone(), config.wall)
        .await
        .map_err(|why| Failed { why, checked: true })?;
    write(
        folder,
        PROGRAM,
        wrapper(config.launcher.path(), config.wall, &settings_path).as_bytes(),
        0o700,
        steps,
    )?;
    let start = ProviderStart { program };
    let project = &bot.launch.project;
    let place = Workplace {
        folder: project.clone(),
        sees: match config.wall {
            Wall::Jail => Sight::Folder(bot.launch.inside.as_ref().unwrap_or(project).clone()),
            Wall::None => Sight::All,
        },
    };
    let registered = engine.register(&bot.id, &start, &place);
    if registered.await.is_err() {
        return Err(Failed::from(
            "the engine refused to register its provider".to_owned(),
        ));
    }
    steps.done();
    Ok(Running {
        id: bot.id.clone(),
        exit,
        refused: Refused::of(&bot.launch),
    })
}

/// The launcher's own checks of the settings at `path`, the jail's among them, so nothing is
/// registered that would fail at every launch. They make nothing on disk. They run the owner's
/// git, so not on the runtime's own threads, and for [`CHECK_LIMIT`] at most: past it, or once
/// this is dropped, as when a stop signal cuts the start short, that git is killed with its
/// process group.
async fn check(path: PathBuf, wall: Wall) -> Result<(), String> {
    let waiting = Waiting::default();
    let caller = waiting.caller();
    let checks = tokio::task::spawn_blocking(move || match wall {
        Wall::Jail => launch::run::check(&launch::settings::Settings::load(&path)?, caller),
        Wall::None => launch::open::check(&launch::open::Settings::load(&path)?),
    });
    tokio::time::timeout(CHECK_LIMIT, checks)
        .await
        .map_err(|_| {
            format!(
                "the launcher's checks did not end within {} s: the owner's git, or a file of the \
                 project's repository, does not answer",
                CHECK_LIMIT.as_secs()
            )
        })?
        .map_err(|e| format!("the launcher's checks: {e}"))?
        .map_err(|e| e.to_string())
}

/// The bot's launcher settings, or why the engine cannot run it: with no wall too, the tool servers' token
/// would let it act as another bot, or as the owner in another conversation.
fn settings<E: Provision>(bot: &BotConfig, engine: &E, wall: Wall) -> Result<Value, String> {
    let ProviderKind::ClaudeCode = bot.provider;
    match engine.tool_server_channel() {
        // The launcher closes both whatever an engine says of them: what it says decides only
        // whether there is a third.
        ToolServerChannel::Argument | ToolServerChannel::StandardInput => {}
        ToolServerChannel::Other(how) => {
            return Err(format!(
                "the engine hands its tool servers to the provider {how}, where the launcher \
                 cannot keep them from it: their token would reach the bot, so no bot runs \
                 confined with this engine"
            ));
        }
    }
    Ok(match wall {
        Wall::Jail => written(&bot.launch, &bot.socket_dir, &bot.credential),
        Wall::None => written_open(bot),
    })
}

/// The settings the service writes for `open` ([`launch::open::Settings`]), each from its checked value. Of the
/// owner's login, the folder at most.
pub(crate) fn written_open(bot: &BotConfig) -> Value {
    let launch = &bot.launch;
    let mut env: Vec<Value> = launch
        .env
        .iter()
        .map(|(name, value)| json!([name, value]))
        .collect();
    if let ModelCredential::Providers(Some(folder)) = &bot.credential {
        env.push(json!([CONFIG_DIR, folder.path()]));
    }
    json!({
        "project": launch.project,
        "private": launch.private,
        "home": launch.home.path(),
        "env": env,
        "provider": launch.provider,
        "label": launch.label,
        "wait_seconds": launch::queue::WAIT.as_secs(),
    })
}

/// The launcher settings the service writes: every field of `launch`, each from its checked
/// value, the variables the service sets, and the fields the service owns. No credential: of a
/// Claude login, only the path of its file.
pub(crate) fn written(launch: &Launch, socket_dir: &Path, credential: &ModelCredential) -> Value {
    let mut env: Vec<Value> = launch
        .env
        .iter()
        .map(|(name, value)| json!([name, value]))
        .collect();
    let path = launch::tools::DEFAULT_PATH.join(":");
    env.push(json!([
        "ANTHROPIC_BASE_URL",
        format!("http://127.0.0.1:{PROVIDER_PORT}")
    ]));
    // The provider sends a key before a login's token when it has both.
    if let ModelCredential::Host = credential {
        env.push(json!(["ANTHROPIC_API_KEY", PLACEHOLDER_KEY]));
    }
    env.extend([
        json!(["CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"]),
        // Its memory is one for the bot, and would put into each channel what was said in another.
        json!(["CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1"]),
        json!(["PATH", path]),
    ]);
    // With a login the provider asks for a cache of an hour, by a beta the exit refuses. With this
    // it asks for the usual five minutes and sends no such beta (measured with Claude Code 2.1.354).
    if let ModelCredential::ClaudeLogin(_) = credential {
        env.push(json!(["FORCE_PROMPT_CACHING_5M", "1"]));
    }
    let tools: Map<String, Value> = launch
        .tools
        .iter()
        .map(|(name, path)| ((*name).to_owned(), json!(path.path())))
        .collect();
    let mut out = Map::new();
    out.insert("project".into(), json!(launch.project));
    if let Some(inside) = &launch.inside {
        out.insert("inside".into(), json!(inside));
    }
    out.insert("private".into(), json!(launch.private));
    out.insert("state".into(), json!(launch.state));
    out.insert("home".into(), json!(launch.home.path()));
    out.insert("read_only".into(), json!(launch.read_only));
    out.insert("env".into(), Value::Array(env));
    out.insert("provider".into(), json!(launch.provider));
    out.insert("protect".into(), json!(launch.protect));
    if let Some(path) = &launch.path {
        out.insert("path".into(), json!(path));
    }
    if let Some(label) = &launch.label {
        out.insert("label".into(), json!(label));
    }
    if let ModelCredential::ClaudeLogin(path) = credential {
        out.insert("claude_login".into(), json!(path.path()));
    }
    out.insert("tools".into(), Value::Object(tools));
    out.insert("socket".into(), json!(socket_dir.join(SOCKET_NAME)));
    out.insert("port".into(), json!(PROVIDER_PORT));
    let wait = launch::queue::WAIT.as_secs();
    out.insert("wait_seconds".into(), json!(wait));
    let tools = json!({
        "type": "http",
        "url": format!("http://127.0.0.1:{PROVIDER_PORT}{}", node::TOOLS_PATH),
    });
    out.insert("mcp_servers".into(), json!({(TOOL_SERVER): tools}));
    Value::Object(out)
}

/// `exec`s the launcher with the settings and every argument the engine gave, each quoted for
/// `/bin/sh` so none is read as anything but one argument.
fn wrapper(launcher: &Path, wall: Wall, settings: &Path) -> String {
    let command = match wall {
        Wall::Jail => "run",
        Wall::None => "open",
    };
    let quote = |path: &Path| format!("'{}'", path.display().to_string().replace('\'', r"'\''"));
    format!(
        "#!/bin/sh\nexec {} {command} {} -- \"$@\"\n",
        quote(launcher),
        quote(settings)
    )
}

/// The bot's folder in `run`: made private if missing; refused if it is not a folder of this
/// user's, or holds anything but the service's own files, each a regular file of this user's
/// with one name. What is refused is the owner's and stays as it is.
pub fn folder(run: &Path, id: &str) -> Result<PathBuf, String> {
    let folder = run.join(id);
    match DirBuilder::new().mode(0o700).create(&folder) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(format!("cannot make {}: {e}", folder.display())),
    }
    let meta = std::fs::symlink_metadata(&folder).map_err(|e| e.to_string())?;
    if !meta.is_dir()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o7077 != 0
    {
        return Err(format!(
            "{} must be a folder of this user's, mode 0700, with no set-id or sticky bit",
            folder.display()
        ));
    }
    let entries = std::fs::read_dir(&folder).map_err(|e| e.to_string())?;
    for entry in entries {
        let name = entry.map_err(|e| e.to_string())?.file_name();
        let path = folder.join(&name);
        if !OWN_FILES.iter().any(|own| name == *own) || !own_file(&path) {
            return Err(format!(
                "{} holds {}, which the service did not make; move it away",
                folder.display(),
                name.to_string_lossy()
            ));
        }
    }
    Ok(folder)
}

/// Removes the service's own files from a bot's folder in `run`: each name the service writes
/// that is a regular file of this user's with one name. Anything else stays. The folder stays.
pub fn clear(folder: &Path) -> Result<(), String> {
    for name in OWN_FILES {
        let path = folder.join(name);
        if own_file(&path) {
            remove(&path)?;
        }
    }
    Ok(())
}

/// A regular file of this user's with one name, not followed through a link.
pub(crate) fn own_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| {
        meta.file_type().is_file()
            && meta.nlink() == 1
            && meta.uid() == rustix::process::geteuid().as_raw()
    })
}

/// Writes `name` in `folder` whole, under a new name first, then in its place.
pub(crate) fn write(
    folder: &Path,
    name: &str,
    bytes: &[u8],
    mode: u32,
    steps: &Steps,
) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("cannot write {}: {e}", folder.join(name).display());
    let new = folder.join(format!("{name}.new"));
    remove(&new)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(&new)
        .map_err(fail)?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(fail)?;
    steps.done();
    std::fs::rename(&new, folder.join(name)).map_err(fail)?;
    steps.done();
    Ok(())
}

pub(crate) fn remove(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("cannot remove {}: {e}", path.display())),
    }
}
