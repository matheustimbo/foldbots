//! Bots from the app: each made, changed, stopped and forgotten while the node runs and the others
//! run on.
//!
//! Each step names its bot and its generation and is safe to repeat: one already done is answered
//! as done. A step first writes the bot's record ([`crate::records`]) and then does what the record
//! says, so a node killed in the middle finds at its next start what to finish or to take back:
//!
//! ```text
//!           make          keep           stop            forget
//!  (nothing) --> held ---------> kept ---------> leaving -------> (nothing)
//!      ^          |              |  ^               |
//!      | take back|       change |  | keep,         | take back: kept
//!      '--undoing-'              |  |               |
//!                                v  | take back
//!                              changing
//! ```
//!
//! One step at a time is open for a bot: what `keep` or `take back` has not closed refuses another
//! step. A bot is judged alone, against every place of the other bots and every path of the
//! owner's ([`Config::judge`]), and its refusal is its own.
//!
//! The steps take the node whole (`&mut self`), so one runs at a time. While one waits, the other
//! bots' exits and the broker go on, on tasks of their own. A step dropped before it ends leaves
//! what a kill there would.

use std::collections::BTreeMap;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use broker::{BotId, Engine, ProviderStart, Provision};
use launch::settings::Private;

use crate::config::{App, BotConfig, Claim, Config, InReach, Refusal, check_app_id};
use crate::records::{Publishes, Record, Records, Setting, State};
use crate::{Node, Room, another_program, bot, fds, one_line};

/// How long a step that removes a bot's places waits for a session of it that still runs.
pub const SESSION_WAIT: Duration = Duration::from_secs(5);

/// What a new bot is asked for with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Make {
    pub bot: String,
    pub generation: u32,
    /// A folder that is there, named as it resolves.
    pub folder: String,
    pub publishes: Publishes,
}

/// A bot that is made and runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub folder: String,
    /// What the engine starts in place of the provider.
    pub program: PathBuf,
}

/// What of a bot changes. `None` stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub folder: Option<String>,
    pub publishes: Option<Publishes>,
}

/// One bot from the app, as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub bot: String,
    /// `None` when its record is not one the node reads.
    pub record: Option<Record>,
    /// Or why it does not run.
    pub runs: Result<(), String>,
}

/// Why a step was not done. What it says is one line, and holds no credential.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum No {
    /// The configuration has no `app` section.
    NoApp,
    /// What was asked cannot be.
    Invalid(String),
    /// The owner's file has a bot of this name.
    InFile,
    /// No such bot. `forget` and `take back` answer it as done.
    Unknown,
    /// Its record is not one the node reads.
    Unreadable(String),
    /// It has another generation, this one.
    OtherGeneration(u32),
    /// `make` for a bot that is there with other settings.
    Exists,
    /// It is in a step that `keep`, `take back` or `forget` must close first, or not in the one
    /// asked to go on.
    Open(&'static str),
    /// It is being forgotten and cannot come back.
    Forgotten,
    /// A bot's folder cannot change yet.
    NoNewFolder,
    /// The forbidden pair: it is on the owner's login and would publish by itself.
    LoginMayNotPublish,
    /// What it was before the change is the forbidden pair now. [`Node::keep`] is the way out.
    CannotGoBack,
    /// Its places, or what the mould names, do not pass.
    Refused(String),
    /// The computer has no room for one more bot.
    Full(String),
    /// It passed and did not start.
    NotStarted(String),
    /// `make` for one that was for good already and does not run, with why. It stays.
    DoesNotRun(String),
    /// A session of it still runs, so its places stay. Ask again.
    StillRuns,
    /// Something of it could not be written or removed. Ask again.
    Stays(String),
}

impl std::fmt::Display for No {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let line = match self {
            No::NoApp => {
                "this node takes no bot from the app: its configuration has no app section"
            }
            No::InFile => "the configuration has a bot of this name, and that one stays",
            No::Unknown => "there is no such bot",
            No::OtherGeneration(now) => {
                return write!(f, "it is in generation {now}, not the one asked for");
            }
            No::Exists => "it is there already, with another generation, folder or publishing rule",
            No::Open(state) => {
                return write!(f, "it is {state}, and this step does not follow from there");
            }
            No::Forgotten => "it is being removed for good and cannot come back",
            No::NoNewFolder => "the folder of a bot cannot be changed yet",
            No::LoginMayNotPublish => {
                "it is set for the owner's Claude login and to publish by itself: it could publish \
                 the login's access token with no one looking. It may ask always, or ask before it \
                 sends"
            }
            No::CannotGoBack => {
                "before this change it published by itself, and the bots are now set for the owner's \
                 Claude login, so it cannot go back to that. The way out is to keep it as it is now"
            }
            No::StillRuns => "a session of it still runs, so its own folders stay for now",
            No::DoesNotRun(why) => {
                let why = one_line(why.chars());
                return write!(f, "it was kept before, and does not run: {why}");
            }
            No::Invalid(why)
            | No::Unreadable(why)
            | No::Refused(why)
            | No::Full(why)
            | No::NotStarted(why)
            | No::Stays(why) => return f.write_str(&one_line(why.chars())),
        };
        f.write_str(line)
    }
}

impl std::error::Error for No {}

/// The bots from the app the node knows, by their ids.
pub(crate) struct AppBots {
    records: Records,
    known: BTreeMap<String, Known>,
}

struct Known {
    record: Result<Record, String>,
    /// Its places, once they are apart from the others'.
    claim: Option<Claim>,
    /// Why it does not run, when it does not.
    why: String,
}

impl Known {
    fn of(record: Result<Record, String>) -> Known {
        let why = match &record {
            Ok(record) if !record.state.stays() => "it was stopped".into(),
            Ok(_) => "it was not started".into(),
            Err(why) => why.clone(),
        };
        Known {
            record,
            claim: None,
            why,
        }
    }
}

/// The forbidden pair.
fn may_publish(app: &App, publishes: Publishes) -> Result<(), No> {
    match app.on_login() && publishes == Publishes::OnItsOwn {
        true => Err(No::LoginMayNotPublish),
        false => Ok(()),
    }
}

/// Why the node does not start with `found`, and what the owner can do. A look at a program does not
/// show what became of it, so nothing here says to trust what is there.
fn way_out(records: &Records, bot: &str, found: &InReach) -> String {
    let (place, stays) = match (found.run, found.secret) {
        // The engine starts its bots by their programs in `run`.
        (true, _) => (
            "name in the configuration the place `run` had before: at any other the node refuses the \
             bots the engine already has",
            "empty it",
        ),
        (_, true) => (
            "put in another folder, where no bot writes, a new credential, not the one that is there \
             or a copy of it; and name the new place in the configuration",
            "put the new one over it",
        ),
        _ => (
            "put in another folder, where no bot writes, a copy from a source you trust, not the one \
             that is there, for a look does not show all that was changed in it; and name the new \
             place in the configuration",
            "put such a copy over it",
        ),
    };
    let mut why = format!(
        "{}, where bot {bot}, from the app, writes. The node does not start: it would run, read or \
         obey what that bot may have put there. End its sessions first: stop the engine, for they go \
         on without the node. Then {place}",
        found.what
    );
    // By hand, for the node takes no step while it does not start.
    if !found.own {
        why.push_str(&format!(
            ". Or, to leave it where it is, {stays}, and move that bot away by hand, out of {}: the \
             file {} and the folder {}, which holds its memory",
            records.app().home.path().display(),
            records.path(bot).display(),
            records.app().places(bot).display()
        ));
    }
    if !found.secrets.is_empty() {
        why.push_str(&format!(
            ". In any case, take {} as known to that bot, for it may have read what is there: replace \
             the credential itself, not only the file. Make a new key, or sign in again, and revoke \
             the old one",
            found.secrets.join(" and ")
        ));
    }
    why
}

/// The refusal of `bot`, told from the file's bot of that name if there is one.
fn refusal(config: &Config, bot: &str, reason: String) -> Refusal {
    let bot = match config.names(bot) {
        true => format!("{bot} (from the app)"),
        false => one_line(bot.chars()),
    };
    Refusal { bot, reason }
}

impl AppBots {
    /// The records in `app`'s home, and the bots of them to start: each judged alone. One that does
    /// not pass is told in `refused`. Those that were for good come first, so none loses its folder to
    /// one that was not, and those that are being undone come last. Only what the node runs, reads as
    /// a secret or obeys, where one that may have run writes, is an error: refusing that bot would not
    /// undo what it may have written.
    pub(crate) fn open(
        app: App,
        config: &Config,
        refused: &mut Vec<Refusal>,
    ) -> Result<(AppBots, Vec<BotConfig>), String> {
        let records = Records::open(app)?;
        let known = records.all()?;
        for (bot, record) in &known {
            // What never ran wrote nothing where it was to work.
            let ran = record.as_ref().ok().filter(|r| records.may_have_run(r));
            let folder = ran.map(|r| Path::new(&r.now.folder));
            if let Some(found) = config.in_reach(records.app(), bot, folder)? {
                let why = way_out(&records, bot, &found);
                return Err(one_line(why.chars()));
            }
        }
        let mut order: Vec<String> = known.keys().cloned().collect();
        order.sort_by_key(|bot| match &known[bot] {
            Ok(record) if record.state == State::Held => 1,
            // It has its folder only while a session of it may still run there.
            Ok(record) if matches!(record.state, State::Undoing { .. }) => 2,
            _ => 0,
        });
        let mut bots = AppBots {
            records,
            known: known
                .into_iter()
                .map(|(bot, record)| (bot, Known::of(record)))
                .collect(),
        };
        let mut pass = Vec::new();
        for id in order {
            let judged = bots.judged(config, &id);
            let known = bots.known.get_mut(&id).expect("listed above");
            let leaves = matches!(&known.record, Ok(record) if !record.state.stays());
            match judged {
                // Its places are its own until it is gone, and it does not start.
                _ if leaves => {}
                Ok(bot) => pass.push(bot),
                Err(no) => {
                    known.why = no.to_string();
                    let reason = known.why.clone();
                    refused.push(refusal(config, &id, reason));
                }
            }
        }
        Ok((bots, pass))
    }

    /// `bot`, its places made if it was only just asked for, judged against everything else there.
    fn judged(&mut self, config: &Config, bot: &str) -> Result<BotConfig, No> {
        let known = self.known.get(bot).ok_or(No::Unknown)?;
        let record = known.record.clone().map_err(No::Unreadable)?;
        if config.names(bot) {
            return Err(No::InFile);
        }
        let Setting {
            generation, folder, ..
        } = &record.now;
        let app = self.records.app();
        let claim = config
            .claim(app, bot, *generation, Path::new(folder), &self.others(bot))
            .map_err(No::Refused)?;
        // From here on its places are its own, also when it is refused below.
        if let Some(known) = self.known.get_mut(bot) {
            known.claim = Some(claim.clone());
        }
        let app = self.records.app();
        // What a change came from gives the bot nothing now: `take_back` judges it.
        may_publish(app, record.now.publishes)?;
        // One that was for good and lost its places is not given empty ones in silence.
        if record.state == State::Held {
            self.records
                .make_places(bot, *generation)
                .map_err(No::Stays)?;
        }
        config
            .judge(app, &claim, &self.others(bot))
            .map_err(No::Refused)
    }

    /// What is among the bots' places and is no known bot's, each told in a line.
    pub(crate) fn strays(&self) -> Result<Vec<String>, String> {
        let strays = self.records.strays(|bot| self.known.contains_key(bot))?;
        Ok(strays.iter().map(|line| one_line(line.chars())).collect())
    }

    /// What every bot from the app but `bot` has.
    fn others(&self, bot: &str) -> Vec<&Claim> {
        self.known
            .iter()
            .filter(|(other, _)| *other != bot)
            .filter_map(|(_, known)| known.claim.as_ref())
            .collect()
    }

    /// The git mode of each bot that has one now.
    pub(crate) fn mode(&self, bot: &str) -> Option<broker::GitMode> {
        let record = self.known.get(bot)?.record.as_ref().ok()?;
        Some(record.now.publishes.mode())
    }

    pub(crate) fn app(&self) -> &App {
        self.records.app()
    }

    /// Takes what a start said of each bot that does not run.
    pub(crate) fn told(&mut self, refused: &[Refusal]) {
        for refusal in refused {
            if let Some(known) = self.known.get_mut(&refusal.bot) {
                known.why.clone_from(&refusal.reason);
            }
        }
    }

    /// The bots whose removal a stop cut short.
    pub(crate) fn unfinished(&self) -> Vec<String> {
        self.known
            .iter()
            .filter_map(|(bot, known)| Some((bot, known.record.as_ref().ok()?)))
            .filter(|(_, record)| record.state.goes())
            .map(|(bot, _)| bot.clone())
            .collect()
    }

    fn save(&mut self, record: Record) -> Result<(), No> {
        self.records.write(&record).map_err(No::Stays)?;
        match self.known.get_mut(&record.bot) {
            Some(known) => known.record = Ok(record),
            None => {
                let bot = record.bot.clone();
                self.known.insert(bot, Known::of(Ok(record)));
            }
        }
        Ok(())
    }
}

impl<E: Engine + Provision> Node<E> {
    /// Every bot from the app, those that do not run too.
    pub fn list(&self) -> Vec<Listed> {
        let known = self.app.iter().flat_map(|app| &app.known);
        known
            .map(|(bot, known)| Listed {
                bot: bot.clone(),
                record: known.record.as_ref().ok().cloned(),
                // One the file names is the file's bot, not this one.
                runs: match self.runs(bot) && !self.config.names(bot) {
                    true => Ok(()),
                    false => Err(known.why.clone()),
                },
            })
            .collect()
    }

    /// Makes a bot and starts it, held until [`Node::keep`] or [`Node::take_back`]. Refused, it
    /// leaves nothing behind but what the answer names.
    pub async fn make(&mut self, ask: Make) -> Result<Made, No> {
        self.make_within(ask, Room::now(fds::room().left)).await
    }

    /// [`Node::make`] with `room` for every bot of the node, those that run too.
    pub async fn make_within(&mut self, ask: Make, room: Room) -> Result<Made, No> {
        let app = self.app.as_mut().ok_or(No::NoApp)?;
        may_publish(app.app(), ask.publishes)?;
        check_app_id(&ask.bot).map_err(No::Invalid)?;
        if !(1..=crate::config::MAX_GENERATION).contains(&ask.generation) {
            return Err(No::Invalid("there is no such generation".into()));
        }
        if self.config.names(&ask.bot) {
            return Err(No::InFile);
        }
        let made = Made {
            folder: ask.folder.clone(),
            program: bot::program(self.config.run.path(), &ask.bot),
        };
        let bot = ask.bot;
        let now = Setting {
            generation: ask.generation,
            folder: ask.folder,
            made: false,
            publishes: ask.publishes,
        };
        let mut kept = None;
        match app.known.get(&bot).map(|known| known.record.clone()) {
            None => {
                app.records.free(&bot).map_err(No::Refused)?;
                // Its folder is judged before its record is there: one that a stop here left would
                // name a folder that is not the bot's to have.
                let (section, folder) = (app.app(), Path::new(&now.folder));
                let others = app.others(&bot);
                self.config
                    .claim(section, &bot, now.generation, folder, &others)
                    .map_err(No::Refused)?;
                let found = self.config.in_reach(section, &bot, Some(folder));
                if let Some(found) = found.map_err(No::Refused)? {
                    return Err(No::Refused(format!("{}, where it would write", found.what)));
                }
                app.save(Record::new(bot.clone(), now))?;
            }
            Some(Err(why)) => return Err(No::Unreadable(why)),
            Some(Ok(record)) => match record.state {
                _ if record.now != now => return Err(No::Exists),
                State::Held => {}
                State::Kept => kept = app.known.get(&bot).map(|known| known.why.clone()),
                state => return Err(No::Open(word(&state))),
            },
        }
        if self.runs(&bot) {
            return Ok(made);
        }
        if let Some(why) = kept {
            return Err(No::DoesNotRun(why));
        }
        match self.bring_up(&bot, room).await {
            Ok(()) => Ok(made),
            Err(no) => match self.undo(&bot, ask.generation).await {
                Ok(()) => Err(no),
                Err(stays) => Err(No::Stays(format!(
                    "{no}; and what was made of it stays, to be taken back: {stays}"
                ))),
            },
        }
    }

    /// Changes a bot that was for good. It holds from now on, and [`Node::take_back`] undoes it.
    pub async fn change(&mut self, bot: &str, generation: u32, to: Change) -> Result<(), No> {
        let record = self.record(bot, generation)?;
        if to.folder.is_some_and(|folder| folder != record.now.folder) {
            return Err(No::NoNewFolder);
        }
        let app = self.app.as_mut().ok_or(No::NoApp)?;
        let publishes = to.publishes.unwrap_or(record.now.publishes);
        may_publish(app.app(), publishes)?;
        match record.state {
            State::Kept | State::Changing { .. } if publishes == record.now.publishes => {
                return Ok(());
            }
            State::Kept => {}
            state => return Err(No::Open(word(&state))),
        }
        app.save(Record {
            now: Setting {
                publishes,
                ..record.now.clone()
            },
            state: State::Changing { before: record.now },
            ..record
        })?;
        self.settle(bot).await;
        Ok(())
    }

    /// Stops a bot that was for good, so that it can come back. Its work ends now.
    pub async fn stop(&mut self, bot: &str, generation: u32) -> Result<(), No> {
        let record = self.record(bot, generation)?;
        match record.state {
            State::Kept => {
                let state = State::Leaving { forgetting: false };
                self.save(Record { state, ..record })?;
            }
            State::Leaving { .. } => {}
            state => return Err(No::Open(word(&state))),
        }
        self.take_down(bot).await.map_err(No::Stays)
    }

    /// What was made or changed is for good.
    pub async fn keep(&mut self, bot: &str, generation: u32) -> Result<(), No> {
        let record = self.record(bot, generation)?;
        match record.state {
            State::Held | State::Changing { .. } => self.save(Record {
                state: State::Kept,
                ..record
            }),
            State::Kept => Ok(()),
            state => Err(No::Open(word(&state))),
        }
    }

    /// Undoes the last [`Node::make`], [`Node::change`] or [`Node::stop`]. A bot that comes back and
    /// does not start is there all the same, and [`Node::list`] says why it does not run. A change
    /// from what the bot may no longer do stays open, for [`Node::keep`].
    pub async fn take_back(&mut self, bot: &str, generation: u32) -> Result<(), No> {
        let record = match self.record(bot, generation) {
            Err(No::Unknown) => return Ok(()),
            record => record?,
        };
        let now = match record.state {
            State::Held | State::Undoing { .. } => return self.undo(bot, generation).await,
            State::Kept => return Ok(()),
            State::Leaving { forgetting: true } => return Err(No::Forgotten),
            State::Leaving { forgetting: false } => record.now,
            State::Changing { before } => {
                let app = self.app.as_ref().ok_or(No::NoApp)?;
                // The mould may have come to the owner's login since.
                may_publish(app.app(), before.publishes).map_err(|_| No::CannotGoBack)?;
                before
            }
        };
        self.save(Record {
            now,
            state: State::Kept,
            ..record
        })?;
        self.settle(bot).await;
        Ok(())
    }

    /// Removes a stopped bot for good: its own places, its registration and its record. The folder
    /// it worked in stays, with everything in it.
    pub async fn forget(&mut self, bot: &str, generation: u32) -> Result<(), No> {
        let record = match self.record(bot, generation) {
            Err(No::Unknown) => return Ok(()),
            record => record?,
        };
        match record.state {
            State::Leaving { forgetting: true } => {}
            State::Leaving { forgetting: false } => {
                let state = State::Leaving { forgetting: true };
                self.save(Record { state, ..record })?;
            }
            state => return Err(No::Open(word(&state))),
        }
        self.away(bot, SESSION_WAIT).await
    }

    /// Removes everything of a bot that never was for good. That is written first, so a start goes on
    /// with it and does not bring the bot back.
    async fn undo(&mut self, bot: &str, generation: u32) -> Result<(), No> {
        let record = self.record(bot, generation)?;
        if record.state == State::Held {
            let app = self.app.as_ref().ok_or(No::NoApp)?;
            let ran = app.records.may_have_run(&record);
            let state = State::Undoing { ran };
            self.save(Record { state, ..record })?;
        }
        self.away(bot, SESSION_WAIT).await
    }

    /// Goes on with each removal a stop cut short, waiting for no session. What stays is refused, with
    /// why, and what is gone is told in a warning.
    pub(crate) async fn finish(&mut self, unfinished: Vec<String>) {
        for bot in unfinished {
            match self.away(&bot, Duration::ZERO).await {
                Ok(()) => {
                    let mut told = format!(
                        "the removal of bot {bot} from the app, cut short before, is done: its own \
                         folders and its record are gone"
                    );
                    if self.config.names(&bot) {
                        told.push_str(&format!(
                            ". Bot {bot} of the configuration is another, and nothing of it was \
                             touched"
                        ));
                    }
                    self.warnings.push(told);
                }
                Err(no) => {
                    let reason = format!("it was removed, and something of it stays: {no}");
                    self.refused.push(refusal(&self.config, &bot, reason));
                }
            }
        }
    }

    /// The record of `bot`, if a step may go on from it.
    fn record(&self, bot: &str, generation: u32) -> Result<Record, No> {
        let app = self.app.as_ref().ok_or(No::NoApp)?;
        if self.config.names(bot) {
            return Err(No::InFile);
        }
        let known = app.known.get(bot).ok_or(No::Unknown)?;
        let record = known.record.clone().map_err(No::Unreadable)?;
        match record.now.generation {
            now if now == generation => Ok(record),
            now => Err(No::OtherGeneration(now)),
        }
    }

    fn save(&mut self, record: Record) -> Result<(), No> {
        self.app.as_mut().ok_or(No::NoApp)?.save(record)
    }

    fn runs(&self, bot: &str) -> bool {
        self.running.iter().any(|r| r.id.as_str() == bot)
    }

    /// Brings `bot` to what its record says now: its rule when it runs, itself when it does not.
    async fn settle(&mut self, bot: &str) {
        let done = if self.runs(bot) {
            let mode = self.app.as_ref().and_then(|app| app.mode(bot));
            self.joint.set(&self.broker, &BotId::new(bot), mode)
        } else {
            let room = Room::now(fds::room().left);
            self.bring_up(bot, room).await.map_err(|no| no.to_string())
        };
        // `bring_up` kept why. A rule that passed `may_publish` never makes the policy refused.
        debug_assert!(done.is_ok() || !self.runs(bot), "{done:?}");
    }

    /// Starts `bot` as its record says, and remembers why when it does not start.
    async fn bring_up(&mut self, bot: &str, room: Room) -> Result<(), No> {
        let started = self.started(bot, room).await;
        match &started {
            Ok(()) => self.refused.retain(|refusal| refusal.bot != bot),
            Err(no) => {
                if let Some(known) = self.app.as_mut().and_then(|app| app.known.get_mut(bot)) {
                    known.why = no.to_string();
                }
            }
        }
        started
    }

    async fn started(&mut self, bot: &str, mut room: Room) -> Result<(), No> {
        let app = self.app.as_mut().ok_or(No::NoApp)?;
        let config = app.judged(&self.config, bot)?;
        if let Some(why) = &self.no_engine {
            return Err(No::NotStarted(why.clone()));
        }
        // Each bot that runs may still take its worst case of what is there now.
        let share = crate::per_bot(self.engine.as_ref());
        if !(0..=self.running.len()).all(|_| room.take(share)) {
            return Err(No::Full(room.lacks(share)));
        }
        let run = self.config.run.path();
        let listed =
            self.engine.registered().await.map_err(|_| {
                No::NotStarted("the engine's registrations cannot be listed".into())
            })?;
        if let Some(why) = another_program(run, &listed, &config.id) {
            return Err(No::NotStarted(why));
        }
        let folder = bot::folder(run, bot).map_err(No::NotStarted)?;
        app.app().steps.done();
        self.joint
            .set(&self.broker, &config.id, app.mode(bot))
            .map_err(No::Refused)?;
        let started = bot::start(
            &config,
            &folder,
            &self.config,
            self.credential.clone(),
            self.broker.clone(),
            self.engine.as_ref(),
            &app.app().steps,
        )
        .await;
        match started {
            Ok(running) => {
                self.running.push(running);
                Ok(())
            }
            Err(why) => {
                let engine = self.engine.as_ref();
                let why = crate::undo(run, &config, &folder, engine, why).await;
                Err(No::NotStarted(why))
            }
        }
    }

    /// Ends `bot`'s work and leaves the engine nothing of it to start.
    async fn take_down(&mut self, bot: &str) -> Result<(), String> {
        let Some(app) = self.app.as_mut() else {
            return Ok(());
        };
        let steps = app.app().steps.clone();
        self.running.retain(|running| running.id.as_str() != bot);
        if let Some(known) = app.known.get_mut(bot) {
            known.why = "it was stopped".into();
        }
        self.refused.retain(|refusal| refusal.bot != bot);
        let id = BotId::new(bot);
        // Refused only when the owner's file, with what it says of this name uncovered, would be.
        // Then the rule stays, and gives nothing: the bot has no exit.
        let _ = self.joint.set(&self.broker, &id, None);
        let run = self.config.run.path();
        let folder = run.join(bot);
        bot::clear(&folder)?;
        steps.done();
        let start = ProviderStart {
            program: bot::program(run, bot),
        };
        let listed = self.engine.registered().await.map_err(|_| {
            "the engine's registrations cannot be listed, so it may still be registered".to_owned()
        })?;
        if listed.iter().any(|(b, s)| *b == id && *s == start) {
            self.engine
                .unregister(&id, &start)
                .await
                .map_err(|_| "the engine refused to withdraw its registration".to_owned())?;
            steps.done();
        }
        // One that holds something of the owner's stays.
        let _ = std::fs::remove_dir(&folder);
        steps.done();
        Ok(())
    }

    /// Removes everything of `bot` that is the node's, its record last. Under a name the file has, what
    /// runs, is registered and is in `run` is the file's bot's, and stays.
    async fn away(&mut self, bot: &str, wait: Duration) -> Result<(), No> {
        if !self.config.names(bot) {
            self.take_down(bot).await.map_err(No::Stays)?;
        }
        let app = self.app.as_mut().ok_or(No::NoApp)?;
        let Some(Ok(record)) = app.known.get(bot).map(|known| known.record.clone()) else {
            return Err(No::Unknown);
        };
        let private = app.app().own(bot, record.now.generation).join("private");
        // Held until the places are gone, so no session starts in them meanwhile.
        let _held = no_session(&private, wait).await?;
        // A session may have begun after `ran` was written, and what shows it goes with the places.
        if record.state == (State::Undoing { ran: false }) && app.records.may_have_run(&record) {
            let state = State::Undoing { ran: true };
            app.save(Record { state, ..record })?;
        }
        tokio::task::block_in_place(|| app.records.remove_places(bot)).map_err(No::Stays)?;
        app.records.remove(bot).map_err(No::Stays)?;
        app.known.remove(bot);
        Ok(())
    }
}

/// The lock of the bot whose launcher's folder is `private`, once no session of it runs. It is made
/// when none ever did, as the launcher makes it: one that just started may be about to. `None` when
/// that folder is gone.
async fn no_session(private: &Path, wait: Duration) -> Result<Option<File>, No> {
    let path = Private::at(private).lock();
    let mut open = File::options();
    let lock = match open.create(true).truncate(false).write(true).open(&path) {
        Ok(lock) => lock,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(No::Stays(format!("cannot open {}: {e}", path.display()))),
    };
    let until = Instant::now() + wait;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(Some(lock)),
            Err(TryLockError::WouldBlock) if Instant::now() < until => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(TryLockError::WouldBlock) => return Err(No::StillRuns),
            Err(TryLockError::Error(e)) => {
                return Err(No::Stays(format!("cannot lock {}: {e}", path.display())));
            }
        }
    }
}

fn word(state: &State) -> &'static str {
    match state {
        State::Held => "made and not kept yet",
        State::Kept => "kept",
        State::Changing { .. } => "changed and not kept yet",
        State::Leaving { .. } => "stopped",
        State::Undoing { .. } => "being taken back",
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[tokio::test]
    async fn the_lock_is_held_also_when_no_session_ever_made_it() {
        let dir = tempfile::tempdir().unwrap();
        let held = no_session(dir.path(), Duration::ZERO).await.unwrap();
        let launcher = File::options()
            .write(true)
            .open(Private::at(dir.path()).lock())
            .expect("the node made it");
        assert!(launcher.try_lock().is_err());
        drop(held);
        launcher.try_lock().unwrap();
        let again = no_session(dir.path(), Duration::ZERO).await;
        assert_eq!(again.unwrap_err(), No::StillRuns);
        let gone = no_session(&dir.path().join("gone"), Duration::ZERO).await;
        assert!(gone.unwrap().is_none());
    }
}
