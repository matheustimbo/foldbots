//! A computer the test plays: it makes bots in folders that are only names in memory, keeps what it has
//! while the service stops and starts, and does as the test says when it is asked.
//!
//! What it refuses in each state is what the node refuses, written again here by hand from
//! `crates/service/src/app.rs`, because the service does not depend on the node's crate: `Node::make`,
//! `Node::stop`, `Node::keep`, `Node::take_back`, `Node::change` and `Node::forget`, each a `match` on the state of the bot's record, and
//! `Node::record`, which refuses another generation and a bot that is not there. `Node::undo` writes that the
//! bot is being undone before `Node::away` removes it, so one that `StillRuns` or `Stays` is `Undoing` from
//! then on. A change there is a change here, and one with another folder is asked as the generation after, and
//! taken back as the one before.

use super::client::SECRET;
use super::soon;
use central::computer::{
    Asked, Away, BotAt, Cannot, Computer, Made, Make, NotChanged, NotMade, Standing, State,
};
use client_contract::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::{Notify, watch};

/// What the service asked, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    List,
    Folders,
    Make(BotId),
    Keep(BotId),
    TakeBack(BotId),
    Stop(BotId),
    Change(BotId),
    GoTo(BotId),
    Forget(BotId),
}

/// How it answers `make`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Makes {
    /// Does it, and says so.
    Says,
    /// Does it, and says so once the test makes it say.
    Late,
    /// Does it, and never says so.
    Mute,
    /// Never does it, and never answers.
    Deaf,
}

#[derive(Clone)]
pub struct Tower(Arc<Inner>);

struct Inner {
    abilities: Vec<Ability>,
    near: watch::Sender<bool>,
    state: Mutex<Has>,
    asked: Notify,
    /// The questions somebody waits for the answer of.
    open: AtomicUsize,
}

/// One question, for as long as whoever asked it waits.
struct Open<'a>(&'a AtomicUsize);

impl<'a> Open<'a> {
    fn new(open: &'a AtomicUsize) -> Self {
        open.fetch_add(1, Ordering::SeqCst);
        Self(open)
    }
}

/// How it answers `forget`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Forgets {
    Says,
    /// It lets go of the bot, and never says so.
    Mute,
    /// It does nothing, and never answers.
    Deaf,
}

impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Has {
    asked: Vec<Question>,
    makes: Makes,
    /// `keep`, `take back`, `stop`, `change`, and `forget` are not done, and not answered.
    settles: bool,
    /// The steps that are done, and never answered.
    mute: bool,
    late: bool,
    forgets: Forgets,
    /// It refuses the next change so.
    refuses_change: Option<NotChanged>,
    refuses: VecDeque<NotMade>,
    /// What it undoes does not go: a session of the bot still runs, or a file of it stays.
    sticks: bool,
    /// Those of the owner's home.
    folders: BTreeSet<String>,
    bots: BTreeMap<String, Resident>,
    /// In place of the folder it made, what it says in the answer.
    says_folder: Option<String>,
    /// How it answers the next read of folders.
    says_read: Option<Result<FoldersRead, FolderProblem>>,
}

/// One bot it has.
#[derive(Clone, Debug, PartialEq)]
pub struct Resident {
    pub at: BotAt,
    pub state: State,
    pub folder: String,
    /// The folder was made for the bot.
    pub own: bool,
    pub runs: bool,
    /// It is `Leaving` for good, and cannot come back.
    pub forgetting: bool,
    /// It is `Changing` from what it may no longer do (`No::CannotGoBack`).
    pub no_way_back: bool,
    /// What it publishes by itself, once a change is kept or before.
    pub publishes: Option<Publishes>,
    /// What it goes back to when a change is taken back.
    pub before: Option<Box<Resident>>,
    /// What it was made with. None compares with one the test put there by hand.
    pub with: Option<(FolderChoice, Publishes)>,
}

impl Resident {
    fn new(make: &Make, folder: String, own: bool) -> Self {
        Self {
            at: make.at.clone(),
            state: State::Held,
            folder,
            own,
            runs: true,
            forgetting: false,
            no_way_back: false,
            publishes: Some(make.publishes.clone()),
            before: None,
            with: Some((make.folder.clone(), make.publishes.clone())),
        }
    }
}

impl Default for Tower {
    fn default() -> Self {
        Self::with(&[Ability::MakeBots, Ability::ExistingFolders])
    }
}

impl Tower {
    /// One that can do all that the service does with a bot.
    pub fn whole() -> Self {
        Self::with(&[
            Ability::MakeBots,
            Ability::ExistingFolders,
            Ability::EditBots,
            Ability::PauseBots,
            Ability::RemoveBots,
            Ability::AsksFirst,
            Ability::ChangeFolder,
        ])
    }

    pub fn with(abilities: &[Ability]) -> Self {
        let folders = ["Projetos", "Projetos/cartazes", "Projetos/notas"];
        Self(Arc::new(Inner {
            abilities: abilities.to_vec(),
            near: watch::Sender::new(true),
            state: Mutex::new(Has {
                asked: vec![],
                makes: Makes::Says,
                settles: true,
                mute: false,
                late: false,
                forgets: Forgets::Says,
                refuses_change: None,
                refuses: VecDeque::new(),
                sticks: false,
                folders: folders.map(str::to_owned).into(),
                bots: BTreeMap::new(),
                says_folder: None,
                says_read: None,
            }),
            asked: Notify::new(),
            open: AtomicUsize::new(0),
        }))
    }

    fn has(&self) -> MutexGuard<'_, Has> {
        self.0.state.lock().unwrap_or_else(|e| panic!("{e}"))
    }

    pub fn is_near(&self) -> bool {
        *self.0.near.borrow()
    }

    pub fn go(&self) {
        self.0.near.send_replace(false);
    }

    pub fn come(&self) {
        self.0.near.send_replace(true);
    }

    pub fn makes(&self, makes: Makes) {
        self.has().makes = makes;
        self.0.asked.notify_waiters();
    }

    pub fn settles(&self, settles: bool) {
        self.has().settles = settles;
    }

    /// Whether it does each step and says so once it is no longer late.
    pub fn late(&self, late: bool) {
        self.has().late = late;
        self.0.asked.notify_waiters();
    }

    /// Whether it does each step and never says so.
    pub fn mute(&self, mute: bool) {
        self.has().mute = mute;
    }

    pub fn forgets(&self, forgets: Forgets) {
        self.has().forgets = forgets;
    }

    pub fn refuses_change(&self, why: NotChanged) {
        self.has().refuses_change = Some(why);
    }

    /// Whether what it undoes stays, `Undoing`, and the answer is a refusal.
    pub fn sticks(&self, sticks: bool) {
        self.has().sticks = sticks;
    }

    pub fn refuses(&self, why: NotMade) {
        self.has().refuses.push_back(why);
    }

    pub fn says_folder(&self, folder: &str) {
        self.has().says_folder = Some(folder.to_owned());
    }

    pub fn says_read(&self, answer: Result<FoldersRead, FolderProblem>) {
        self.has().says_read = Some(answer);
    }

    /// The bots it has.
    pub fn bots(&self) -> Vec<Resident> {
        self.has().bots.values().cloned().collect()
    }

    /// Gives it a bot the service did not ask for, or another state to one.
    pub fn put(&self, bot: &str, state: State) {
        let at = BotAt {
            bot: BotId(bot.into()),
            generation: 1,
        };
        let known = self.has().bots.get(bot).cloned();
        let folder = known.map_or(format!("FoldBots/{bot}"), |known| known.folder);
        let new = Resident {
            at,
            state,
            folder,
            own: true,
            runs: true,
            forgetting: false,
            no_way_back: false,
            publishes: None,
            before: None,
            with: None,
        };
        self.has().bots.insert(bot.to_owned(), new);
    }

    /// Changes a bot it has.
    pub fn alter(&self, bot: &BotId, change: impl FnOnce(&mut Resident)) {
        change(self.has().bots.get_mut(&bot.0).expect("a bot it has"));
    }

    /// Loses a bot.
    pub fn lose(&self, bot: &BotId) {
        self.has().bots.remove(&bot.0);
    }

    pub fn has_folder(&self, folder: &str) -> bool {
        self.has().folders.contains(folder)
    }

    pub fn asked(&self) -> Vec<Question> {
        self.has().asked.clone()
    }

    /// How many questions the service waits for the answer of.
    pub fn open(&self) -> usize {
        self.0.open.load(Ordering::SeqCst)
    }

    /// Waits until what the service asked is as the test means it.
    pub async fn until(&self, there: impl Fn(&[Question]) -> bool) -> Vec<Question> {
        soon(async {
            loop {
                let asked = self.0.asked.notified();
                let so_far = self.asked();
                if there(&so_far) {
                    return so_far;
                }
                asked.await;
            }
        })
        .await
    }

    /// Waits until it was asked this so many times.
    pub async fn until_asked(&self, question: &Question, times: usize) {
        let count = |asked: &[Question]| asked.iter().filter(|q| *q == question).count();
        self.until(|asked| count(asked) >= times).await;
    }

    /// Waits until it was asked to make a bot, `times` times in all, and gives the last one's id.
    pub async fn until_made(&self, times: usize) -> BotId {
        let made = |asked: &[Question]| -> Vec<BotId> {
            let made = asked.iter().filter_map(|q| match q {
                Question::Make(bot) => Some(bot.clone()),
                _ => None,
            });
            made.collect()
        };
        let asked = self.until(|asked| made(asked).len() >= times).await;
        made(&asked).pop().expect("one")
    }

    fn note(&self, question: Question) {
        self.has().asked.push(question);
        self.0.asked.notify_waiters();
    }

    fn real(folder: &str) -> PathBuf {
        PathBuf::from(format!("/home/{SECRET}/{folder}"))
    }

    fn do_make(&self, make: &Make) -> Result<Made, NotMade> {
        let mut has = self.has();
        let id = make.at.bot.0.clone();
        if let Some(why) = has.refuses.pop_front() {
            // It began, failed, and what it did does not go.
            if has.sticks
                && let FolderChoice::Use(UseFolder { path }) = &make.folder
            {
                let mut bot = Resident::new(make, path.0.clone(), false);
                bot.state = State::Undoing;
                has.bots.insert(id, bot);
            }
            return Err(why);
        }
        if !has.bots.contains_key(&id) {
            let (folder, own) = has
                .place(&make.folder)
                .map_err(|(problem, bot)| NotMade::Folder { problem, bot })?;
            has.bots
                .insert(id.clone(), Resident::new(make, folder, own));
        }
        // `No::Exists`, which comes before the state.
        let there = &has.bots[&id];
        let with = (make.folder.clone(), make.publishes.clone());
        if there.at != make.at || there.with.as_ref().is_some_and(|made| *made != with) {
            return Err(NotMade::IsThere(there.state));
        }
        match &has.bots[&id] {
            Resident {
                state: State::Held, ..
            } => {}
            Resident {
                state: State::Kept,
                runs: true,
                ..
            } => {}
            Resident { state, .. } => return Err(NotMade::IsThere(*state)),
        }
        let folder = has.bots[&id].folder.clone();
        Ok(Made {
            folder: FolderPath(has.says_folder.clone().unwrap_or(folder)),
        })
    }

    fn settle<T: Send + 'static, E: Send + 'static>(
        &self,
        question: Question,
        does: impl FnOnce(&mut Has) -> Result<T, E> + Send + 'static,
    ) -> Asked<'_, Result<T, E>> {
        Box::pin(async move {
            if !self.is_near() {
                return Err(Away);
            }
            let _open = Open::new(&self.0.open);
            // What it does comes before the word that it was asked, so a test that waited for one sees both.
            let done = {
                let mut has = self.has();
                let forgets = match question {
                    Question::Forget(_) => has.forgets,
                    _ => Forgets::Says,
                };
                let settles = has.settles && forgets != Forgets::Deaf;
                let done = settles.then(|| does(&mut has));
                done.filter(|_| !has.mute && forgets == Forgets::Says)
            };
            self.note(question);
            let Some(done) = done else {
                return std::future::pending().await;
            };
            loop {
                let changed = self.0.asked.notified();
                if !self.has().late {
                    return Ok(done);
                }
                changed.await;
            }
        })
    }
}

impl Computer for Tower {
    fn abilities(&self) -> Vec<Ability> {
        self.0.abilities.clone()
    }

    fn near(&self) -> watch::Receiver<bool> {
        self.0.near.subscribe()
    }

    fn list(&self) -> Asked<'_, Vec<Standing>> {
        Box::pin(async move {
            if !self.is_near() {
                return Err(Away);
            }
            self.note(Question::List);
            let has = self.has();
            let standing = |bot: &Resident| Standing {
                at: bot.at.clone(),
                state: bot.state,
            };
            Ok(has.bots.values().map(standing).collect())
        })
    }

    fn folders(&self, read: ReadFolders) -> Asked<'_, Result<FoldersRead, FolderProblem>> {
        Box::pin(async move {
            if !self.is_near() {
                return Err(Away);
            }
            let _open = Open::new(&self.0.open);
            self.note(Question::Folders);
            if self.has().makes == Makes::Deaf {
                std::future::pending::<()>().await;
            }
            let mut has = self.has();
            if let Some(answer) = has.says_read.take() {
                return Ok(answer);
            }
            let inside = match &read.path {
                None => String::new(),
                Some(path) if has.folders.contains(&path.0) => format!("{}/", path.0),
                Some(_) => return Ok(Err(FolderProblem::Missing)),
            };
            let said = has.says_folder.iter().cloned();
            let names = has.folders.iter().filter_map(|folder| {
                let name = folder.strip_prefix(&inside)?;
                (!name.contains('/')).then(|| name.to_owned())
            });
            let after = read.after.map(|after| after.0).unwrap_or_default();
            let entries = names.chain(said).filter(|name| *name > after);
            let entries = entries.map(|name| {
                let path = format!("{inside}{name}");
                let by = has.bots.values().find(|bot| bot.folder == path);
                FolderEntry {
                    name: FolderName(name),
                    state: match (by, inside.is_empty()) {
                        (Some(_), _) => FolderState::TakenByBot,
                        (None, true) => FolderState::OpenOnly,
                        (None, false) => FolderState::Free,
                    },
                    git: false,
                    bot_id: by.map(|bot| bot.at.bot.clone()),
                }
            });
            Ok(Ok(FoldersRead {
                folders: super::list(entries.collect()),
                more: false,
            }))
        })
    }

    fn make(&self, make: Make) -> Asked<'_, Result<Made, NotMade>> {
        Box::pin(async move {
            if !self.is_near() {
                return Err(Away);
            }
            let _open = Open::new(&self.0.open);
            let makes = self.has().makes;
            let made = (makes != Makes::Deaf).then(|| self.do_make(&make));
            self.note(Question::Make(make.at.bot.clone()));
            match made {
                Some(made) if makes == Makes::Says => Ok(made),
                Some(made) if makes == Makes::Late => loop {
                    let changed = self.0.asked.notified();
                    if self.has().makes == Makes::Says {
                        return Ok(made);
                    }
                    changed.await;
                },
                _ => std::future::pending().await,
            }
        })
    }

    fn keep(&self, at: BotAt) -> Asked<'_, Result<(), Cannot>> {
        self.settle(Question::Keep(at.bot.clone()), move |has| {
            let bot = has.record(&at)?;
            match bot.state {
                State::Held | State::Changing | State::Kept => {
                    bot.state = State::Kept;
                    bot.before = None;
                }
                State::Leaving | State::Undoing => return Err(Cannot),
            }
            Ok(())
        })
    }

    fn take_back(&self, at: BotAt) -> Asked<'_, Result<(), Cannot>> {
        self.settle(Question::TakeBack(at.bot.clone()), move |has| {
            if !has.bots.contains_key(&at.bot.0) {
                return Ok(());
            }
            let there = has.bots.get_mut(&at.bot.0).ok_or(Cannot)?;
            if there.state == State::Changing && !there.no_way_back {
                // By what it goes back to, also when that is another generation.
                let before = there.before.take_if(|before| before.at == at);
                let before = before.or_else(|| (there.at == at).then(|| there.clone().into()));
                let before = *before.ok_or(Cannot)?;
                let gone = std::mem::replace(there, before);
                there.state = State::Kept;
                if gone.own && gone.folder != there.folder {
                    has.folders.remove(&gone.folder);
                }
                return Ok(());
            }
            let bot = has.record(&at)?;
            match bot.state {
                State::Held | State::Undoing => {
                    bot.state = State::Undoing;
                    let gone = bot.clone();
                    if has.sticks {
                        return Err(Cannot);
                    }
                    // A folder that was there before the bot is the owner's, and stays.
                    if gone.own {
                        has.folders.remove(&gone.folder);
                    }
                    has.bots.remove(&at.bot.0);
                }
                State::Leaving if bot.forgetting => return Err(Cannot),
                State::Changing => return Err(Cannot),
                // One that is kept stays, and the answer is the same as when it goes.
                State::Kept | State::Leaving => bot.state = State::Kept,
            }
            Ok(())
        })
    }

    fn stop(&self, at: BotAt) -> Asked<'_, Result<(), Cannot>> {
        self.settle(Question::Stop(at.bot.clone()), move |has| {
            let bot = has.record(&at)?;
            match bot.state {
                State::Kept | State::Leaving => bot.state = State::Leaving,
                State::Held | State::Changing | State::Undoing => return Err(Cannot),
            }
            Ok(())
        })
    }

    fn change(&self, at: BotAt, publishes: Publishes) -> Asked<'_, Result<(), NotChanged>> {
        self.settle(Question::Change(at.bot.clone()), move |has| {
            if let Some(why) = has.refuses_change.take() {
                return Err(why);
            }
            let bot = has.record(&at).map_err(|Cannot| NotChanged::Cannot)?;
            match bot.state {
                State::Kept => {
                    bot.before = Some(bot.clone().into());
                    bot.publishes = Some(publishes);
                    bot.state = State::Changing;
                }
                State::Changing if bot.publishes == Some(publishes) => {}
                _ => return Err(NotChanged::Cannot),
            }
            Ok(())
        })
    }

    fn go_to(&self, to: Make) -> Asked<'_, Result<Made, NotChanged>> {
        self.settle(Question::GoTo(to.at.bot.clone()), move |has| {
            if let Some(why) = has.refuses_change.take() {
                return Err(why);
            }
            let id = &to.at.bot.0;
            let there = has.bots.get(id).ok_or(NotChanged::Cannot)?.clone();
            let with = Some((to.folder.clone(), to.publishes.clone()));
            let folder = if there.at == to.at {
                let is_so = matches!(there.state, State::Kept | State::Changing);
                if !is_so || there.with != with {
                    return Err(NotChanged::Cannot);
                }
                there.folder
            } else {
                if there.state != State::Kept || there.at.generation + 1 != to.at.generation {
                    return Err(NotChanged::Cannot);
                }
                let (folder, own) = has
                    .place(&to.folder)
                    .map_err(|(problem, bot)| NotChanged::Folder { problem, bot })?;
                let gone = Resident {
                    state: State::Changing,
                    before: Some(there.into()),
                    ..Resident::new(&to, folder.clone(), own)
                };
                has.bots.insert(id.clone(), gone);
                folder
            };
            Ok(Made {
                folder: FolderPath(has.says_folder.clone().unwrap_or(folder)),
            })
        })
    }

    fn forget(&self, at: BotAt) -> Asked<'_, Result<(), Cannot>> {
        self.settle(Question::Forget(at.bot.clone()), move |has| {
            if !has.bots.contains_key(&at.bot.0) {
                return Ok(());
            }
            if has.record(&at)?.state != State::Leaving {
                return Err(Cannot);
            }
            has.bots.remove(&at.bot.0);
            Ok(())
        })
    }
}

impl Has {
    /// Finds the folder of a choice, makes it, and gives whether it is new. One a bot may go back to is taken too.
    fn place(
        &mut self,
        choice: &FolderChoice,
    ) -> Result<(String, bool), (FolderProblem, Option<BotId>)> {
        let (folder, own) = match choice {
            FolderChoice::Fresh(fresh) => {
                let first = format!("FoldBots/{}", fresh.name.0);
                let next = (2..).map(|n| format!("{first}-{n}"));
                let free = std::iter::once(first.clone())
                    .chain(next)
                    .find(|folder| !self.folders.contains(folder));
                (free.expect("one is free"), true)
            }
            FolderChoice::Make(MakeFolder { path }) if self.folders.contains(&path.0) => {
                return Err((FolderProblem::Exists, None));
            }
            FolderChoice::Make(MakeFolder { path }) => (path.0.clone(), true),
            FolderChoice::Use(UseFolder { path }) => (path.0.clone(), false),
            FolderChoice::Unknown(_) => return Err((FolderProblem::CannotWork, None)),
        };
        let before = |bot: &Resident| bot.before.as_ref().map(|before| before.folder.clone());
        let mut bots = self.bots.values();
        let by = bots.find(|bot| bot.folder == folder || before(bot).as_ref() == Some(&folder));
        if let Some(by) = by {
            return Err((FolderProblem::TakenByBot, Some(by.at.bot.clone())));
        }
        if !own && !self.folders.contains(&folder) {
            return Err((FolderProblem::Missing, None));
        }
        self.folders.insert(folder.clone());
        Ok((folder, own))
    }

    /// The bot, if a step may go on from it.
    fn record(&mut self, at: &BotAt) -> Result<&mut Resident, Cannot> {
        let bot = self.bots.get_mut(&at.bot.0).ok_or(Cannot)?;
        if bot.at == *at { Ok(bot) } else { Err(Cannot) }
    }
}
