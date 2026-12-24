//! What the node keeps of each bot from the app, in the `home` of the configuration's `app`
//! section:
//!
//! ```text
//! node/bots/<id>.json                      the bot's record
//! bots/<id>/g<generation>/{private,state,exit}   its own places
//! ```
//!
//! A record is written whole to a new file, flushed, and renamed. It is there before anything else
//! of its bot is, and goes after everything else of it: so whatever a kill leaves, of a bot's
//! places or of its registration, has a record that names it, or a record's own unfinished file,
//! which the next start removes. A power cut keeps that order too: the places are gone from the disk
//! before the record goes. Places with no record all the same are told at the start, and no new bot
//! comes up on them.

use std::collections::BTreeMap;
use std::fs::{DirBuilder, File};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use broker::GitMode;
use launch::settings::Private;
use serde::{Deserialize, Serialize};

use crate::bot;
use crate::config::{App, MAX_GENERATION, check_app_id, private_folder, read_private};
use crate::folders::small_file;

const FORMAT: u64 = 1;

/// The most bytes of a record whose folders are looked for though it is not read.
const RECORD_MAX: u64 = 64 * 1024;

pub use node_protocol::Publishes;

/// What the policy says of a bot with this rule.
pub(crate) fn mode(publishes: Publishes) -> GitMode {
    match publishes {
        Publishes::AsksAlways => GitMode::Approve,
        Publishes::AsksToSend => GitMode::ApprovePush,
        Publishes::OnItsOwn => GitMode::OwnBranches,
    }
}

/// What confines a bot, as the owner chose it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    /// Counts the bot's folders, from 1: each has places of its own.
    pub generation: u32,
    /// Where it works.
    pub folder: String,
    /// The node made that folder, for this bot.
    pub made: bool,
    pub publishes: Publishes,
}

/// How far the last step asked of a bot is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum State {
    /// Made, and not for good yet.
    Held,
    /// For good.
    Kept,
    /// Changed from `before`, and not for good yet.
    Changing { before: Setting },
    /// Stopped, and not gone yet. Once `forgetting`, it cannot come back.
    Leaving { forgetting: bool },
    /// Never for good, and not gone yet: its making is taken back. `ran` when a session of it may have
    /// run ([`Records::may_have_run`]).
    Undoing { ran: bool },
}

impl State {
    /// Whether its bot runs, or would.
    pub(crate) fn stays(&self) -> bool {
        !matches!(self, State::Leaving { .. } | State::Undoing { .. })
    }

    /// Whether everything of its bot is to be removed.
    pub(crate) fn goes(&self) -> bool {
        matches!(
            self,
            State::Leaving { forgetting: true } | State::Undoing { .. }
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub(crate) format: u64,
    pub bot: String,
    pub now: Setting,
    pub state: State,
}

impl Record {
    pub(crate) fn new(bot: String, now: Setting) -> Record {
        Record {
            format: FORMAT,
            bot,
            now,
            state: State::Held,
        }
    }
}

/// The folders of `home`.
pub(crate) struct Records {
    app: App,
    records: PathBuf,
    places: PathBuf,
}

impl Records {
    /// Makes the folders of `app`'s home that are missing.
    pub(crate) fn open(app: App) -> Result<Records, String> {
        let home = app.home.path();
        let (node, places) = (home.join("node"), home.join("bots"));
        let records = node.join("bots");
        for folder in [&node, &records, &places] {
            make(folder)?;
        }
        Ok(Records {
            app,
            records,
            places,
        })
    }

    pub(crate) fn app(&self) -> &App {
        &self.app
    }

    /// Every record by its bot, or why it is none. What is there under a name no record has is
    /// listed by that name.
    pub(crate) fn all(&self) -> Result<BTreeMap<String, Result<Record, String>>, String> {
        let fail = |e: std::io::Error| format!("cannot read {}: {e}", self.records.display());
        let mut all = BTreeMap::new();
        for entry in std::fs::read_dir(&self.records).map_err(fail)? {
            let path = entry.map_err(fail)?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.ends_with(".json.new") && bot::own_file(&path) {
                bot::remove(&path)?;
                continue;
            }
            match name.strip_suffix(".json") {
                Some(bot) => all.insert(bot.to_owned(), read(&path, bot)),
                None => {
                    let what = format!("{} is no record of a bot", path.display());
                    all.insert(name.into_owned(), Err(what))
                }
            };
        }
        Ok(all)
    }

    /// Whether a session of the bot of `record` may have run, and so written in the folder it works in.
    /// The launcher makes the bot's git directory before the first one, and only a removal takes it.
    pub(crate) fn may_have_run(&self, record: &Record) -> bool {
        match record.state {
            State::Undoing { ran: true } => true,
            // A session may also have begun after `ran` was written.
            State::Held | State::Undoing { ran: false } => {
                let own = self.app.own(&record.bot, record.now.generation);
                let git = Private::at(&own.join("private")).git();
                !matches!(std::fs::symlink_metadata(git),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound)
            }
            _ => true,
        }
    }

    pub(crate) fn write(&self, record: &Record) -> Result<(), String> {
        let text = serde_json::to_vec_pretty(record).map_err(|e| e.to_string())?;
        let name = format!("{}.json", record.bot);
        bot::write(&self.records, &name, &text, 0o600, &self.app.steps)?;
        flush(&self.records)
    }

    /// The folders that the record of `bot` names, though the node does not read it: a bot may have
    /// worked in them, so no new one gets them. Whoever wrote the record, this only forbids. None of a
    /// text that is no JSON at all.
    pub(crate) fn names(&self, bot: &str) -> Vec<PathBuf> {
        let text = small_file(rustix::fs::CWD, self.path(bot), RECORD_MAX).unwrap_or_default();
        let record: serde_json::Value = serde_json::from_slice(&text).unwrap_or_default();
        let folders = ["/now/folder", "/state/changing/before/folder"];
        let folders = folders.iter().filter_map(|at| record.pointer(at)?.as_str());
        folders
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .collect()
    }

    /// The file of the record of `bot`.
    pub(crate) fn path(&self, bot: &str) -> PathBuf {
        self.records.join(format!("{bot}.json"))
    }

    pub(crate) fn remove(&self, bot: &str) -> Result<(), String> {
        bot::remove(&self.path(bot))?;
        self.app.steps.done();
        flush(&self.records)
    }

    /// Whether a new bot may be named `bot`: nothing is where its places will be. What is there is an
    /// earlier bot's, its memory too. It is refused and not emptied: nobody asked to lose it.
    pub(crate) fn free(&self, bot: &str) -> Result<(), String> {
        let at = self.places.join(bot);
        match std::fs::symlink_metadata(&at) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("cannot look at {}: {e}", at.display())),
            Ok(_) => Err(stray(&at)),
        }
    }

    /// What is among the bots' places and has no record in `known`, each told in a line.
    pub(crate) fn strays(&self, known: impl Fn(&str) -> bool) -> Result<Vec<String>, String> {
        let fail = |e: std::io::Error| format!("cannot read {}: {e}", self.places.display());
        let mut strays = Vec::new();
        for entry in std::fs::read_dir(&self.places).map_err(fail)? {
            let entry = entry.map_err(fail)?;
            if !known(&entry.file_name().to_string_lossy()) {
                strays.push(stray(&entry.path()));
            }
        }
        strays.sort();
        Ok(strays)
    }

    /// The places of `bot` that are missing, on the disk when this ends. The exit makes its own.
    pub(crate) fn make_places(&self, bot: &str, generation: u32) -> Result<(), String> {
        let (all, own) = (self.places.join(bot), self.app.own(bot, generation));
        for (holder, name) in [
            (&self.places, bot.to_owned()),
            (&all, format!("g{generation}")),
            (&own, "private".into()),
            (&own, "state".into()),
        ] {
            make(&holder.join(name))?;
            flush(holder)?;
            self.app.steps.done();
        }
        Ok(())
    }

    /// What removes the places of `bot`, whatever it left in them. They are gone from the disk when it
    /// ends, so a power cut later does not bring them back without their record. How long it takes is
    /// up to what the bot left there, so it needs nothing of the node.
    pub(crate) fn removal(
        &self,
        bot: &str,
    ) -> impl FnOnce() -> Result<(), String> + Send + 'static {
        let (places, steps) = (self.places.clone(), self.app.steps.clone());
        let at = places.join(bot);
        move || match launch::asks::remove_tree(&at) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("cannot remove {}: {e}", at.display()))
            }
            _ => {
                steps.done();
                flush(&places)
            }
        }
    }
}

/// Waits until what was made or removed in `folder` is on the disk.
fn flush(folder: &Path) -> Result<(), String> {
    File::open(folder)
        .and_then(|folder| folder.sync_all())
        .map_err(|e| format!("cannot write {}: {e}", folder.display()))
}

/// What is said of `at`, among the bots' places, when no record names its bot.
fn stray(at: &Path) -> String {
    format!(
        "{} is there, and no record says whose: it may hold the memory of a bot that is gone. No new \
         bot gets that name while it is there. Look in it, and move or remove it",
        at.display()
    )
}

/// A folder of this user's alone at `path`, made when it is missing.
fn make(path: &Path) -> Result<(), String> {
    match DirBuilder::new().mode(0o700).create(path) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
            Err(format!("cannot make {}: {e}", path.display()))
        }
        _ => private_folder("the node's folder", path).map_err(|e| e.0),
    }
}

/// The record of `bot` at `path`. What is wrong with its text is told by its place alone.
fn read(path: &Path, bot: &str) -> Result<Record, String> {
    let text = read_private("its record", path).map_err(|e| e.0)?;
    let fail = |what: String| format!("its record {}: {what}", path.display());
    let record: Record = serde_json::from_slice(&text).map_err(|e| {
        fail(format!(
            "it is not one this node reads, at line {} column {}",
            e.line(),
            e.column()
        ))
    })?;
    if record.format != FORMAT {
        return Err(fail(format!(
            "it has format {}; this node reads format {FORMAT}",
            record.format
        )));
    }
    check_app_id(bot).map_err(fail)?;
    if record.bot != bot {
        return Err(fail("it is of another bot than its name says".into()));
    }
    let before = match &record.state {
        State::Changing { before } => Some(before),
        _ => None,
    };
    for setting in [Some(&record.now), before].into_iter().flatten() {
        if !(1..=MAX_GENERATION).contains(&setting.generation) {
            return Err(fail(format!("its generation is not 1 to {MAX_GENERATION}")));
        }
    }
    Ok(record)
}
