//! The computer over the node service's socket: [`Computer`] in the lines of [`node_protocol`].
//!
//! The node holds what confines a bot, and this end asks it. What each of its answers comes to here is
//! the page "For whoever joins this to the port of the app's service" of that crate, and its numbers are
//! the ones named below.
//!
//! - **The node is near once it was told what is this service's own** (rules 1 and 2). One connection is
//!   for that alone: `forbid` goes on it first, and only its `done` makes the computer near. The connection
//!   then stays open and idle. The node forgets what is forbidden when it stops, and that connection ends
//!   with it, so its end takes the computer away until the next `done`.
//! - **Every other question has a connection of its own**, so a slow one holds up no other. Those about one
//!   bot go one after another, also when nobody waits for the first any more: the node could otherwise come
//!   to a `make` that was given up after the `take back` that is to undo it.
//! - **What the node says and the port has no word for** goes to the terminal, as the node's word with the
//!   bot's id, once for as long as the node stays near. Why is on the node's own terminal, which may name the
//!   owner's folders. This one names none.

use crate::computer::{
    Asked, Away, BotAt, Cannot, Computer, Made, Make, NotChanged, NotMade, Standing, State,
};
use crate::making::say;
use client_contract::{
    Ability, BotId, FolderChoice, FolderEntry, FolderName, FolderPath, FolderProblem, FolderState,
    FoldersRead, List, Publishes, ReadFolders,
};
use node_protocol::{
    ANSWER_MAX, ANSWER_WITHIN, Answer, Choice, FolderIs, GENERATION_MAX, No, Question,
};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::{Mutex as Turn, Notify, Semaphore, watch};
use tokio::time::{Instant, sleep, sleep_until, timeout};

/// Where the node service of this computer is, as its own file says.
#[derive(Clone, Debug)]
pub struct NodeAt {
    /// Its socket for the bots of the app.
    pub socket: PathBuf,
    /// The owner's home, where those bots' folders are, with every link in it followed.
    pub home: PathBuf,
    /// Places no bot may have, besides those this crate knows to be the service's own: what the engine
    /// keeps.
    pub closed: Vec<PathBuf>,
}

/// How long the node is waited for past the time it has to answer in.
const GRACE: Duration = Duration::from_secs(1);

/// How long it may take to connect, and to write a question.
const REACH_WITHIN: Duration = Duration::from_secs(5);

/// The first wait before a node that is away is looked for again, twice as long each time up to the last.
const FIRST_WAIT: Duration = Duration::from_millis(100);
const LAST_WAIT: Duration = Duration::from_secs(1);

/// How often a bot that did not start may be asked for: the node makes it and undoes it each time.
const NOT_STARTED_EVERY: Duration = Duration::from_secs(2);

/// How many reads of folders, and how many other questions, are open at once. With the one that stays open
/// they are fewer than [`node_protocol::CONNECTIONS_MAX`].
const READS: usize = 4;
const STEPS: usize = 8;

/// The node service as the computer the bots work on.
pub struct Node {
    link: Arc<Link>,
    watching: tokio::task::JoinHandle<()>,
}

impl Drop for Node {
    fn drop(&mut self) {
        self.watching.abort();
    }
}

impl Node {
    /// Looks for the node at `at` from here on, for a service whose own places are `own`. Call it in a
    /// runtime.
    pub fn new(at: NodeAt, own: Vec<PathBuf>) -> Self {
        let mut places: Vec<PathBuf> = Vec::new();
        for place in own.into_iter().chain(at.closed) {
            if !places.contains(&place) {
                places.push(place);
            }
        }
        let link = Arc::new(Link {
            socket: at.socket,
            home: at.home,
            near: watch::Sender::new(false),
            again: Notify::new(),
            reads: Semaphore::new(READS),
            steps: Semaphore::new(STEPS),
            turns: Mutex::default(),
            told: Mutex::default(),
        });
        let watching = tokio::spawn(watch_it(link.clone(), places));
        Self { link, watching }
    }
}

struct Link {
    socket: PathBuf,
    home: PathBuf,
    near: watch::Sender<bool>,
    /// The node said that it was not told what is forbidden.
    again: Notify,
    reads: Semaphore,
    steps: Semaphore,
    /// One for each bot that is asked about now.
    turns: Mutex<HashMap<BotId, Arc<Turn<()>>>>,
    /// What the terminal was told since the node came near.
    told: Mutex<HashSet<String>>,
}

/// Tells each node that comes what is forbidden, and says whether one is near.
async fn watch_it(link: Arc<Link>, places: Vec<PathBuf>) {
    let named = places.iter().map(|place| place.to_str().map(str::to_owned));
    let Some(places) = named.collect::<Option<Vec<_>>>() else {
        tell(
            "a folder of this service's own has a name that is not Unicode text, and the node service \
             cannot be told to keep the bots from it. No bot can be made from the app",
        );
        return;
    };
    let mut wait = FIRST_WAIT;
    let mut said = String::new();
    loop {
        let forbid = Question::Forbid {
            places: places.clone(),
        };
        let why = match Line::open(&link.socket).await {
            Err(e) => format!("it does not answer at its socket ({})", e.kind()),
            Ok(mut line) => match line.ask(&forbid).await {
                Ok(Answer::Done) => {
                    if !said.is_empty() {
                        said.clear();
                        tell("the node service is there again");
                    }
                    wait = FIRST_WAIT;
                    lock(&link.told).clear();
                    // A word of before this node was told, which would take it away again.
                    timeout(Duration::ZERO, link.again.notified()).await.ok();
                    link.near.send_replace(true);
                    tokio::select! {
                        () = line.ended() => {}
                        () = link.again.notified() => {}
                    }
                    link.near.send_replace(false);
                    continue;
                }
                Ok(Answer::No { why }) => format!(
                    "it does not take the folders of this service that no bot may have (`{}`)",
                    word(&why)
                ),
                Ok(_) => "it says what this service does not know".to_owned(),
                Err(Away) => "it does not answer".to_owned(),
            },
        };
        if why != said {
            tell(&format!(
                "no bot can be made from the app until the node service answers: {why}"
            ));
            said = why;
        }
        sleep(wait).await;
        wait = (wait * 2).min(LAST_WAIT);
    }
}

/// Tells the owner's terminal of the node.
fn tell(what: &str) {
    eprintln!("foldbots-central: {what}");
}

/// One connection to the node.
struct Line(BufReader<UnixStream>);

impl Line {
    /// Connects to a node of this user's alone: what is asked decides who confines a bot.
    async fn open(socket: &Path) -> io::Result<Self> {
        let stream = timeout(REACH_WITHIN, UnixStream::connect(socket)).await??;
        if stream.peer_cred()?.uid() != rustix::process::geteuid().as_raw() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(Self(BufReader::new(stream)))
    }

    async fn ask(&mut self, question: &Question) -> Result<Answer, Away> {
        let mut line = serde_json::to_vec(question).map_err(|_| Away)?;
        line.push(b'\n');
        let written = timeout(REACH_WITHIN, self.0.get_mut().write_all(&line)).await;
        written.map_err(|_| Away)?.map_err(|_| Away)?;
        let mut answer = Vec::new();
        let most = ANSWER_MAX as u64 + 1;
        let mut bounded = (&mut self.0).take(most);
        let read = bounded.read_until(b'\n', &mut answer);
        let read = timeout(ANSWER_WITHIN + GRACE, read).await;
        read.map_err(|_| Away)?.map_err(|_| Away)?;
        // One that is cut, by the bound or by the node's end, is no answer.
        let whole = answer.strip_suffix(b"\n").ok_or(Away)?;
        serde_json::from_slice(whole).map_err(|_| {
            tell("the node service says what this service does not know. Are the two of one version?");
            Away
        })
    }

    /// Ends when the node does. It says nothing by itself.
    async fn ended(&mut self) {
        self.0.fill_buf().await.ok();
    }
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The node's own word for `no`.
fn word(no: &No) -> String {
    let no = serde_json::to_value(no).unwrap_or_default();
    no["no"].as_str().unwrap_or_default().to_owned()
}

/// What a refusal is at every question: that the computer is away for now, or `None` for one that says
/// something of the question.
fn is_away(no: &No) -> bool {
    matches!(
        no,
        No::TooLong | No::Unfinished | No::ForbidFirst | No::NotStarted | No::NoApp
    )
}

impl Link {
    /// Asks on a connection of its own. Nothing is asked of a node that was not told what is forbidden.
    async fn ask(&self, room: &Semaphore, question: &Question) -> Result<Answer, Away> {
        let _room = room.acquire().await.map_err(|_| Away)?;
        if !*self.near.borrow() {
            return Err(Away);
        }
        let mut line = Line::open(&self.socket).await.map_err(|_| Away)?;
        let answer = line.ask(question).await?;
        if matches!(
            answer,
            Answer::No {
                why: No::ForbidFirst
            }
        ) {
            self.again.notify_one();
        }
        Ok(answer)
    }

    /// Asks about `bot` once every question about it before this one is over.
    async fn step(self: Arc<Self>, bot: BotId, question: Question) -> Result<Answer, Away> {
        let turn = {
            let mut turns = lock(&self.turns);
            turns.retain(|_, turn| Arc::strong_count(turn) > 1);
            turns.entry(bot).or_default().clone()
        };
        let turn = turn.lock_owned().await;
        // On a task of its own: whoever waits may give up, and the node goes on.
        let asking = tokio::spawn(async move {
            let _turn = turn;
            self.ask(&self.steps, &question).await
        });
        asking.await.unwrap_or(Err(Away))
    }

    /// Tells the terminal the node's word about `bot`, once while the node is near.
    fn say(&self, bot: &BotId, to: &str, no: &No) {
        let word = word(no);
        if lock(&self.told).insert(format!("{} {to} {word}", bot.0)) {
            say(
                bot,
                &format!("the node service answers `{word}` to `{to}`. Its own terminal says more"),
            );
        }
    }

    async fn list(&self) -> Result<Vec<Standing>, Away> {
        let bots = match self.ask(&self.steps, &Question::List).await? {
            Answer::Bots { bots } => bots,
            _ => return Err(Away),
        };
        let standing = bots.into_iter().filter_map(|bot| {
            let id = BotId(bot.bot);
            let Some(recorded) = bot.recorded else {
                // Left out in silence, it would be told as one the computer does not have.
                self.say(&id, "list", &No::Unreadable);
                return None;
            };
            Some(Standing {
                at: BotAt {
                    bot: id,
                    generation: recorded.generation.into(),
                },
                state: state(recorded.state),
            })
        });
        Ok(standing.collect())
    }

    async fn make(self: Arc<Self>, make: Make) -> Result<Result<Made, NotMade>, Away> {
        let bot = make.at.bot.clone();
        let cannot = NotMade::Folder {
            problem: FolderProblem::CannotWork,
            bot: None,
        };
        let (Some(at), Some(folder), Some(publishes)) = (
            self.at(&make.at, "make"),
            choice(make.folder),
            publishes(&make.publishes),
        ) else {
            return Ok(Err(cannot));
        };
        let back = Question::TakeBack(at.clone());
        let question = Question::Make {
            at,
            folder,
            publishes,
        };
        let begun = Instant::now();
        let no = match self.clone().step(bot.clone(), question).await? {
            Answer::Placed(placed) => return self.placed(&bot, placed.folder).map(Ok),
            Answer::No { why } => why,
            _ => return Err(Away),
        };
        Ok(Err(match no {
            No::NotStarted => {
                self.say(&bot, "make", &no);
                sleep_until(begun + NOT_STARTED_EVERY).await;
                return Err(Away);
            }
            No::NoApp => {
                self.say(&bot, "make", &no);
                return Err(Away);
            }
            no if is_away(&no) => return Err(Away),
            // What is left of an earlier try, which was cut or could not be undone at once. The node goes on
            // with it now, and makes the bot once it is gone.
            No::InState {
                state: node_protocol::State::Undoing,
            } => {
                self.step(bot, back).await.ok();
                return Err(Away);
            }
            No::InState { state: is } => NotMade::IsThere(state(is)),
            // Neither says in which state it is, and one made up would have it stopped, or undone.
            No::OtherSettings | No::OtherGeneration { .. } => {
                let has = self.list().await?;
                let has = has.into_iter().find(|has| has.at.bot == bot);
                NotMade::IsThere(has.ok_or(Away)?.state)
            }
            No::Folder { problem: why, bot } => NotMade::Folder {
                problem: problem(why),
                bot: bot.map(BotId),
            },
            No::LoginMayNotPublish => NotMade::LoginMayNotPublish,
            No::Full => NotMade::Full,
            no => {
                self.say(&bot, "make", &no);
                cannot
            }
        }))
    }

    /// The folder of a bot the node made, as it goes to every client.
    fn placed(&self, bot: &BotId, folder: String) -> Result<Made, Away> {
        // A real path that lost its first `/` has the shape of one from the home on.
        if folder.is_empty() || Path::new("/").join(&folder).starts_with(&self.home) {
            say(
                bot,
                "the node service made it in what is no folder of the home by its answer, so nobody is \
                 told of it",
            );
            return Err(Away);
        }
        Ok(Made {
            folder: FolderPath(folder),
        })
    }

    async fn folders(&self, read: ReadFolders) -> Result<Result<FoldersRead, FolderProblem>, Away> {
        let question = Question::Folders {
            path: read.path.map(|path| path.0),
            after: read.after.map(|after| after.0),
        };
        match self.ask(&self.reads, &question).await? {
            Answer::Folders { folders, more } => {
                let folders = folders.into_iter().map(entry).collect();
                let folders = List::new(folders).map_err(|_| Away)?;
                Ok(Ok(FoldersRead { folders, more }))
            }
            Answer::No { why } if is_away(&why) => Err(Away),
            Answer::No {
                why: No::Folder { problem: why, .. },
            } => Ok(Err(problem(why))),
            Answer::No { why } => {
                let word = word(&why);
                if lock(&self.told).insert(format!("folders {word}")) {
                    tell(&format!(
                        "the node service answers `{word}` to `folders`. Its own terminal says more"
                    ));
                }
                Ok(Err(FolderProblem::CannotWork))
            }
            _ => Err(Away),
        }
    }

    /// `keep`, `takeBack`, `stop` and `forget`.
    async fn does(
        self: Arc<Self>,
        at: BotAt,
        to: &'static str,
        ask: fn(node_protocol::BotAt) -> Question,
    ) -> Result<Result<(), Cannot>, Away> {
        let bot = at.bot.clone();
        let Some(at) = self.at(&at, to) else {
            return Ok(Err(Cannot));
        };
        match self.clone().step(bot.clone(), ask(at)).await? {
            Answer::Done => Ok(Ok(())),
            Answer::No { why } if is_away(&why) => {
                if matches!(why, No::NotStarted | No::NoApp) {
                    self.say(&bot, to, &why);
                }
                Err(Away)
            }
            Answer::No { why } => {
                self.say(&bot, to, &why);
                Ok(Err(Cannot))
            }
            _ => Err(Away),
        }
    }

    async fn change(
        self: Arc<Self>,
        at: BotAt,
        publishes: Option<node_protocol::Publishes>,
    ) -> Result<Result<(), NotChanged>, Away> {
        let bot = at.bot.clone();
        let (Some(at), Some(publishes)) = (self.at(&at, "change"), publishes) else {
            return Ok(Err(NotChanged::Cannot));
        };
        let question = Question::Change {
            at,
            folder: None,
            publishes: Some(publishes),
        };
        match self.clone().step(bot.clone(), question).await? {
            Answer::Placed(_) => Ok(Ok(())),
            Answer::No {
                why: No::LoginMayNotPublish,
            } => Ok(Err(NotChanged::LoginMayNotPublish)),
            Answer::No { why } if is_away(&why) => Err(Away),
            // Whoever asks has it kept first, and asks again.
            Answer::No {
                why: No::InState { .. },
            } => Ok(Err(NotChanged::Cannot)),
            Answer::No { why } => {
                self.say(&bot, "change", &why);
                Ok(Err(NotChanged::Cannot))
            }
            _ => Err(Away),
        }
    }

    async fn go_to(self: Arc<Self>, to: Make) -> Result<Result<Made, NotChanged>, Away> {
        let bot = to.at.bot.clone();
        let (Some(at), Some(folder), Some(publishes)) = (
            self.at(&to.at, "change"),
            choice(to.folder),
            publishes(&to.publishes),
        ) else {
            return Ok(Err(NotChanged::Cannot));
        };
        let question = Question::Change {
            at,
            folder: Some(folder),
            publishes: Some(publishes),
        };
        let begun = Instant::now();
        let no = match self.clone().step(bot.clone(), question).await? {
            Answer::Placed(placed) => return self.placed(&bot, placed.folder).map(Ok),
            Answer::No { why } => why,
            _ => return Err(Away),
        };
        Ok(Err(match no {
            No::NotStarted => {
                self.say(&bot, "change", &no);
                sleep_until(begun + NOT_STARTED_EVERY).await;
                return Err(Away);
            }
            no if is_away(&no) => return Err(Away),
            No::Folder { problem: why, bot } => NotChanged::Folder {
                problem: problem(why),
                bot: bot.map(BotId),
            },
            No::LoginMayNotPublish => NotChanged::LoginMayNotPublish,
            No::Full => NotChanged::Full,
            // Whoever asks has it as it was first, and asks again.
            No::InState { .. } | No::OtherSettings => NotChanged::Cannot,
            no => {
                self.say(&bot, "change", &no);
                NotChanged::Cannot
            }
        }))
    }

    /// `at` as the node counts. One it cannot have is told, and never asked for as another.
    fn at(&self, at: &BotAt, to: &str) -> Option<node_protocol::BotAt> {
        let fits = u32::try_from(at.generation).ok();
        let fits = fits.filter(|generation| (1..=GENERATION_MAX).contains(generation));
        if fits.is_none() && lock(&self.told).insert(format!("{} generation", at.bot.0)) {
            say(
                &at.bot,
                &format!(
                    "its generation, {}, is not one the node service can have, so `{to}` is not asked",
                    at.generation
                ),
            );
        }
        fits.map(|generation| node_protocol::BotAt {
            bot: at.bot.0.clone(),
            generation,
        })
    }
}

fn choice(folder: FolderChoice) -> Option<Choice> {
    Some(match folder {
        FolderChoice::Fresh(fresh) => Choice::Fresh { name: fresh.name.0 },
        FolderChoice::Make(make) => Choice::Make { path: make.path.0 },
        FolderChoice::Use(used) => Choice::Use { path: used.path.0 },
        FolderChoice::Unknown(_) => return None,
    })
}

fn publishes(publishes: &Publishes) -> Option<node_protocol::Publishes> {
    use node_protocol::Publishes as Word;
    Some(match publishes {
        Publishes::AsksAlways => Word::AsksAlways,
        Publishes::AsksToSend => Word::AsksToSend,
        Publishes::OnItsOwn => Word::OnItsOwn,
        Publishes::Unknown(_) => return None,
    })
}

fn state(state: node_protocol::State) -> State {
    use node_protocol::State as Word;
    match state {
        Word::Held => State::Held,
        Word::Kept => State::Kept,
        Word::Changing => State::Changing,
        // One on its way out for good is stopped too, and cannot come back, which the node says by itself.
        Word::Leaving | Word::Forgetting => State::Leaving,
        Word::Undoing => State::Undoing,
    }
}

fn problem(problem: node_protocol::FolderProblem) -> FolderProblem {
    use node_protocol::FolderProblem as Word;
    match problem {
        Word::Missing => FolderProblem::Missing,
        Word::Exists => FolderProblem::Exists,
        Word::TopFolder => FolderProblem::TopFolder,
        Word::TakenByBot => FolderProblem::TakenByBot,
        Word::NotAllowed => FolderProblem::NotAllowed,
        Word::OthersCanWrite => FolderProblem::OthersCanWrite,
        Word::CannotWork => FolderProblem::CannotWork,
    }
}

fn entry(folder: node_protocol::Folder) -> FolderEntry {
    let (state, bot_id) = match folder.is {
        FolderIs::Free => (FolderState::Free, None),
        FolderIs::HoldsBot => (FolderState::HoldsBot, None),
        FolderIs::OpenOnly => (FolderState::OpenOnly, None),
        FolderIs::TakenByBot { bot } => (FolderState::TakenByBot, Some(BotId(bot))),
    };
    FolderEntry {
        name: FolderName(folder.name),
        state,
        git: folder.git,
        bot_id,
    }
}

/// `asked`, as the port has it.
fn boxed<'a, T>(asked: impl Future<Output = Result<T, Away>> + Send + 'a) -> Asked<'a, T> {
    Box::pin(asked)
}

impl Computer for Node {
    /// Whether a bot asks first is for the engine, which is told of each bot.
    fn abilities(&self) -> Vec<Ability> {
        vec![
            Ability::MakeBots,
            Ability::ExistingFolders,
            Ability::EditBots,
            Ability::PauseBots,
            Ability::RemoveBots,
            Ability::AsksFirst,
            Ability::ChangeFolder,
        ]
    }

    fn near(&self) -> watch::Receiver<bool> {
        self.link.near.subscribe()
    }

    fn list(&self) -> Asked<'_, Vec<Standing>> {
        boxed(self.link.list())
    }

    fn folders(&self, read: ReadFolders) -> Asked<'_, Result<FoldersRead, FolderProblem>> {
        boxed(self.link.folders(read))
    }

    fn make(&self, make: Make) -> Asked<'_, Result<Made, NotMade>> {
        boxed(self.link.clone().make(make))
    }

    fn keep(&self, bot: BotAt) -> Asked<'_, Result<(), Cannot>> {
        boxed(self.link.clone().does(bot, "keep", Question::Keep))
    }

    fn take_back(&self, bot: BotAt) -> Asked<'_, Result<(), Cannot>> {
        boxed(self.link.clone().does(bot, "takeBack", Question::TakeBack))
    }

    fn stop(&self, bot: BotAt) -> Asked<'_, Result<(), Cannot>> {
        boxed(self.link.clone().does(bot, "stop", Question::Stop))
    }

    fn change(&self, bot: BotAt, to: Publishes) -> Asked<'_, Result<(), NotChanged>> {
        boxed(self.link.clone().change(bot, publishes(&to)))
    }

    fn go_to(&self, to: Make) -> Asked<'_, Result<Made, NotChanged>> {
        boxed(self.link.clone().go_to(to))
    }

    fn forget(&self, bot: BotAt) -> Asked<'_, Result<(), Cannot>> {
        boxed(self.link.clone().does(bot, "forget", Question::Forget))
    }
}

#[cfg(test)]
mod tests;
