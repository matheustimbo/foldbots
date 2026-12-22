//! One bot's parts, put together in an order that never leaves it half confined: the launcher
//! settings and the exit, then the settings checked as the launcher checks them, then the program
//! the engine runs, and last the engine's registration. A step that fails undoes the ones before it
//! that would let the engine start the bot.

use std::fs::{DirBuilder, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use broker::{ProviderStart, Provision, ToolServerChannel};
use launch::owner::Waiting;
use node::{
    Credential, Exit, ExitConfig, Limits, ModelPolicy, SOCKET_NAME, ToolsEndpoint, Upstream,
    UpstreamAuth,
};
use serde_json::{Map, Value, json};

use crate::config::{BotConfig, Config, Launch, ProviderKind};

/// The loopback port the jail's entry listens on inside every bot's jail. Each jail has its own
/// network namespace, so one fixed port serves them all.
pub const PROVIDER_PORT: u16 = 9480;

/// The variables the service gives the provider itself. Never the owner's to set.
pub const SERVICE_VARIABLES: [&str; 4] = [
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_API_KEY",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
    "PATH",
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

/// A bot that runs: its exit is open and the engine starts its provider through the launcher.
pub struct Running {
    pub id: node::BotId,
    pub exit: Exit,
}

/// The program the engine runs for `id`, in this node's `run`.
pub fn program(run: &Path, id: &str) -> PathBuf {
    run.join(id).join(PROGRAM)
}

/// Every [`ExitConfig`] the service makes is made here.
pub fn exit_config(
    bot: &BotConfig,
    config: &Config,
    credential: Credential,
) -> Result<ExitConfig, String> {
    let mut upstream = Upstream::new(
        &config.upstream.origin,
        UpstreamAuth::HostCredential(credential),
    )
    .map_err(|e| format!("the upstream: {e}"))?;
    if let Some(root) = &config.upstream.extra_root {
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

/// The credential, read once for every bot of one start.
pub fn credential(config: &Config) -> Result<Credential, String> {
    Credential::from_file(
        config.upstream.credential.path(),
        config.upstream.kind.into(),
    )
    .map_err(|e| format!("the credential: {e}"))
}

/// Starts one bot in `folder`, its own in `run` ([`folder`]), or says why it does not run. The
/// caller clears what a failure leaves ([`clear`]).
pub async fn start<T: ToolsEndpoint, E: Provision>(
    bot: &BotConfig,
    folder: &Path,
    config: &Config,
    credential: Credential,
    tools: T,
    engine: &E,
) -> Result<Running, String> {
    let program = folder.join(PROGRAM);
    // A program left by an earlier run goes first: until the registration below, the engine has
    // nothing of this run's to start, and nothing of an earlier one's.
    remove(&program)?;
    let settings = settings(bot, engine)?;
    let settings_path = folder.join(SETTINGS);
    write(folder, SETTINGS, settings.to_string().as_bytes(), 0o600)?;
    // The exit first: the launcher's checks resolve the socket's folder, which the exit makes.
    // Dropped on any failure below, it takes its socket with it.
    let exit = Exit::open(exit_config(bot, config, credential)?, tools)
        .map_err(|e| format!("the exit: {e}"))?;
    check(settings_path.clone()).await?;
    write(
        folder,
        PROGRAM,
        wrapper(config.launcher.path(), &settings_path).as_bytes(),
        0o700,
    )?;
    let start = ProviderStart { program };
    if engine.register(&bot.id, &start).await.is_err() {
        return Err("the engine refused to register its provider".into());
    }
    Ok(Running {
        id: bot.id.clone(),
        exit,
    })
}

/// The launcher's own checks of the settings at `path`, the jail's among them, so nothing is
/// registered that would fail at every launch. They make nothing on disk. They run the owner's
/// git, so not on the runtime's own threads, and for [`CHECK_LIMIT`] at most: past it, or once
/// this is dropped, as when a stop signal cuts the start short, that git is killed with its
/// process group.
async fn check(path: PathBuf) -> Result<(), String> {
    let waiting = Waiting::default();
    let caller = waiting.caller();
    let checks = tokio::task::spawn_blocking(move || {
        launch::run::check(&launch::settings::Settings::load(&path)?, caller)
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

/// The bot's launcher settings, or why the engine cannot run it confined.
fn settings<E: Provision>(bot: &BotConfig, engine: &E) -> Result<Value, String> {
    let ProviderKind::ClaudeCode = bot.provider;
    if let ToolServerChannel::Other(how) = engine.tool_server_channel() {
        return Err(format!(
            "the engine hands its tool servers to the provider {how}, where the launcher cannot \
             strip them: their token would reach the bot, so no bot runs confined with this \
             engine"
        ));
    }
    let servers = engine.tool_servers();
    if servers.is_empty() {
        return Err(
            "the engine names no tool server to keep from the provider: a confined provider \
             runs only where the engine says which of its servers to strip"
                .into(),
        );
    }
    Ok(written(&bot.launch, &bot.socket_dir, &servers))
}

/// The launcher settings the service writes: every field of `launch`, each from its checked
/// value, the variables the service sets, and the fields the service owns.
pub(crate) fn written(launch: &Launch, socket_dir: &Path, servers: &[String]) -> Value {
    let mut env: Vec<Value> = launch
        .env
        .iter()
        .map(|(name, value)| json!([name, value]))
        .collect();
    let path = launch::tools::DEFAULT_PATH.join(":");
    env.extend([
        json!([
            "ANTHROPIC_BASE_URL",
            format!("http://127.0.0.1:{PROVIDER_PORT}")
        ]),
        json!(["ANTHROPIC_API_KEY", PLACEHOLDER_KEY]),
        json!(["CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"]),
        json!(["PATH", path]),
    ]);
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
    out.insert("tools".into(), Value::Object(tools));
    out.insert("socket".into(), json!(socket_dir.join(SOCKET_NAME)));
    out.insert("port".into(), json!(PROVIDER_PORT));
    out.insert("strip_mcp_servers".into(), json!(servers));
    Value::Object(out)
}

/// `exec`s the launcher with the settings and every argument the engine gave, each quoted for
/// `/bin/sh` so none is read as anything but one argument.
fn wrapper(launcher: &Path, settings: &Path) -> String {
    let quote = |path: &Path| format!("'{}'", path.display().to_string().replace('\'', r"'\''"));
    format!(
        "#!/bin/sh\nexec {} run {} -- \"$@\"\n",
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
fn own_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| {
        meta.file_type().is_file()
            && meta.nlink() == 1
            && meta.uid() == rustix::process::geteuid().as_raw()
    })
}

/// Writes `name` in `folder` whole, under a new name first, then in its place.
fn write(folder: &Path, name: &str, bytes: &[u8], mode: u32) -> Result<(), String> {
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
    std::fs::rename(&new, folder.join(name)).map_err(fail)
}

fn remove(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("cannot remove {}: {e}", path.display())),
    }
}
