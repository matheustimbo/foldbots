//! One bot's parts, put together in an order that never leaves it half confined: the launcher
//! settings and the exit, then the settings checked as the launcher checks them, then the program
//! the engine runs, and last the engine's registration. A step that fails undoes the ones before it
//! that would let the engine start the bot.

use std::fs::{DirBuilder, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use broker::{ProviderStart, Provision};
use node::{
    Credential, Exit, ExitConfig, Limits, SOCKET_NAME, ToolsEndpoint, Upstream, UpstreamAuth,
};
use serde_json::{Value, json};

use crate::config::{BotConfig, Config, ProviderKind};

/// The loopback port the jail's entry listens on inside every bot's jail. Each jail has its own
/// network namespace, so one fixed port serves them all.
pub const PROVIDER_PORT: u16 = 9480;

/// The variables the service gives the provider. The owner's settings may not set them.
pub const PROVIDER_VARIABLES: [&str; 4] = [
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
];

/// What the provider sends as its key. Not a credential: the exit removes it and sets the host's.
const PLACEHOLDER_KEY: &str = "foldbots-the-exit-sets-the-key";

/// The files the service writes in a bot's folder of `run`, and their names while written.
const SETTINGS: &str = "launch.json";
const PROGRAM: &str = "provider";
const OWN_FILES: [&str; 4] = ["launch.json", "provider", "launch.json.new", "provider.new"];

/// A bot that runs: its exit is open and the engine starts its provider through the launcher.
pub struct Running {
    pub id: node::BotId,
    pub exit: Exit,
}

/// Every [`ExitConfig`] the service makes is made here.
pub fn exit_config(bot: &BotConfig, config: &Config) -> Result<ExitConfig, String> {
    let credential =
        Credential::from_file(&config.upstream.credential, config.upstream.kind.into())
            .map_err(|e| format!("the credential: {e}"))?;
    let mut upstream = Upstream::new(
        &config.upstream.origin,
        UpstreamAuth::HostCredential(credential),
    )
    .map_err(|e| format!("the upstream: {e}"))?;
    if let Some(root) = &config.upstream.extra_root {
        upstream = upstream.with_extra_root(root);
    }
    Ok(ExitConfig {
        bot: bot.id.clone(),
        dir: bot.socket_dir.clone(),
        upstream,
        limits: Limits::default(),
    })
}

/// Starts one bot, or says why it does not run. On failure nothing of it is left that the engine
/// could start.
pub async fn start<T: ToolsEndpoint, E: Provision>(
    bot: &BotConfig,
    config: &Config,
    tools: T,
    engine: &E,
) -> Result<Running, String> {
    let folder = folder(&config.run, bot.id.as_str())?;
    let program = folder.join(PROGRAM);
    // A program left by an earlier run goes first: until the registration below, the engine has
    // nothing of this run's to start.
    remove(&program)?;
    let settings = settings(bot, engine)?;
    let settings_path = folder.join(SETTINGS);
    write(&folder, SETTINGS, settings.to_string().as_bytes(), 0o600)?;
    // The exit first: the launcher's checks resolve the socket's folder, which the exit makes.
    // Dropped on any failure below, it takes its socket with it.
    let exit =
        Exit::open(exit_config(bot, config)?, tools).map_err(|e| format!("the exit: {e}"))?;
    launch::settings::Settings::load(&settings_path).map_err(|e| e.to_string())?;
    write(
        &folder,
        PROGRAM,
        wrapper(&config.launcher, &settings_path).as_bytes(),
        0o700,
    )?;
    let start = ProviderStart { program };
    if engine.register(&bot.id, &start).await.is_err() {
        let _ = remove(&start.program);
        return Err("the engine refused to register its provider".into());
    }
    Ok(Running {
        id: bot.id.clone(),
        exit,
    })
}

/// The bot's launcher settings: the owner's, with what the service owns added.
fn settings<E: Provision>(bot: &BotConfig, engine: &E) -> Result<Value, String> {
    let ProviderKind::ClaudeCode = bot.provider;
    let mut launch = bot.launch.clone();
    let mut env: Vec<Value> = match launch.remove("env") {
        None => Vec::new(),
        Some(Value::Array(env)) => env,
        Some(_) => return Err("launch.env is not a list of [name, value] pairs".into()),
    };
    for pair in &env {
        let name = pair.get(0).and_then(Value::as_str).unwrap_or_default();
        if PROVIDER_VARIABLES.contains(&name) {
            return Err(format!(
                "launch.env sets {name}, which the service sets for the provider"
            ));
        }
    }
    env.extend([
        json!([
            "ANTHROPIC_BASE_URL",
            format!("http://127.0.0.1:{PROVIDER_PORT}")
        ]),
        json!(["ANTHROPIC_API_KEY", PLACEHOLDER_KEY]),
        json!(["CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"]),
    ]);
    launch.insert("env".into(), Value::Array(env));
    launch.insert("socket".into(), json!(bot.socket_dir.join(SOCKET_NAME)));
    launch.insert("port".into(), json!(PROVIDER_PORT));
    launch.insert("strip_mcp_servers".into(), json!(engine.tool_servers()));
    Ok(Value::Object(launch))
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
/// user's, or holds anything the service does not write, which is the owner's and stays.
fn folder(run: &Path, id: &str) -> Result<PathBuf, String> {
    let folder = run.join(id);
    match DirBuilder::new().mode(0o700).create(&folder) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(format!("cannot make {}: {e}", folder.display())),
    }
    let meta = std::fs::symlink_metadata(&folder).map_err(|e| e.to_string())?;
    if !meta.is_dir()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o077 != 0
    {
        return Err(format!(
            "{} must be a folder of this user's, mode 0700",
            folder.display()
        ));
    }
    let entries = std::fs::read_dir(&folder).map_err(|e| e.to_string())?;
    for entry in entries {
        let name = entry.map_err(|e| e.to_string())?.file_name();
        if !OWN_FILES.iter().any(|own| name == *own) {
            return Err(format!(
                "{} holds {}, which the service did not make; move it away",
                folder.display(),
                name.to_string_lossy()
            ));
        }
    }
    Ok(folder)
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
