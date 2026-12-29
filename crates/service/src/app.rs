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
//!
//! Each step ends within its [`Limit`]. One that is cut there leaves no program the engine could start
//! for the bot, and says so ([`No::TooLong`]): what was being made is on its way out, which the node
//! goes on with by itself ([`Node::go_on`]), and anything else is as its record says.
//!
//! The folder a bot works in is one [`crate::folders`] lets it have, judged each time the bot starts. For
//! that the node must know where the hidden files of the home lead, and finding out may take long. The
//! file's bots never wait for it. A bot from the app does, and comes up by itself when it is known; a look
//! that failed is made again later. So does a bot whose start was cut by the limit of a step. Each is
//! started beside the node, one at a time, which meanwhile answers whatever it is asked
//! ([`Node::go_on`]). It is started once, and has as long for it as at a start of the node
//! ([`App::up_within`]); one that then does not run is refused, as there. With no wall a bot that has its
//! folder waits for no look, and no link of the hidden files keeps it from there.
//!
//! A new folder that the node makes right in `FoldBots` waits for no look when its bot is made, and its
//! bot comes up again also when the look failed ([`AppBots::linked_so_far`]).
//!
//! A folder the node made for a bot goes when its making is taken back, if it is empty.
//!
//! **A bot goes to another folder** by a change that names the generation it is to be in, one more than the
//! one it has. The new folder is judged as a new bot's while the bot still runs. Its record then says both
//! settings, and both folders are the bot's until `keep` or `take back`. It starts in places of its own, with
//! no memory, and those of before stay as they were. `take back` names the generation it goes back to. After
//! `keep`, what it left behind goes by itself ([`Node::go_on`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, TryLockError};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use node_protocol::{Choice, FORBIDDEN_MAX, FolderProblem, Placed};
use tokio::task::JoinHandle;
use tokio::time::timeout_at;

use broker::{BotId, Engine, ProviderStart, Provision};
use launch::settings::Private;

use crate::config::{App, BotConfig, Claim, Config, InReach, Refusal, Wall, check_app_id};
use crate::folders::{But, FOLDBOTS, Fit, Found, Ground, Links, Plan, Unfit};
use crate::records::{self, Publishes, Record, Records, Setting, State};
use crate::{MOST_SHOWN, Node, Room, another_program, bot, fds, one_line};

/// How long a step that removes a bot's places waits for a session of it that still runs.
pub const SESSION_WAIT: Duration = Duration::from_secs(5);

/// How long the engine may still take a registration it was asked for, once the node waits no more.
const ENGINE_SETTLES: Duration = Duration::from_secs(25);

/// How long the node goes on with a removal before it lets something else be asked.
const GO_ON_FOR: Duration = Duration::from_secs(5);

/// How long the making of a bot in a new folder waits, each time, for the look for the home's links.
const NEW_WAITS: Duration = Duration::from_secs(1);

/// The most places the service that asks for bots may say are its own, all its questions together.
const TOLD_MAX: usize = 4 * FORBIDDEN_MAX;

/// When a step must have ended.
#[derive(Clone, Copy, Debug)]
pub struct Limit {
    /// What brings a bot up is cut here.
    pub work: Instant,
    /// Undoing it, and everything else, is cut here.
    pub end: Instant,
}

impl Limit {
    /// The limit of what is asked now over the socket.
    pub fn start() -> Limit {
        Limit::within(node_protocol::ANSWER_WITHIN)
    }

    /// The limit of a step that has `whole` from now on, a third of it to undo what it did not end.
    pub fn within(whole: Duration) -> Limit {
        let now = Instant::now();
        Limit {
            work: now + whole * 2 / 3,
            end: now + whole,
        }
    }

    fn of(whole: Duration) -> Limit {
        let end = Instant::now() + whole;
        Limit { work: end, end }
    }

    fn left(self) -> Duration {
        self.end.saturating_duration_since(Instant::now())
    }
}

/// `step`, if it ends before `end`.
async fn by<T>(end: Instant, step: impl Future<Output = Result<T, No>>) -> Result<T, No> {
    let cut = || No::TooLong("the engine or a disk of this computer did not answer".into());
    timeout_at(end.into(), step)
        .await
        .unwrap_or_else(|_| Err(cut()))
}

/// What a new bot is asked for with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Make {
    pub bot: String,
    pub generation: u32,
    pub folder: Choice,
    pub publishes: Publishes,
}

/// What of a bot changes. `None` stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub folder: Option<Choice>,
    pub publishes: Option<Publishes>,
}

/// One bot from the app, as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub bot: String,
    /// `None` when its record is not one the node reads.
    pub record: Option<Record>,
    /// Or why it does not run.
    pub runs: Result<(), No>,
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
    /// It is in this state, and the step does not follow from there.
    Open(State),
    /// It was stopped.
    Stopped,
    /// The service that asks has not said yet which places are its own.
    ForbidFirst,
    /// The folder it was to work in will not do.
    Folder(Unfit),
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
    /// The step did not end in its [`Limit`]. Ask again.
    TooLong(String),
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
            No::Exists => "it is there already, with another folder or publishing rule",
            No::Open(State::Leaving { forgetting: true }) => {
                "it is being removed for good and cannot come back"
            }
            No::Open(state) => {
                let state = word(state);
                return write!(f, "it is {state}, and this step does not follow from there");
            }
            No::Stopped => "it was stopped",
            No::ForbidFirst => {
                "the service that asks for bots has not said yet which folders are its own"
            }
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
            No::TooLong(why) => {
                let why = one_line(why.chars());
                return write!(f, "it took too long and was cut short: {why}");
            }
            No::Invalid(why)
            | No::Unreadable(why)
            | No::Refused(why)
            | No::Full(why)
            | No::NotStarted(why)
            | No::Folder(Unfit { why, .. })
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
    /// The places the service that asks for bots says are its own, once it said.
    told: Option<Vec<PathBuf>>,
    /// The bot [`Node::go_on`] tried last.
    went_on_with: String,
    links: Links,
    /// Where the home's hidden files lead, as the step now open knows it ([`Node::look`]).
    linked: Arc<Found>,
    /// Those a start brings up, in this order: the ones that were for good first, so none loses its
    /// folder to one that was not.
    to_start: Vec<String>,
    /// The bot that comes up beside the node, one at a time.
    coming: Option<Coming>,
    /// What a bot left behind and is being removed beside the node, one at a time.
    sweep: Option<Sweep>,
    /// Why something left behind stays, as it was told.
    told_stays: BTreeSet<String>,
}

/// The removal of what a bot left behind. It goes on when nobody waits for it.
struct Sweep {
    /// `None` when it is a history whose time is over.
    bot: Option<String>,
    task: Removal,
}

/// A bot that waited and is being started, on a task of its own. Dropped, the start ends where it is, as
/// at a kill.
struct Coming {
    bot: String,
    task: JoinHandle<Started>,
    /// How it ended, once somebody waited for that.
    ended: Option<Started>,
    /// A step ended it, and may not have seen it go.
    let_go: bool,
}

/// How a start ended that nobody waits for.
type Started = Result<bot::Running, Down>;

/// A start that did not bring its bot up, and left the engine nothing of it to start.
struct Down {
    no: No,
    /// What came of a registration it had, when there is something to say.
    left: Option<String>,
}

impl Coming {
    /// Waits until the start has ended. Dropped before, it is as if nobody had waited.
    async fn end(&mut self) {
        if self.ended.is_none() {
            let ended = (&mut self.task).await;
            self.ended = Some(ended.unwrap_or_else(|e| {
                let no = No::NotStarted(format!("its start ended by itself: {e}"));
                Err(Down { no, left: None })
            }));
        }
    }
}

impl Drop for Coming {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// What a removal ends with, and the locks that let no session start meanwhile.
type Removal = JoinHandle<(Result<(), String>, Vec<File>)>;

struct Known {
    record: Result<Record, String>,
    /// Its places, once they are apart from the others'.
    claim: Option<Claim>,
    /// Those it comes from, by generation, until they are gone: another bot does not get their folder before.
    before: BTreeMap<u32, Claim>,
    /// The folder it works in, as it was judged last.
    fit: Option<Fit>,
    /// The folders a record that is not read names.
    names: Vec<PathBuf>,
    /// Why it does not run, when it does not.
    why: No,
    /// It is to run and does not yet: it waits until it is known where the home's hidden files lead, or
    /// for its turn to be started beside the node, or that start goes on.
    waits: bool,
    /// The engine may take its registration until then, though nothing waits for it.
    unsettled: Option<Instant>,
    /// The removal of its places, which goes on when a step that waits for it is cut.
    removal: Option<Removal>,
}

impl Known {
    fn of(record: Result<Record, String>) -> Known {
        let why = match &record {
            Ok(record) if !record.state.stays() => No::Stopped,
            Ok(_) => No::NotStarted("it was not started".into()),
            Err(why) => No::Unreadable(why.clone()),
        };
        Known {
            record,
            claim: None,
            before: BTreeMap::new(),
            fit: None,
            names: Vec::new(),
            why,
            waits: false,
            unsettled: None,
            removal: None,
        }
    }
}

impl Known {
    /// The places that are its own: those it works in, and those it comes from.
    fn claims(&self) -> impl Iterator<Item = &Claim> {
        self.claim.iter().chain(self.before.values())
    }
}

/// What `unfit` says, with the folder it says it of.
fn no_folder(folder: &str) -> impl Fn(Unfit) -> No + '_ {
    move |unfit| {
        No::Folder(Unfit {
            why: format!(
                "the folder {} of the home: {}",
                broker::git::for_owner(folder, MOST_SHOWN, false),
                unfit.why
            ),
            ..unfit
        })
    }
}

/// Whether `path`, from the home on, is a folder right in `FoldBots`.
fn in_foldbots(path: &str) -> bool {
    let name = path
        .strip_prefix(FOLDBOTS)
        .and_then(|rest| rest.strip_prefix('/'));
    name.is_some_and(|name| !name.contains('/'))
}

/// Whether `choice` has the node make a folder right in `FoldBots`.
fn is_new_in_foldbots(choice: &Choice) -> bool {
    match choice {
        Choice::Fresh { .. } => true,
        Choice::Make { path } => in_foldbots(path),
        Choice::Use { .. } => false,
    }
}

fn holds_nul(path: &Path) -> bool {
    path.as_os_str().as_bytes().contains(&0)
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
    /// The records in `app`'s home. A bot whose record is not read is told in `refused`; each other has
    /// its places from here on, and none is started ([`Node::start_app`]). Only what the node runs, reads
    /// as a secret or obeys, where one that may have run writes, is an error: refusing that bot would not
    /// undo what it may have written.
    pub(crate) fn open(
        app: App,
        config: &Config,
        refused: &mut Vec<Refusal>,
    ) -> Result<AppBots, String> {
        let records = Records::open(app)?;
        let known = records.all()?;
        for (bot, record) in &known {
            // What never ran wrote nothing where it was to work.
            let ran = record.as_ref().ok().filter(|r| records.may_have_run(r));
            let now = ran.map(|r| Path::new(&r.now.folder));
            let befores = ran.into_iter().flat_map(Record::befores);
            let befores = befores.map(|before| Some(Path::new(&before.folder)));
            for folder in [now].into_iter().chain(befores) {
                if let Some(found) = config.in_reach(records.app(), bot, folder)? {
                    let why = way_out(&records, bot, &found);
                    return Err(one_line(why.chars()));
                }
            }
        }
        let mut order: Vec<String> = known.keys().cloned().collect();
        order.sort_by_key(|bot| match &known[bot] {
            Ok(record) if record.state == State::Held => 1,
            // It has its folder only while a session of it may still run there.
            Ok(record) if matches!(record.state, State::Undoing { .. }) => 2,
            _ => 0,
        });
        let mut all = BTreeMap::new();
        for (bot, record) in known {
            let names = match &record {
                Ok(_) => Vec::new(),
                Err(_) => records.names(&bot),
            };
            let known = Known {
                names,
                ..Known::of(record)
            };
            all.insert(bot, known);
        }
        let app = records.app();
        let mut bots = AppBots {
            links: Links::of(app.owners_home(), app.looks.clone()),
            linked: Arc::new(Err("nobody looked yet".into())),
            records,
            known: all,
            told: None,
            went_on_with: String::new(),
            to_start: Vec::new(),
            coming: None,
            sweep: None,
            told_stays: BTreeSet::new(),
        };
        for id in order {
            let claim = bots.claim(config, &id);
            let before = bots.claims_before(config, &id);
            let known = bots.known.get_mut(&id).expect("listed above");
            known.before = before;
            match &known.record {
                Err(why) => refused.push(refusal(config, &id, why.clone())),
                Ok(record) => {
                    known.claim = claim.and_then(Result::ok);
                    // The places of one that leaves are its own until it is gone, and it does not start.
                    if record.state.stays() {
                        bots.to_start.push(id);
                    }
                }
            }
        }
        Ok(bots)
    }

    /// The places of `bot`, apart from every other's. None for one that has none of its own.
    fn claim(&self, config: &Config, bot: &str) -> Option<Result<Claim, String>> {
        let now = &self.record_of(bot)?.now;
        self.claim_as(config, bot, now)
    }

    /// The places `bot` comes from, by generation: on its way to another folder, or while they stay.
    fn claims_before(&self, config: &Config, bot: &str) -> BTreeMap<u32, Claim> {
        let befores = self.record_of(bot).into_iter().flat_map(Record::befores);
        let claim = |before: &Setting| {
            let claim = self.claim_as(config, bot, before)?.ok()?;
            Some((before.generation, claim))
        };
        befores.filter_map(claim).collect()
    }

    fn claim_as(
        &self,
        config: &Config,
        bot: &str,
        setting: &Setting,
    ) -> Option<Result<Claim, String>> {
        let others = self.others(bot);
        let (generation, folder) = (setting.generation, Path::new(&setting.folder));
        (!config.names(bot)).then(|| config.claim(self.app(), bot, generation, folder, &others))
    }

    /// The record of `bot`, when it is one the node reads.
    fn record_of(&self, bot: &str) -> Option<&Record> {
        self.known.get(bot)?.record.as_ref().ok()
    }

    /// What there is to know of the home's links, and no word of a bot's in it.
    fn links(&self, config: &Config) -> Links {
        let bots = self.written_by_bots(config);
        let (left_out, _) = self.app().left_out(&bots);
        self.links.but(But { bots, left_out })
    }

    /// Where the bots write, as far as it is known that it is theirs.
    fn written_by_bots(&self, config: &Config) -> Vec<PathBuf> {
        // What a record that is not read names is not among them: it only forbids, and would hide a link of
        // the owner's own.
        let claimed = self.known.values().flat_map(Known::claims);
        let taken = claimed.map(|claim| claim.folder().to_owned()).collect();
        config.written_by_bots(self.app(), taken)
    }

    /// Judges by what is known of the links so far, for a folder the node made itself, right in `FoldBots`.
    /// It was not there before, so nothing of before leads to it but a link that hung in the air, or one to
    /// `FoldBots` itself. One that a look came to see by now closes it all the same.
    fn linked_so_far(&mut self) {
        self.linked = Arc::new(Ok(self.links.so_far()));
    }

    /// Whether `bot` was made, or put in its folder, and is not kept there yet.
    fn is_new(&self, bot: &str) -> bool {
        self.record_of(bot).is_some_and(Record::is_new)
    }

    /// Whether the node made the folder of `bot` itself, right in `FoldBots`.
    fn made_in_foldbots(&self, bot: &str) -> bool {
        self.record_of(bot).is_some_and(|record| {
            let path = self.app().relative(&record.now.folder);
            record.now.made && path.is_some_and(|path| in_foldbots(&path))
        })
    }

    /// Whether `bot` is being started beside the node.
    fn comes(&self, bot: &str) -> bool {
        let coming = self.coming.as_ref();
        coming.is_some_and(|coming| coming.bot == bot && !coming.let_go)
    }

    /// The bots a start brings up.
    pub(crate) fn to_start(&self) -> impl Iterator<Item = &str> {
        self.to_start.iter().map(String::as_str)
    }

    /// The bots that wait to be brought up, in the order of their start.
    fn waiting(&self) -> Vec<String> {
        let waits = |bot: &&String| {
            self.known.get(*bot).is_some_and(|known| {
                known.waits && matches!(&known.record, Ok(record) if record.state.stays())
            })
        };
        let first = self.to_start.iter().filter(waits);
        let later = self.known.keys().filter(waits);
        let later = later.filter(|bot| !self.to_start.contains(bot));
        first.chain(later).cloned().collect()
    }

    /// `bot`, its places made if it was only just asked for, judged against everything else there.
    fn judged(&mut self, config: &Config, bot: &str) -> Result<BotConfig, No> {
        let known = self.known.get(bot).ok_or(No::Unknown)?;
        let record = known.record.clone().map_err(No::Unreadable)?;
        if config.names(bot) {
            return Err(No::InFile);
        }
        let generation = record.now.generation;
        let claim = self.claim(config, bot).ok_or(No::Unknown)?;
        let fit = self.fit(config, bot, &record);
        // From here on its places are its own, also when it is refused below.
        if let Some(known) = self.known.get_mut(bot) {
            known.claim = claim.as_ref().ok().cloned();
            known.fit = None;
        }
        let fit = fit?;
        let claim = claim.map_err(|why| No::Folder(Unfit::cannot_work(why)))?;
        if let Some(known) = self.known.get_mut(bot) {
            known.fit = Some(fit);
        }
        let app = self.records.app();
        // What a change came from gives the bot nothing now: `take_back` judges it.
        may_publish(app, record.now.publishes)?;
        // One that was for good and lost its places is not given empty ones in silence.
        if record.is_new() {
            self.records
                .make_places(bot, generation)
                .map_err(No::Stays)?;
        }
        config
            .judge(app, &claim, &self.others(bot))
            .map_err(No::Refused)
    }

    /// The folder `bot` works in as `record` has it, judged now. One the node was to make for a bot
    /// that is not for good yet, and did not get to, is made.
    fn fit(&self, config: &Config, bot: &str, record: &Record) -> Result<Fit, No> {
        let folder = &record.now.folder;
        let Some(path) = self.app().relative(folder) else {
            let why = format!("its folder {folder} is not in the owner's home");
            let problem = FolderProblem::NotAllowed;
            return Err(No::Folder(Unfit {
                problem,
                ..Unfit::cannot_work(why)
            }));
        };
        // With no wall a bot writes where the owner does, so a link to the folder it has gives it nothing:
        // the tools it runs there leave some (mise, pnpm). A folder that is new to it is refused by them.
        let none = Ok(BTreeSet::new());
        let linked = match config.wall {
            Wall::None if !record.is_new() => &none,
            _ => &*self.linked,
        };
        let plan = self.plan(config, Some(bot), false);
        let mut ground = Ground::new(plan, linked).map_err(No::Refused)?;
        if !record.is_new() {
            ground = ground.of_one_that_has_its_folder();
        }
        let missing = |fit: &Result<Fit, Unfit>| matches!(fit, Err(no) if no.problem == FolderProblem::Missing);
        let mut fit = ground.fit(&path);
        if record.is_new() && record.now.made && missing(&fit) {
            ground.make(&path).map_err(no_folder(&path))?;
            self.app().steps.done();
            fit = ground.fit(&path);
        }
        fit.map_err(no_folder(&path))
    }

    /// The home as `bot` may have it: a claim, not a record, is
    /// what keeps a folder from it, so that of two records of one folder the one judged first has it.
    fn ground(&self, config: &Config, bot: &str) -> Result<Ground, No> {
        Ground::new(self.plan(config, Some(bot), false), &self.linked).map_err(No::Refused)
    }

    /// What [`Ground`] is made from for `bot`, or for anyone. For a folder that is `new` to it, what a
    /// record that is not read names is not to be had either.
    fn plan(&self, config: &Config, bot: Option<&str>, new: bool) -> Plan {
        let others = self.known.iter().filter(|(id, _)| Some(id.as_str()) != bot);
        let taken = others.flat_map(|(id, known)| {
            let claimed = known.claims().map(|claim| claim.folder().to_owned());
            let named = known.names.iter().filter(|_| new).cloned();
            claimed.chain(named).map(|folder| (id.clone(), folder))
        });
        let told = self.told.as_deref().unwrap_or_default();
        config.plan(self.app(), told, taken.collect())
    }

    /// The setting asked for with `ask`, of a new bot or of one that comes from another folder, and that
    /// folder from the home on.
    fn settle_on(&self, config: &Config, ask: &Make) -> Result<(Setting, String), No> {
        let plan = self.plan(config, Some(&ask.bot), true);
        let ground = Ground::new(plan, &self.linked).map_err(No::Refused)?;
        let (path, folder) = match &ask.folder {
            Choice::Use { path } => {
                let fit = ground.fit(path).map_err(no_folder(path))?;
                (path.clone(), fit.path)
            }
            Choice::Make { path } => {
                let folder = ground.room_at(path).map_err(no_folder(path))?;
                (path.clone(), folder)
            }
            Choice::Fresh { name } => {
                let what = crate::folders::FOLDBOTS;
                let path = ground.fresh(name).map_err(no_folder(what))?;
                let folder = ground.room_at(&path).map_err(no_folder(&path))?;
                (path, folder)
            }
        };
        let folder = folder.to_str().map(str::to_owned).ok_or_else(|| {
            No::Refused("the owner's home has a path that is not valid text".into())
        })?;
        let setting = Setting {
            generation: ask.generation,
            folder,
            made: !matches!(ask.folder, Choice::Use { .. }),
            publishes: ask.publishes,
        };
        Ok((setting, path))
    }

    /// Writes the record of the new bot `ask` is for, or of one that `was` this until now, and makes its
    /// folder if it gets a new one. An error may leave the record: then the folder may be there, and
    /// [`Node::undo`], or [`Node::go_back`], removes both.
    fn begin(&mut self, config: &Config, ask: &Make, was: Option<&Record>) -> Result<(), No> {
        loop {
            let (setting, path) = self.settle_on(config, ask)?;
            // Its folder is judged before its record is there: one that a stop here left would name a
            // folder that is not the bot's to have.
            let (app, folder) = (self.app(), Path::new(&setting.folder));
            let others = self.others(&ask.bot);
            config
                .claim(app, &ask.bot, setting.generation, folder, &others)
                .map_err(|why| No::Folder(Unfit::cannot_work(why)))?;
            let found = config.in_reach(app, &ask.bot, Some(folder));
            if let Some(found) = found.map_err(No::Refused)? {
                let why = format!("{}, where it would write", found.what);
                return Err(No::Folder(Unfit::cannot_work(why)));
            }
            let made = setting.made;
            self.save(match was {
                None => Record::new(ask.bot.clone(), setting),
                Some(was) => Record {
                    now: setting,
                    state: State::Changing {
                        before: was.now.clone(),
                    },
                    ..was.clone()
                },
            })?;
            if !made {
                return Ok(());
            }
            let ground = self.ground(config, &ask.bot)?;
            match ground.make(&path) {
                Ok(()) => {
                    self.app().steps.done();
                    return Ok(());
                }
                Err(no) if no.problem == FolderProblem::Exists => {
                    // The folder there now is someone else's, and the record must not say it is not.
                    match was {
                        None => {
                            self.records.remove(&ask.bot).map_err(No::Stays)?;
                            self.known.remove(&ask.bot);
                        }
                        Some(was) => self.save(was.clone())?,
                    }
                    if !matches!(ask.folder, Choice::Fresh { .. }) {
                        return Err(no_folder(&path)(no));
                    }
                }
                Err(no) => return Err(no_folder(&path)(no)),
            }
        }
    }

    /// Begins the removal, beside the node, of what `bot` has in `generation`, once no session of it runs.
    async fn sweep_out(&mut self, bot: &str, generation: u32) -> Result<(), No> {
        let private = self.app().own(bot, generation).join("private");
        let held = no_session(&private, Duration::ZERO).await?;
        let remove = self.records.shedding(bot, generation);
        self.sweep = Some(Sweep {
            bot: Some(bot.to_owned()),
            task: tokio::task::spawn_blocking(move || (remove(), held.into_iter().collect())),
        });
        Ok(())
    }

    /// Frees the folders `bot` went from whose places are gone: no session of it runs there any more.
    fn lets_go(&mut self, bot: &str) -> Result<(), No> {
        let Some(record) = self.record_of(bot).filter(|record| !record.left.is_empty()) else {
            return Ok(());
        };
        let there = self.records.generations(bot).map_err(No::Stays)?;
        let mut record = record.clone();
        let (stay, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut record.left)
            .into_iter()
            .partition(|left| there.contains(&left.generation));
        if gone.is_empty() {
            return Ok(());
        }
        record.left = stay;
        self.save(record)?;
        if let Some(known) = self.known.get_mut(bot) {
            for left in gone {
                known.before.remove(&left.generation);
            }
        }
        Ok(())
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
            .flat_map(|(_, known)| known.claims())
            .collect()
    }

    /// The git mode of each bot that has one now.
    pub(crate) fn mode(&self, bot: &str) -> Option<broker::GitMode> {
        Some(records::mode(self.record_of(bot)?.now.publishes))
    }

    pub(crate) fn app(&self) -> &App {
        self.records.app()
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

    /// Whether the node made the folder `bot` works in.
    fn made(&self, bot: &str) -> bool {
        self.record_of(bot).is_some_and(|record| record.now.made)
    }

    fn save(&mut self, record: Record) -> Result<(), No> {
        self.records.write(&record).map_err(No::Stays)?;
        match self.known.get_mut(&record.bot) {
            Some(known) => {
                let now = record.now.generation;
                let was = known.record.as_ref().ok().map(|was| was.now.generation);
                match was {
                    // It goes elsewhere, and what it comes from stays its own.
                    Some(was) if was < now => {
                        known
                            .before
                            .extend(known.claim.take().map(|claim| (was, claim)));
                    }
                    // It is back.
                    Some(was) if was > now => known.claim = known.before.remove(&now),
                    _ => {}
                }
                known.record = Ok(record);
            }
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
    pub async fn make(&mut self, ask: Make) -> Result<Placed, No> {
        self.make_within(ask, self.limit()).await
    }

    /// [`Node::make`] by `limit`.
    pub async fn make_within(&mut self, ask: Make, limit: Limit) -> Result<Placed, No> {
        self.make_with(ask, Room::now(fds::room().left), limit)
            .await
    }

    /// [`Node::make_within`] with `room` for every bot of the node, those that run too.
    pub async fn make_with(&mut self, ask: Make, room: Room, limit: Limit) -> Result<Placed, No> {
        let app = self.app.as_mut().ok_or(No::NoApp)?;
        may_publish(app.app(), ask.publishes)?;
        check_app_id(&ask.bot).map_err(No::Invalid)?;
        if !(1..=crate::config::MAX_GENERATION).contains(&ask.generation) {
            return Err(No::Invalid("there is no such generation".into()));
        }
        if self.config.names(&ask.bot) {
            return Err(No::InFile);
        }
        let bot = &ask.bot;
        let mut begun = Ok(());
        let mut kept = None;
        match app.known.get(bot).map(|known| known.record.clone()) {
            None => {
                app.records.free(bot).map_err(No::Refused)?;
                match is_new_in_foldbots(&ask.folder) {
                    true => self.look_for_new(limit.work).await?,
                    false => self.look(limit.work).await?,
                }
                let app = self.app.as_mut().ok_or(No::NoApp)?;
                begun = app.begin(&self.config, &ask, None);
                if begun.is_err() && !app.known.contains_key(bot) {
                    return begun.and_then(|()| self.placed(bot));
                }
            }
            Some(Err(why)) => return Err(No::Unreadable(why)),
            Some(Ok(record)) => {
                let now = &record.now;
                if now.generation != ask.generation {
                    return Err(No::OtherGeneration(now.generation));
                }
                let path = app.app().relative(&now.folder).unwrap_or_default();
                if now.publishes != ask.publishes || !Ground::is_for(&ask.folder, &path, now.made) {
                    return Err(No::Exists);
                }
                match record.state {
                    State::Held => {}
                    State::Kept => kept = app.known.get(bot).map(|known| known.why.to_string()),
                    state => return Err(No::Open(state)),
                }
            }
        }
        if self.runs(bot) {
            return self.placed(bot);
        }
        if let Some(why) = kept {
            return Err(No::DoesNotRun(why));
        }
        let up = match begun {
            Ok(()) => self.bring_up(bot, room, limit).await,
            no => no,
        };
        let up = up.and_then(|()| self.stands(bot));
        match up {
            Ok(()) => self.placed(bot),
            Err(no) => match self.undo(bot, ask.generation, limit).await {
                Ok(()) => Err(no),
                // What stays is on its way out by itself, whichever of the two took too long.
                Err(No::TooLong(_)) => Err(no),
                Err(stays) if matches!(no, No::TooLong(_)) => Err(No::TooLong(format!(
                    "{no}; and what was made of it stays: {stays}"
                ))),
                Err(stays) => Err(No::Stays(format!(
                    "{no}; and what was made of it stays, to be taken back: {stays}"
                ))),
            },
        }
    }

    /// Whether the folder of `bot`, which has just started, is still the one that was judged before.
    fn stands(&self, bot: &str) -> Result<(), No> {
        let app = self.app.as_ref().ok_or(No::NoApp)?;
        let known = app.known.get(bot).ok_or(No::Unknown)?;
        let record = known.record.clone().map_err(No::Unreadable)?;
        let now = app.fit(&self.config, bot, &record)?;
        match known.fit.as_ref().is_some_and(|fit| fit.id == now.id) {
            true => Ok(()),
            false => Err(No::Folder(Unfit::cannot_work(format!(
                "the folder {} was put in the place of another while the bot started",
                record.now.folder
            )))),
        }
    }

    /// Where `bot`, which runs, works.
    fn placed(&self, bot: &str) -> Result<Placed, No> {
        let app = self.app.as_ref().ok_or(No::NoApp)?;
        let known = app.known.get(bot).ok_or(No::Unknown)?;
        let record = known
            .record
            .as_ref()
            .map_err(|e| No::Unreadable(e.clone()))?;
        let folder = app.app().relative(&record.now.folder);
        Ok(Placed {
            folder: folder.unwrap_or_default(),
            existed: !record.now.made,
            git: known.fit.as_ref().is_some_and(|fit| fit.git),
        })
    }

    /// Learns where the hidden files of the home lead, for what this step judges. It ends by `until`.
    async fn look(&mut self, until: Instant) -> Result<(), No> {
        self.say_what_is_searched();
        let app = self.app.as_mut().ok_or(No::NoApp)?;
        let found = look(&app.links(&self.config), until).await;
        app.linked = found.map_err(No::Refused)?.ok_or_else(late)?;
        Ok(())
    }

    /// Says which folders the owner's file leaves out of the look and that are searched all the same.
    fn say_what_is_searched(&mut self) {
        let Some(app) = &self.app else { return };
        let (_, others) = app.app().left_out(&app.written_by_bots(&self.config));
        for line in others {
            let line = one_line(line.chars());
            if !self.said.contains(&line) {
                self.said.push(line);
            }
        }
    }

    /// [`Node::look`] for a folder the node makes itself, right in `FoldBots`: it waits a moment, and then
    /// has what is known.
    async fn look_for_new(&mut self, until: Instant) -> Result<(), No> {
        let soon = until.min(Instant::now() + NEW_WAITS);
        let looked = self.look(soon).await.and_then(|()| self.knows_links());
        if looked.is_err() {
            self.app.as_mut().ok_or(No::NoApp)?.linked_so_far();
        }
        Ok(())
    }

    /// Takes `places` for the asking service's own: no bot gets one, and one that works there stops
    /// running, also when something of another stays. They join those told before.
    pub async fn forbid(&mut self, places: Vec<String>, limit: Limit) -> Result<(), No> {
        let app = self.app.as_mut().ok_or(No::NoApp)?;
        let many = places.len() > FORBIDDEN_MAX;
        let mut all = app.told.clone().unwrap_or_default();
        for place in places.into_iter().map(PathBuf::from) {
            let plain = |part| !matches!(part, Component::ParentDir | Component::CurDir);
            if !place.is_absolute() || !place.components().all(plain) || holds_nul(&place) {
                let why = "a place is not named by a whole path from / on";
                return Err(No::Invalid(why.into()));
            }
            if !all.contains(&place) {
                all.push(place);
            }
        }
        if many || all.len() > TOLD_MAX {
            return Err(No::Invalid("too many places are named".into()));
        }
        app.told = Some(all.clone());
        let mut first = Ok(());
        let mut there = Vec::new();
        for (bot, known) in &app.known {
            let Some(claim) = &known.claim else { continue };
            let folder = claim.folder().display();
            let touched = all.iter().find_map(|place| {
                match self.config.touches(place, claim.folder()) {
                    Ok(false) => None,
                    Ok(true) => Some(format!(
                        "the folder it works in, {folder}, is, holds or is in one of the service that \
                         asks for bots"
                    )),
                    // It may be there, so it is taken to be.
                    Err(why) => {
                        let why = format!(
                            "whether the folder it works in, {folder}, touches one of the service that \
                             asks for bots cannot be told: {why}"
                        );
                        first = first.clone().and(Err(No::Stays(why.clone())));
                        Some(why)
                    }
                }
            });
            there.extend(touched.map(|why| (bot.clone(), why)));
        }
        for (bot, why) in there {
            // One that runs no more may have been cut before the engine let it go.
            let ran = self.runs(&bot);
            let known = self.app.as_ref().and_then(|app| app.known.get(&bot));
            let waited = known.is_some_and(|known| known.waits);
            // What keeps another one down is as true as before.
            let before = known.map(|known| known.why.clone());
            // Its exit closes and its program goes before the engine is asked, so with no time left too.
            let done = by(limit.end, self.take_down(&bot)).await;
            let no = No::Folder(Unfit {
                problem: FolderProblem::NotAllowed,
                ..Unfit::cannot_work(why)
            });
            if ran {
                self.say(format!("bot {bot}, from the app, runs no more: {no}"));
            } else if waited {
                self.say(format!("bot {bot}, from the app, does not come up: {no}"));
            }
            if let Some(known) = self.app.as_mut().and_then(|app| app.known.get_mut(&bot)) {
                known.why = before.filter(|_| !ran && !waited).unwrap_or(no);
            }
            first = first.and(done);
        }
        first
    }

    /// Whether the asking service said which places are its own.
    pub(crate) fn forbidden(&self) -> Result<(), No> {
        let app = self.app.as_ref().ok_or(No::NoApp)?;
        app.told.as_ref().map(|_| ()).ok_or(No::ForbidFirst)
    }

    /// What a list of folders is made from.
    pub(crate) fn plan(&self) -> Result<(Plan, Links), No> {
        let app = self.app.as_ref().ok_or(No::NoApp)?;
        Ok((app.plan(&self.config, None, true), app.links(&self.config)))
    }

    /// `folder` of a record as it is named from the home on.
    pub(crate) fn relative(&self, folder: &str) -> Option<String> {
        self.app.as_ref()?.app().relative(folder)
    }

    pub(crate) fn say(&mut self, line: String) {
        self.said.push(one_line(line.chars()));
    }

    /// What there is to say on the terminal since the last call.
    pub fn said(&mut self) -> Vec<String> {
        std::mem::take(&mut self.said)
    }

    /// Changes a bot that was for good. It holds from now on, and [`Node::take_back`] undoes it. With a
    /// folder, `generation` is the one the bot is to be in there. Refused, the bot is as it was.
    pub async fn change(&mut self, bot: &str, generation: u32, to: Change) -> Result<Placed, No> {
        self.change_within(bot, generation, to, self.limit()).await
    }

    /// [`Node::change`] by `limit`.
    pub async fn change_within(
        &mut self,
        bot: &str,
        generation: u32,
        to: Change,
        limit: Limit,
    ) -> Result<Placed, No> {
        if let Some(folder) = to.folder {
            let ask = (generation, folder, to.publishes);
            return self.go_elsewhere(bot, ask, limit).await;
        }
        let record = self.record(bot, generation)?;
        let app = self.app.as_mut().ok_or(No::NoApp)?;
        let publishes = to.publishes.unwrap_or(record.now.publishes);
        may_publish(app.app(), publishes)?;
        match record.state {
            State::Kept | State::Changing { .. } if publishes == record.now.publishes => {
                return self.placed(bot);
            }
            State::Kept => {}
            state => return Err(No::Open(state)),
        }
        app.save(Record {
            now: Setting {
                publishes,
                ..record.now.clone()
            },
            state: State::Changing { before: record.now },
            ..record
        })?;
        self.settle(bot, limit).await;
        self.placed(bot)
    }

    /// Has `bot` work in another folder, in the generation it is asked for, with nothing of before. It runs
    /// where it is until that folder was judged.
    async fn go_elsewhere(
        &mut self,
        bot: &str,
        (generation, folder, publishes): (u32, Choice, Option<Publishes>),
        limit: Limit,
    ) -> Result<Placed, No> {
        let record = self.any_record(bot)?;
        let now = &record.now;
        let app = self.app.as_mut().ok_or(No::NoApp)?;
        let publishes = publishes.unwrap_or(now.publishes);
        may_publish(app.app(), publishes)?;
        let ask = Make {
            bot: bot.to_owned(),
            generation,
            folder,
            publishes,
        };
        let mut begun = Ok(());
        if now.generation == generation {
            let path = app.app().relative(&now.folder).unwrap_or_default();
            if now.publishes != publishes || !Ground::is_for(&ask.folder, &path, now.made) {
                return Err(No::Exists);
            }
            match &record.state {
                State::Kept => return self.placed(bot),
                State::Changing { .. } if self.runs(bot) => return self.placed(bot),
                State::Changing { .. } if record.moves_from().is_some() => {}
                state => return Err(No::Open(state.clone())),
            }
        } else {
            if now.generation.checked_add(1) != Some(generation) {
                return Err(No::OtherGeneration(now.generation));
            }
            if record.state != State::Kept {
                return Err(No::Open(record.state));
            }
            if generation > crate::config::MAX_GENERATION {
                return Err(No::Invalid("there is no such generation".into()));
            }
            match is_new_in_foldbots(&ask.folder) {
                true => self.look_for_new(limit.work).await?,
                false => self.look(limit.work).await?,
            }
            // An earlier try may have left something there.
            self.shed(bot, generation, limit.work).await?;
            let app = self.app.as_mut().ok_or(No::NoApp)?;
            begun = app.begin(&self.config, &ask, Some(&record));
            if begun.is_err() && !app.is_new(bot) {
                return begun.and_then(|()| self.placed(bot));
            }
        }
        let up = match begun {
            Ok(()) => self.starts_elsewhere(bot, limit).await,
            no => no,
        };
        let Err(no) = up else {
            return self.placed(bot);
        };
        match self.go_back(bot, limit).await {
            Ok(()) => Err(no),
            Err(stays) if matches!(no, No::TooLong(_)) => Err(No::TooLong(format!(
                "{no}; and it is not back in its folder yet: {stays}"
            ))),
            Err(stays) => Err(No::Stays(format!(
                "{no}; and it is not back in its folder yet: {stays}"
            ))),
        }
    }

    /// Ends the work of `bot` where it was, and starts it as its record says now.
    async fn starts_elsewhere(&mut self, bot: &str, limit: Limit) -> Result<(), No> {
        by(limit.work, self.take_down(bot)).await?;
        let room = Room::now(fds::room().left);
        self.bring_up(bot, room, limit).await?;
        self.stands(bot)
    }

    /// Has `bot`, on its way to another folder, as it was before it, and starts it there. The new folder
    /// goes if the node made it and it is empty, and so do its places there, once no session of them runs: the
    /// record it goes back to does not say whose they were.
    async fn go_back(&mut self, bot: &str, limit: Limit) -> Result<(), No> {
        by(limit.end, self.take_down(bot)).await?;
        let record = self.any_record(bot)?;
        let before = record.moves_from().cloned().ok_or(No::Unknown)?;
        self.undo_places(bot, record.now.generation, limit).await?;
        if record.now.made {
            let app = self.app.as_ref().ok_or(No::NoApp)?;
            let ground = app.ground(&self.config, bot);
            let path = app.app().relative(&record.now.folder);
            let gone = ground.is_ok_and(|ground| path.is_some_and(|path| ground.remove(&path)));
            app.app().steps.done();
            if !gone {
                let folder = &record.now.folder;
                self.say(format!(
                    "bot {bot}, from the app, is back in its folder, and the one made for it stays, for \
                     there is something in it: {folder}"
                ));
            }
        }
        self.save(Record {
            now: before,
            state: State::Kept,
            ..record
        })?;
        self.settle(bot, limit).await;
        Ok(())
    }

    /// Removes what `bot` has in `generation`, the one it goes back from. What cannot be removed does not keep
    /// it from its folder: it is told, and the next try to go there removes it first.
    async fn undo_places(&mut self, bot: &str, generation: u32, limit: Limit) -> Result<(), No> {
        let app = self.app.as_ref().ok_or(No::NoApp)?;
        let private = app.app().own(bot, generation).join("private");
        let held = no_session(&private, SESSION_WAIT.min(limit.left())).await?;
        let remove = app.records.shedding(bot, generation);
        // Cut, it goes on, and the lock is held until it ends: the next step waits for that.
        let removal = tokio::task::spawn_blocking(move || {
            let done = remove();
            drop(held);
            done
        });
        let Ok(ended) = timeout_at(limit.end.into(), removal).await else {
            let why = "what it had in the other folder is still being removed";
            return Err(No::TooLong(why.into()));
        };
        if let Err(why) = ended.map_err(|e| e.to_string()).and_then(|done| done) {
            self.say(format!(
                "bot {bot}, from the app, is back in its folder, and something it had in the other one \
                 stays: {why}"
            ));
        }
        Ok(())
    }

    /// Stops a bot that was for good, so that it can come back. Its work ends now.
    pub async fn stop(&mut self, bot: &str, generation: u32) -> Result<(), No> {
        self.stop_within(bot, generation, self.limit()).await
    }

    /// [`Node::stop`] by `limit`.
    pub async fn stop_within(
        &mut self,
        bot: &str,
        generation: u32,
        limit: Limit,
    ) -> Result<(), No> {
        let record = self.record(bot, generation)?;
        match record.state {
            State::Kept => {
                let state = State::Leaving { forgetting: false };
                self.save(Record { state, ..record })?;
            }
            State::Leaving { .. } => {}
            state => return Err(No::Open(state)),
        }
        by(limit.end, self.take_down(bot)).await
    }

    /// What was made or changed is for good.
    pub async fn keep(&mut self, bot: &str, generation: u32) -> Result<(), No> {
        let record = self.record(bot, generation)?;
        match record.state {
            State::Held | State::Changing { .. } => {
                // The mould may have come to the owner's login since it was made.
                let app = self.app.as_ref().ok_or(No::NoApp)?;
                may_publish(app.app(), record.now.publishes)?;
                self.save(record.kept())
            }
            State::Kept => Ok(()),
            state => Err(No::Open(state)),
        }
    }

    /// Undoes the last [`Node::make`], [`Node::change`] or [`Node::stop`]. A bot that comes back and
    /// does not start is there all the same, and [`Node::list`] says why it does not run. A change
    /// from what the bot may no longer do stays open, for [`Node::keep`]. One of the folder is undone by
    /// the generation the bot goes back to, which is right whether or not it ever came to be asked.
    pub async fn take_back(&mut self, bot: &str, generation: u32) -> Result<(), No> {
        self.take_back_within(bot, generation, self.limit()).await
    }

    /// [`Node::take_back`] by `limit`.
    pub async fn take_back_within(
        &mut self,
        bot: &str,
        generation: u32,
        limit: Limit,
    ) -> Result<(), No> {
        let record = match self.any_record(bot) {
            Err(No::Unknown) => return Ok(()),
            record => record?,
        };
        if let Some(before) = record.moves_from() {
            if before.generation != generation {
                return match record.now.generation == generation {
                    true => Err(No::Open(record.state)),
                    false => Err(No::OtherGeneration(record.now.generation)),
                };
            }
            let app = self.app.as_ref().ok_or(No::NoApp)?;
            may_publish(app.app(), before.publishes).map_err(|_| No::CannotGoBack)?;
            return self.go_back(bot, limit).await;
        }
        let record = self.record(bot, generation)?;
        let now = match record.state {
            State::Held | State::Undoing { .. } => {
                return self.undo(bot, generation, limit).await;
            }
            State::Kept => return Ok(()),
            state @ State::Leaving { forgetting: true } => return Err(No::Open(state)),
            State::Leaving { forgetting: false } => {
                let app = self.app.as_ref().ok_or(No::NoApp)?;
                may_publish(app.app(), record.now.publishes)?;
                record.now
            }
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
        self.settle(bot, limit).await;
        Ok(())
    }

    /// Removes a stopped bot for good: its own places, its registration and its record. The folder
    /// it worked in stays, with everything in it.
    pub async fn forget(&mut self, bot: &str, generation: u32) -> Result<(), No> {
        self.forget_within(bot, generation, self.limit()).await
    }

    /// [`Node::forget`] by `limit`.
    pub async fn forget_within(
        &mut self,
        bot: &str,
        generation: u32,
        limit: Limit,
    ) -> Result<(), No> {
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
            state => return Err(No::Open(state)),
        }
        self.away(bot, SESSION_WAIT, limit).await
    }

    /// Removes everything of a bot that never was for good. That is written first, so a start goes on
    /// with it and does not bring the bot back.
    async fn undo(&mut self, bot: &str, generation: u32, limit: Limit) -> Result<(), No> {
        let record = self.record(bot, generation)?;
        if record.state == State::Held {
            let app = self.app.as_ref().ok_or(No::NoApp)?;
            let ran = app.records.may_have_run(&record);
            let state = State::Undoing { ran };
            self.save(Record { state, ..record })?;
        }
        self.away(bot, SESSION_WAIT, limit).await
    }

    /// Removes what `bot` has in `generation`, one it is not in, waiting for no session of it.
    async fn shed(&mut self, bot: &str, generation: u32, until: Instant) -> Result<(), No> {
        self.swept(until).await?;
        let app = self.app.as_mut().ok_or(No::NoApp)?;
        let has = app.records.generations(bot).map_err(No::Stays)?;
        if !has.contains(&generation) {
            return Ok(());
        }
        app.sweep_out(bot, generation).await?;
        self.swept(until).await
    }

    /// Waits until the removal beside the node has ended, if there is one.
    async fn swept(&mut self, until: Instant) -> Result<(), No> {
        let app = self.app.as_mut().ok_or(No::NoApp)?;
        let Some(sweep) = &mut app.sweep else {
            return Ok(());
        };
        let ended = timeout_at(until.into(), &mut sweep.task).await;
        let Ok(ended) = ended else {
            let why = "what a bot left behind is still being removed";
            return Err(No::TooLong(why.into()));
        };
        app.sweep = None;
        let (done, _held) = ended.map_err(|e| No::Stays(e.to_string()))?;
        done.map_err(No::Stays)
    }

    /// Goes on with what the bots left behind in the folders they went from, one removal at a time beside
    /// the node, and with the histories whose time is over. It waits for none of it.
    async fn sweep(&mut self) {
        let Some(app) = &self.app else { return };
        if app
            .sweep
            .as_ref()
            .is_some_and(|sweep| !sweep.task.is_finished())
        {
            return;
        }
        let mut stays = Vec::from_iter(self.swept(Instant::now()).await.err());
        let Some(app) = &mut self.app else { return };
        let bots: Vec<String> = app.known.keys().cloned().collect();
        for bot in bots {
            stays.extend(app.lets_go(&bot).err());
            // What is on its way out goes whole.
            let record = app.record_of(&bot).filter(|record| !record.state.goes());
            let left = record.map(|record| app.records.left_behind(record));
            for generation in left.and_then(Result::ok).unwrap_or_default() {
                match app.sweep_out(&bot, generation).await {
                    Ok(()) => break,
                    // Its session ends in its own time.
                    Err(No::StillRuns) => {}
                    Err(no) => stays.push(no),
                }
            }
            if app.sweep.is_some() {
                break;
            }
        }
        if app.sweep.is_none()
            && let Some(path) = app.records.outlived(SystemTime::now())
        {
            let remove = app.records.throwing_out(path);
            app.sweep = Some(Sweep {
                bot: None,
                task: tokio::task::spawn_blocking(move || (remove(), Vec::new())),
            });
        }
        for no in stays {
            let line = format!("something a bot from the app left behind stays for now: {no}");
            if self
                .app
                .as_mut()
                .is_some_and(|app| app.told_stays.insert(line.clone()))
            {
                self.say(line);
            }
        }
    }

    /// Goes on for a little while with what waits: the bots that are to come up, each started beside the
    /// node, what bots left behind, and one removal that was cut short, another each time.
    pub async fn go_on(&mut self) {
        self.bring_up_waiting().await;
        self.sweep().await;
        let Some(app) = &mut self.app else { return };
        let unfinished = app.unfinished();
        let next = unfinished.iter().find(|bot| **bot > app.went_on_with);
        let Some(bot) = next.or(unfinished.first()).cloned() else {
            return;
        };
        app.went_on_with.clone_from(&bot);
        let limit = Limit::of(GO_ON_FOR);
        if self.away(&bot, Duration::ZERO, limit).await.is_ok() {
            self.refused.retain(|refusal| refusal.bot != bot);
            let told = "the removal of it that was cut short is done";
            self.say(format!("bot {bot}, from the app: {told}"));
        }
    }

    /// Goes on with each removal a stop cut short, waiting for no session. What stays is refused, with
    /// why, and what is gone is told in a warning.
    pub(crate) async fn finish(&mut self, unfinished: Vec<String>) {
        for bot in unfinished {
            let limit = Limit::of(GO_ON_FOR);
            match self.away(&bot, Duration::ZERO, limit).await {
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

    /// The record of `bot`, whichever generation it is in.
    fn any_record(&self, bot: &str) -> Result<Record, No> {
        let app = self.app.as_ref().ok_or(No::NoApp)?;
        if self.config.names(bot) {
            return Err(No::InFile);
        }
        let known = app.known.get(bot).ok_or(No::Unknown)?;
        known.record.clone().map_err(No::Unreadable)
    }

    /// The record of `bot`, if a step may go on from it.
    fn record(&self, bot: &str, generation: u32) -> Result<Record, No> {
        let record = self.any_record(bot)?;
        match record.now.generation {
            now if now == generation => Ok(record),
            now => Err(No::OtherGeneration(now)),
        }
    }

    fn save(&mut self, record: Record) -> Result<(), No> {
        self.app.as_mut().ok_or(No::NoApp)?.save(record)
    }

    /// The limit of a step asked for without one.
    fn limit(&self) -> Limit {
        let within = self.app.as_ref().map(|app| app.app().within);
        Limit::within(within.unwrap_or(node_protocol::ANSWER_WITHIN))
    }

    fn runs(&self, bot: &str) -> bool {
        self.running.iter().any(|r| r.id.as_str() == bot)
    }

    /// Brings `bot` to what its record says now: its rule when it runs, itself when it does not.
    async fn settle(&mut self, bot: &str, limit: Limit) {
        // One that is coming up has the places and the program its record says already.
        let up = self.runs(bot) || self.app.as_ref().is_some_and(|app| app.comes(bot));
        let done = if up {
            let mode = self.app.as_ref().and_then(|app| app.mode(bot));
            self.joint.set(&self.broker, &BotId::new(bot), mode)
        } else {
            let room = Room::now(fds::room().left);
            let up = self.bring_up(bot, room, limit).await;
            up.map_err(|no| no.to_string())
        };
        // `bring_up` kept why. A rule that passed `may_publish` never makes the policy refused.
        debug_assert!(done.is_ok() || !up, "{done:?}");
    }

    /// Starts `bot` as its record says, and remembers why when it does not start. While it is not known
    /// where the home's hidden files lead it waits, and so does one whose start is cut: [`Node::go_on`]
    /// brings them up. One that is being started already is waited for.
    async fn bring_up(&mut self, bot: &str, room: Room, limit: Limit) -> Result<(), No> {
        if let Some(coming) = self.app.as_mut().and_then(|app| app.coming.as_mut())
            && coming.bot == bot
        {
            let let_go = coming.let_go;
            let ended = async {
                coming.end().await;
                Ok(())
            };
            let ended = by(limit.work, ended).await;
            if !let_go {
                ended?;
                return self.take_in().map_or(Ok(()), |(_, up)| up);
            }
            if let Err(no) = ended {
                self.waits(bot, &no);
                return Err(no);
            }
            self.let_go();
        }
        let app = self.app.as_ref().ok_or(No::NoApp)?;
        let looked = match app.is_new(bot) && app.made_in_foldbots(bot) {
            true => self.look_for_new(limit.work).await,
            false => self.look_to_start(bot, limit.work).await,
        };
        if let Err(no) = looked {
            self.waits(bot, &no);
            return Err(no);
        }
        let started = self.started_by(bot, room, limit).await;
        if started.is_ok() {
            self.refused.retain(|refusal| refusal.bot != bot);
        }
        if let Some(known) = self.app.as_mut().and_then(|app| app.known.get_mut(bot)) {
            known.waits = matches!(started, Err(No::TooLong(_)));
            if let Err(no) = &started {
                known.why = no.clone();
            }
        }
        started
    }

    /// Whether `bot` starts wherever the hidden files lead: see [`AppBots::fit`].
    fn needs_no_look(&self, bot: &str) -> bool {
        self.config.wall == Wall::None && self.app.as_ref().is_some_and(|app| !app.is_new(bot))
    }

    /// Learns by `until` where the hidden files lead, as far as the start of `bot` needs it.
    async fn look_to_start(&mut self, bot: &str, until: Instant) -> Result<(), No> {
        if self.needs_no_look(bot) {
            return Ok(());
        }
        let made = self
            .app
            .as_ref()
            .is_some_and(|app| app.made_in_foldbots(bot));
        self.look(until).await?;
        match self.knows_links() {
            // The owner may have made a link to it since, so a look that goes on is waited for.
            Err(_) if made => self.app.as_mut().ok_or(No::NoApp)?.linked_so_far(),
            known => known?,
        }
        Ok(())
    }

    /// Has `bot` wait for a look, since `no`.
    fn waits(&mut self, bot: &str, no: &No) {
        if let Some(known) = self.app.as_mut().and_then(|app| app.known.get_mut(bot)) {
            known.waits = true;
            known.why = no.clone();
        }
    }

    /// Whether it is known where the home's hidden files lead.
    fn knows_links(&self) -> Result<(), No> {
        let app = self.app.as_ref().ok_or(No::NoApp)?;
        match &*app.linked {
            Ok(_) => Ok(()),
            Err(why) => Err(No::NotStarted(crate::folders::unseen(why))),
        }
    }

    /// Brings up the bots from the app that their records say run, once the file's bots do. When it is not
    /// known soon where the home's hidden files lead, they wait beside the node.
    pub(crate) async fn start_app(&mut self, room: Room) {
        self.say_what_is_searched();
        let Some(app) = &self.app else { return };
        let (mut all, at_start) = (app.to_start.clone(), app.app().looks.at_start);
        // One that needs no look does not wait behind one that does.
        all.sort_by_key(|bot| !self.needs_no_look(bot));
        for (up, bot) in all.iter().enumerate() {
            // A start may last longer than what a look found is good for.
            let looked = self.look_to_start(bot, Instant::now() + at_start).await;
            if let Err(no) = looked {
                // Those the node need not wait for come up beside it ([`Node::go_on`]).
                all[up..].iter().for_each(|bot| self.holds_back(bot, &no));
                return self.say_who_waits(&no);
            }
            let started = self.start_of(bot, room).await;
            let _ = self.arrived(bot, started);
        }
    }

    /// Has `bot` wait for a look at a start: nothing an earlier run left there starts meanwhile.
    fn holds_back(&mut self, bot: &str, no: &No) {
        self.waits(bot, no);
        if !self.config.names(bot)
            && let Err(why) = bot::clear(&self.config.run.path().join(bot))
        {
            let reason = format!("its files from an earlier run stay: {why}");
            self.refuse(bot, reason);
        }
    }

    /// Says once in a while that bots wait, and for what.
    fn say_who_waits(&mut self, no: &No) {
        self.say(match no {
            No::TooLong(_) => "the bots from the app wait: the node still looks for where the home's hidden \
                               files lead, and starts them by itself when it knows"
                .into(),
            no => format!(
                "the bots from the app that are not up wait, and the node looks again by itself in a while: \
                 {no}"
            ),
        });
    }

    /// The start of `bot` as a start of the node makes it, by what the last look found. It needs nothing of
    /// the node from here on, and ends by [`App::up_within`]. One that fails leaves the engine nothing of the
    /// bot to start.
    fn start_of(
        &mut self,
        bot: &str,
        room: Room,
    ) -> impl Future<Output = Started> + Send + 'static + use<E> {
        let within = self.app.as_ref().map(|app| app.app().up_within);
        let start = self.starts(bot, room);
        // Under a name the file has, what is in `run` is the file's bot's.
        let own = !self.config.names(bot);
        let (config, engine, bot) = (self.config.clone(), self.engine.clone(), bot.to_owned());
        async move {
            let started = match start {
                Ok(start) => by(Instant::now() + within.unwrap_or_default(), start).await,
                Err(no) => Err(no),
            };
            let no = match started {
                Ok(running) => return Ok(running),
                Err(no) => no,
            };
            let left = match own {
                true => {
                    let left = crate::withdraw_one(config.run.path(), &bot, engine.as_ref());
                    let left = tokio::time::timeout(ENGINE_SETTLES, left).await;
                    left.unwrap_or_else(|_| Some(crate::MAY_STAY_REGISTERED.into()))
                }
                false => None,
            };
            Err(Down { no, left })
        }
    }

    /// Takes in how the start of `bot` ended: it runs, or it is refused, and told so.
    fn arrived(&mut self, bot: &str, started: Started) -> Result<(), No> {
        let known = self.app.as_mut().and_then(|app| app.known.get_mut(bot));
        let Down { no, left } = match started {
            Ok(running) => {
                if let Some(known) = known {
                    known.waits = false;
                }
                self.refused.retain(|refusal| refusal.bot != bot);
                self.running.push(running);
                return Ok(());
            }
            Err(down) => down,
        };
        let mut reason = no.to_string();
        reason.extend(left.map(|left| format!("; {left}")));
        let cut = matches!(no, No::TooLong(_));
        let why = match no {
            // It had its time, and nothing starts it again by itself.
            No::NotStarted(_) | No::TooLong(_) => No::NotStarted(reason.clone()),
            no => no,
        };
        if let Some(known) = known {
            known.waits = false;
            known.why = why.clone();
            if cut {
                known.unsettled = Some(Instant::now() + ENGINE_SETTLES);
            }
        }
        self.refuse(bot, reason);
        Err(why)
    }

    /// Takes in the start beside the node, if it ended while somebody waited for it.
    fn take_in(&mut self) -> Option<(String, Result<(), No>)> {
        let coming = &mut self.app.as_mut()?.coming;
        let ended = coming.as_mut()?.ended.take()?;
        let bot = std::mem::take(&mut coming.take()?.bot);
        let up = self.arrived(&bot, ended);
        Some((bot, up))
    }

    /// Whether the start beside the node that ended was one a step had let go. What it wrote until then
    /// goes, and nobody is told: the step said how the bot stands.
    fn let_go(&mut self) -> bool {
        let Some(app) = &mut self.app else {
            return false;
        };
        let ended = |coming: &mut Coming| coming.let_go && coming.ended.is_some();
        let Some(coming) = app.coming.take_if(ended) else {
            return false;
        };
        if let Err(why) = bot::clear(&self.config.run.path().join(&coming.bot)) {
            let bot = &coming.bot;
            self.say(format!("bot {bot}, from the app: files of it stay: {why}"));
        }
        true
    }

    /// Ends when a start that went on beside the node has ended, for [`Node::go_on`] to take in. Never
    /// while there is none. Dropped before, nothing is lost.
    pub async fn arrival(&mut self) {
        match self.app.as_mut().and_then(|app| app.coming.as_mut()) {
            Some(coming) => coming.end().await,
            None => std::future::pending().await,
        }
    }

    fn refuse(&mut self, bot: &str, reason: String) {
        let refusal = refusal(&self.config, bot, reason);
        self.refused.retain(|old| old.bot != refusal.bot);
        self.refused.push(refusal);
    }

    /// Starts the next bot that waits beside the node, once it is known where the home's hidden files lead
    /// and the one before it has ended. It waits for neither.
    async fn bring_up_waiting(&mut self) {
        let Some(app) = &mut self.app else { return };
        if let Some(coming) = &mut app.coming {
            if coming.ended.is_none() && !coming.task.is_finished() {
                return;
            }
            coming.end().await;
            if !self.let_go()
                && let Some((bot, up)) = self.take_in()
            {
                self.say_how(&bot, up.is_ok());
            }
        }
        let Some(app) = &self.app else { return };
        let waiting = app.waiting();
        let Some(mut bot) = waiting.first().cloned() else {
            return;
        };
        if let Some(free) = waiting.iter().find(|bot| self.needs_no_look(bot)) {
            return self.start_beside(free.clone());
        }
        let Some(app) = &mut self.app else { return };
        let Some(found) = app.links(&self.config).ready() else {
            return self.say_who_waits(&late());
        };
        app.linked = found;
        if let Err(no) = self.knows_links() {
            // Each goes on waiting, and stands by that, but for those whose folder the node made.
            let Some(app) = &mut self.app else { return };
            let (made, others): (Vec<_>, Vec<_>) = waiting
                .into_iter()
                .partition(|bot| app.made_in_foldbots(bot));
            app.linked_so_far();
            others.iter().for_each(|bot| self.waits(bot, &no));
            if !others.is_empty() {
                self.say_who_waits(&no);
            }
            match made.into_iter().next() {
                Some(first) => bot = first,
                None => return,
            }
        }
        self.start_beside(bot);
    }

    /// Starts `bot` beside the node.
    fn start_beside(&mut self, bot: String) {
        let start = self.start_of(&bot, Room::now(fds::room().left));
        let Some(app) = &mut self.app else { return };
        if let Some(known) = app.known.get_mut(&bot) {
            known.why = No::TooLong("the node still starts it".into());
        }
        app.coming = Some(Coming {
            bot,
            task: tokio::spawn(start),
            ended: None,
            let_go: false,
        });
    }

    /// Says how the start of `bot` that went on beside the node ended.
    fn say_how(&mut self, bot: &str, up: bool) {
        let running = self.running.iter().find(|r| up && r.id.as_str() == bot);
        let line = match (running, self.refused.last()) {
            (Some(running), _) => running.how(),
            (None, Some(no)) => format!("bot {}: refused: {}", no.bot, no.reason),
            (None, None) => return,
        };
        self.say(line);
    }

    /// Starts `bot` by `limit`.
    async fn started_by(&mut self, bot: &str, room: Room, limit: Limit) -> Result<(), No> {
        let start = self.starts(bot, room)?;
        let started = by(limit.work, start).await;
        if matches!(started, Err(No::TooLong(_))) {
            // Its exit closed with the step. Without its program the engine has nothing to start, and
            // it may still take the registration nobody waits for.
            if let Some(known) = self.app.as_mut().and_then(|app| app.known.get_mut(bot)) {
                known.unsettled = Some(Instant::now() + ENGINE_SETTLES);
            }
            let _ = by(limit.end, self.take_down(bot)).await;
        }
        self.running.push(started?);
        Ok(())
    }

    /// The start of `bot`, judged here. It needs nothing of the node from here on. Dropped before it
    /// ends, it leaves what a kill there would.
    fn starts(
        &mut self,
        bot: &str,
        mut room: Room,
    ) -> Result<impl Future<Output = Result<bot::Running, No>> + Send + 'static + use<E>, No> {
        let app = self.app.as_mut().ok_or(No::NoApp)?;
        let made = app.made(bot);
        let bot = app.judged(&self.config, bot)?;
        if let Some(why) = &self.no_engine {
            return Err(No::NotStarted(why.clone()));
        }
        // Each bot that runs, or is coming up, may still take its worst case of what is there now.
        let share = crate::per_bot(self.engine.as_ref());
        let others = self.running.len() + usize::from(app.coming.is_some());
        if !(0..=others).all(|_| room.take(share)) {
            return Err(No::Full(room.lacks(share)));
        }
        self.joint
            .set(&self.broker, &bot.id, app.mode(bot.id.as_str()))
            .map_err(No::Refused)?;
        let steps = app.app().steps.clone();
        let (config, engine) = (self.config.clone(), self.engine.clone());
        let (credential, broker) = (self.credential.clone(), self.broker.clone());
        Ok(async move {
            let run = config.run.path();
            let listed = engine.registered().await.map_err(|_| {
                No::NotStarted("the engine's registrations cannot be listed".into())
            })?;
            if let Some(why) = another_program(run, &listed, &bot.id) {
                return Err(No::NotStarted(why));
            }
            let folder = bot::folder(run, bot.id.as_str()).map_err(No::NotStarted)?;
            steps.done();
            let engine = engine.as_ref();
            let started = bot::start(&bot, &folder, &config, credential, broker, engine, &steps);
            match started.await {
                Ok(running) => Ok(running),
                Err(failed) => {
                    let why = crate::undo(run, &bot, &folder, engine, failed.why).await;
                    // What the launcher looks at that differs from bot to bot is the owner's folder.
                    Err(match failed.checked && !made {
                        true => No::Folder(Unfit::cannot_work(why)),
                        false => No::NotStarted(why),
                    })
                }
            }
        })
    }

    /// Ends `bot`'s work and leaves the engine nothing of it to start.
    async fn take_down(&mut self, bot: &str) -> Result<(), No> {
        let Some(app) = self.app.as_mut() else {
            return Ok(());
        };
        let steps = app.app().steps.clone();
        self.running.retain(|running| running.id.as_str() != bot);
        // Said before anything is waited for: a step with no time left is dropped at its first wait.
        if let Some(known) = app.known.get_mut(bot) {
            known.why = No::Stopped;
            known.waits = false;
        }
        if let Some(coming) = app.coming.as_mut().filter(|coming| coming.bot == bot) {
            coming.task.abort();
            coming.let_go = true;
            let settled = app.known.get(bot).and_then(|known| known.unsettled);
            let mut settles = |at| {
                if let Some(known) = app.known.get_mut(bot) {
                    known.unsettled = at;
                }
            };
            // The engine may still take a registration.
            settles(Some(Instant::now() + ENGINE_SETTLES));
            bot::clear(&self.config.run.path().join(bot)).map_err(No::Stays)?;
            // Once it is gone nothing writes a program again. Until then it stays the one that comes, so
            // no other start of the bot begins, and whoever sees it go clears what it left.
            if coming.ended.is_some() || (&mut coming.task).await.is_ok() {
                settles(settled);
            } else {
                settles(Some(Instant::now() + ENGINE_SETTLES));
            }
            app.coming = None;
        }
        self.refused.retain(|refusal| refusal.bot != bot);
        let id = BotId::new(bot);
        // Refused only when the owner's file, with what it says of this name uncovered, would be.
        // Then the rule stays, and gives nothing: the bot has no exit.
        let _ = self.joint.set(&self.broker, &id, None);
        let run = self.config.run.path();
        let folder = run.join(bot);
        bot::clear(&folder).map_err(No::Stays)?;
        steps.done();
        let start = ProviderStart {
            program: bot::program(run, bot),
        };
        let listed = self.engine.registered().await.map_err(|_| {
            let why = "the engine's registrations cannot be listed, so it may still be registered";
            No::Stays(why.into())
        })?;
        if listed.iter().any(|(b, s)| *b == id && *s == start) {
            self.engine
                .unregister(&id, &start)
                .await
                .map_err(|_| No::Stays("the engine refused to withdraw its registration".into()))?;
            steps.done();
        }
        // One that holds something of the owner's stays.
        let _ = std::fs::remove_dir(&folder);
        steps.done();
        Ok(())
    }

    /// Removes everything of `bot` that is the node's, its record last. Under a name the file has, what
    /// runs, is registered and is in `run` is the file's bot's, and stays.
    async fn away(&mut self, bot: &str, wait: Duration, limit: Limit) -> Result<(), No> {
        if !self.config.names(bot) {
            by(limit.end, self.take_down(bot)).await?;
        }
        let app = self.app.as_mut().ok_or(No::NoApp)?;
        let sweep = app.sweep.as_ref();
        if sweep.is_some_and(|sweep| sweep.bot.as_deref() == Some(bot)) {
            // What stays of it is met again below.
            if let Err(no @ No::TooLong(_)) = self.swept(limit.end).await {
                return Err(no);
            }
        }
        let app = self.app.as_mut().ok_or(No::NoApp)?;
        let known = app.known.get_mut(bot).ok_or(No::Unknown)?;
        let record = known.record.clone().map_err(No::Unreadable)?;
        if known.unsettled.is_some_and(|until| Instant::now() < until) {
            let why = "the engine may still take the registration it was asked for";
            return Err(No::Stays(why.into()));
        }
        if let Some(removal) = known.removal.take() {
            return self.removed(record, removal, limit).await;
        }
        // Held until the places are gone, so no session starts in them meanwhile: nor in those of a folder
        // it was in before.
        let mut held = Vec::new();
        let until = Instant::now() + wait.min(limit.left());
        let mut generations = app.records.generations(bot).map_err(No::Stays)?;
        if !generations.contains(&record.now.generation) {
            generations.push(record.now.generation);
        }
        for generation in generations {
            let private = app.app().own(bot, generation).join("private");
            let left = until.saturating_duration_since(Instant::now());
            held.extend(no_session(&private, left).await?);
        }
        // A session may have begun after `ran` was written, and what shows it goes with the places.
        if record.state == (State::Undoing { ran: false }) && app.records.may_have_run(&record) {
            let state = State::Undoing { ran: true };
            app.save(Record {
                state,
                ..record.clone()
            })?;
        }
        let was_for_good = !matches!(record.state, State::Undoing { .. });
        let remove = app.records.removal(bot, was_for_good);
        let removal = tokio::task::spawn_blocking(move || (remove(), held));
        self.removed(record, removal, limit).await
    }

    /// Waits for `removal`, of the places of the bot of `record`, and then removes what is left of it:
    /// the folder the node made for one that never was for good, if it is empty, and its record. Cut,
    /// the removal goes on, and the next step waits for it.
    async fn removed(
        &mut self,
        record: Record,
        mut removal: Removal,
        limit: Limit,
    ) -> Result<(), No> {
        let bot = &record.bot;
        let ended = timeout_at(limit.end.into(), &mut removal).await;
        let app = self.app.as_mut().ok_or(No::NoApp)?;
        let Ok(ended) = ended else {
            if let Some(known) = app.known.get_mut(bot) {
                known.removal = Some(removal);
            }
            let why = "what it left in its own folders is still being removed";
            return Err(No::TooLong(why.into()));
        };
        // The lock is held until the record is gone too.
        let (done, _held) = ended.map_err(|e| No::Stays(e.to_string()))?;
        done.map_err(No::Stays)?;
        let mut stays = None;
        if record.now.made && matches!(record.state, State::Undoing { .. }) {
            let ground = app.ground(&self.config, bot);
            let path = app.app().relative(&record.now.folder);
            let gone = ground.is_ok_and(|ground| path.is_some_and(|path| ground.remove(&path)));
            app.app().steps.done();
            stays = (!gone).then(|| record.now.folder.clone());
        }
        app.records.remove(bot).map_err(No::Stays)?;
        app.known.remove(bot);
        if let Some(folder) = stays {
            self.say(format!(
                "bot {bot}, from the app, was taken back, and the folder made for it stays, for there \
                 is something in it: {folder}"
            ));
        }
        Ok(())
    }
}

/// The look for the home's links did not end in the time of a step.
pub(crate) fn late() -> No {
    No::TooLong("the node still looks for where the home's hidden files lead".into())
}

/// What `links` knows by `until`.
async fn look(links: &Links, until: Instant) -> Result<Option<Arc<Found>>, String> {
    let links = links.clone();
    let looked = tokio::task::spawn_blocking(move || links.by(until)).await;
    looked.map_err(|e| e.to_string())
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
