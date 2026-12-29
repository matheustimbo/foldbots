//! The node service's `engine` section for T3 Code, read and checked, and the engine built from
//! it: what `foldbots-node` runs.
//!
//! ```json
//! "engine": {
//!   "endpoint": "http://127.0.0.1:3773",
//!   "session": "/home/owner/.config/foldbots/t3-session",
//!   "base_dir": "/home/owner/.t3",
//!   "model": "claude-opus-5-5"
//! }
//! ```
//!
//! `session` and `base_dir` are the owner's paths, each checked as the service checks its
//! own ([`service::config::Owner::check`]): named as it resolves, in folders only this user or
//! root can change, and apart from every place of every bot, both ways, but for one: a bot's
//! project may be a work tree T3 Code made, at `<base_dir>/worktrees/<project>/<tree>`
//! ([`WORK_TREES`], [`service::config::Owner::check_base`]). Everything else in `base_dir` is T3
//! Code's own, its database, its secrets and programs it runs among it, and no bot's. An owner who
//! moved T3 Code's work trees out of `base_dir` has them judged as any other project. `session` is a file of this user's, at most mode `0600`,
//! that holds one session token on one line. The session needs `orchestration:read`,
//! `orchestration:operate` and `providers:manage`, and should have no more. Every bot's threads run on
//! its own instance ([`crate::engine::instance_for`]) with `model`.
//!
//! This is the one session of T3 Code's that this project keeps. The central service comes to T3 Code by
//! the node's gate (`gate.rs`), which this engine opens. The file is not hidden from that service: a program of the
//! same user can read it (`gate.rs`, "What it holds against").
//!
//! `cli` was the `t3` command, which nothing runs any more. A file that still names one is read all the
//! same.

use std::collections::HashMap;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use broker::BotId;
use serde::Deserialize;
use service::config::{Owner, OwnerKind, OwnerPath, Refusal, WorkTrees};

use crate::command::ModelSelection;
use crate::engine::instance_for;
use crate::secret::SessionToken;
use crate::{Endpoint, T3Client, T3Engine};

/// Where T3 Code makes a project's work trees: `<base_dir>/worktrees/<project>/<tree>`.
pub const WORK_TREES: WorkTrees = WorkTrees {
    folder: "worktrees",
    depth: 2,
};

/// The most bytes a session file may hold.
pub const MAX_SESSION_FILE: u64 = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SectionFile {
    endpoint: String,
    session: PathBuf,
    /// Of files written before the listing went through the session.
    #[serde(default, rename = "cli")]
    _cli: Option<PathBuf>,
    base_dir: PathBuf,
    model: String,
}

/// The `engine` section, its paths checked.
pub struct Section {
    pub endpoint: Endpoint,
    pub session: OwnerPath,
    pub base_dir: OwnerPath,
    pub model: String,
    /// The bots whose project is in a work tree's place in `base_dir` and is not one.
    pub refused: Vec<Refusal>,
}

impl Section {
    /// Reads `section` and checks its paths against every bot's places.
    pub fn check(section: serde_json::Value, owner: &Owner) -> Result<Section, String> {
        let file: SectionFile =
            serde_json::from_value(section).map_err(|e| format!("the engine section: {e}"))?;
        let (base_dir, refused) =
            owner.check_base("engine.base_dir", &file.base_dir, WORK_TREES)?;
        Ok(Section {
            endpoint: Endpoint::parse(&file.endpoint).map_err(|e| e.to_string())?,
            session: owner.check("engine.session", &file.session, OwnerKind::Secret)?,
            base_dir,
            model: file.model,
            refused,
        })
    }
}

/// The engine `foldbots-node` runs: T3 Code at the section's endpoint, every bot of `bots` on
/// its own instance, with the gate for the central service in `run`, the node's own folder; and the
/// bots the section refuses.
pub async fn engine(
    section: serde_json::Value,
    bots: Vec<BotId>,
    owner: Owner,
    run: PathBuf,
) -> Result<(T3Engine, Vec<Refusal>), String> {
    let section = Section::check(section, &owner)?;
    let token = session(section.session.path())?;
    let client = T3Client::connect(&section.endpoint, &token)
        .await
        .map_err(|e| format!("cannot connect to the engine: {e}"))?;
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
    let engine = T3Engine::new(client, runs_as)
        .with_gate(&run, section.endpoint, token)
        .map_err(|e| format!("the gate for the central service: {e}"))?;
    Ok((engine, section.refused))
}

/// The session token in `path`: read without following a link, from a private regular file of
/// this user's (mode 0600 at most: no set-id, sticky or execute bit), at most
/// [`MAX_SESSION_FILE`] bytes, one line that is not empty.
pub fn session(path: &Path) -> Result<SessionToken, String> {
    use std::os::unix::fs::MetadataExt;
    let fail = |what: &str| format!("the session file {}: {what}", path.display());
    let flags =
        rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::NOCTTY;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(path)
        .map_err(|e| fail(&e.to_string()))?;
    let meta = file.metadata().map_err(|e| fail(&e.to_string()))?;
    if !meta.is_file()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o7177 != 0
    {
        return Err(fail(
            "must be a regular file of this user's, mode 0600, with no set-id, sticky or execute bit",
        ));
    }
    let mut text = String::new();
    file.take(MAX_SESSION_FILE + 1)
        .read_to_string(&mut text)
        .map_err(|e| fail(&e.to_string()))?;
    if text.len() as u64 > MAX_SESSION_FILE {
        return Err(fail(&format!("larger than {MAX_SESSION_FILE} bytes")));
    }
    let token = text.strip_suffix('\n').unwrap_or(&text);
    if token.trim().is_empty() || token.contains(['\n', '\r']) {
        return Err(fail("must hold one token on one line"));
    }
    Ok(SessionToken::new(token.trim()))
}
