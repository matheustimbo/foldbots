//! `foldbots-node CONFIG`: the node service (the `service` crate) with T3 Code as its engine.
//!
//! The configuration's `engine` section names the T3 Code server and profile:
//!
//! ```json
//! "engine": {
//!   "endpoint": "http://127.0.0.1:3773",
//!   "session": "/home/owner/.config/foldbots/t3-session",
//!   "cli": "/usr/local/bin/t3",
//!   "base_dir": "/home/owner/.t3",
//!   "model": "claude-opus-5-5"
//! }
//! ```
//!
//! `session` is the path of a file that holds a session token, read as the exit reads a
//! credential: a regular file of this user, not a link, closed to group and others. The session
//! needs `orchestration:read`, `orchestration:operate`, `settings:write` and `providers:manage`.
//! Every bot's threads run on its own instance ([`t3_adapter::engine::instance_for`]) with
//! `model`.

use std::collections::HashMap;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use broker::BotId;
use serde::Deserialize;
use t3_adapter::cli::T3Cli;
use t3_adapter::command::ModelSelection;
use t3_adapter::engine::instance_for;
use t3_adapter::secret::SessionToken;
use t3_adapter::{Endpoint, T3Client, T3Engine};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Section {
    endpoint: String,
    session: PathBuf,
    cli: PathBuf,
    base_dir: PathBuf,
    model: String,
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let (Some(config), None) = (args.next(), args.next()) else {
        eprintln!("usage: foldbots-node CONFIG");
        return ExitCode::from(2);
    };
    service::run(Path::new(&config), engine)
}

async fn engine(section: serde_json::Value, bots: Vec<BotId>) -> Result<T3Engine, String> {
    let section: Section =
        serde_json::from_value(section).map_err(|e| format!("the engine section: {e}"))?;
    for path in [&section.session, &section.cli, &section.base_dir] {
        if !path.is_absolute() {
            return Err(format!("{} is not an absolute path", path.display()));
        }
    }
    let endpoint = Endpoint::parse(&section.endpoint).map_err(|e| e.to_string())?;
    let token = session(&section.session)?;
    let client = T3Client::connect(&endpoint, &token)
        .await
        .map_err(|e| format!("cannot connect to {}: {e}", section.endpoint))?;
    let runs_as = bots
        .into_iter()
        .map(|bot| {
            let selection = ModelSelection {
                instance_id: instance_for(&bot),
                model: section.model.clone(),
            };
            (bot, selection)
        })
        .collect::<HashMap<_, _>>();
    let cli = T3Cli::new(section.cli, section.base_dir);
    Ok(T3Engine::new(client, cli, runs_as))
}

/// The session token in `path`, read without following a link and only from a private file.
fn session(path: &Path) -> Result<SessionToken, String> {
    let fail = |what: &str| format!("the session file {}: {what}", path.display());
    let flags = no_follow();
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(path)
        .map_err(|e| fail(&e.to_string()))?;
    let meta = file.metadata().map_err(|e| fail(&e.to_string()))?;
    if !meta.is_file()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o077 != 0
    {
        return Err(fail("must be a regular file of this user's, mode 0600"));
    }
    let mut text = String::new();
    file.take(64 * 1024)
        .read_to_string(&mut text)
        .map_err(|e| fail(&e.to_string()))?;
    Ok(SessionToken::new(text.trim()))
}

/// Opens without following a link, waiting on a FIFO or taking a terminal.
fn no_follow() -> i32 {
    use rustix::fs::OFlags;
    (OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY).bits() as i32
}
