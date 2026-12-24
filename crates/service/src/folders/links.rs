//! Where the hidden files of the owner's home lead by a link. Who writes there writes what the
//! owner's shell, editors and programs read and run: a `dotfiles/claude` that `~/.claude/settings.json`
//! is a link into is as good as `~/.claude`.
//!
//! Every link in a hidden folder of the home, or in its `bin`, is looked for at any depth, and so is
//! every link in the folders those lead to. The look ends at [`Bound`]: past it nothing is known, and
//! no folder of the home is a bot's ([`Found`]). It does not go into the home itself or what holds it,
//! which a link may lead to and which hold every folder, nor into another user's folder.
//!
//! **Nor does it go into a place a bot writes** ([`Links::but`]): the whole folder of the node's own
//! records and of the places of the bots from the app, which is itself in a hidden folder, and the state
//! folder, the launcher's folder and the project of each other bot. What is there is a bot's word: with
//! one link, or many folders, it would close the folders of the others. No program of the owner's reads
//! its settings there, unless a link of the owner's own leads there. Such a link is followed up to the
//! bot's place, which closes that folder, and no further: what is next a bot may have written.
//!
//! **Nor into a folder the owner's file leaves out** ([`may_be_left_out`]), such as one where agents work
//! on millions of files. A link into such a folder closes all of it, since nobody looked where it goes on in
//! there. A link that leads through it is followed to its end: no bot made it. What a link inside it leads
//! to, with no other link to that one, is not known, and stays open.
//!
//! A home may have millions of hidden entries, on a disk that is slow or does not answer. So the look is
//! on threads of its own, one look at a time, and who asks waits only as long as it says
//! ([`Links::by`], [`Links::ready`]). What it found is good for a while, and for longer when it was dear
//! ([`Looks`]). Until then, and once it failed, there is what it came to see ([`Links::so_far`]).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::{Id, PROGRAMS, hidden, id_of};
use crate::config::follow;
use crate::steps::Steps;

/// The folders the hidden files lead to, and each on the way there. Or why that is not known.
pub(crate) type Found = Result<BTreeSet<PathBuf>, String>;

/// How far a look goes.
#[derive(Clone, Copy)]
pub(crate) struct Bound {
    /// Files and folders, all together.
    pub entries: usize,
    /// Folders inside one another.
    pub depth: usize,
}

pub(crate) const BOUND: Bound = Bound {
    entries: 10_000_000,
    depth: 64,
};

/// What holds the owner's settings or programs, from the home on. No look leaves one out, nor what is in it
/// or holds it.
const SETTINGS: [&str; 8] = [
    ".config",
    ".claude",
    ".ssh",
    ".gnupg",
    ".local/bin",
    ".local/share/applications",
    ".local/share/systemd",
    "bin",
];

/// How old what a dear look found may get.
const OLDEST: Duration = Duration::from_secs(3600);

/// How long a list waits for a look that is made again, before it shows what the last one knew.
const LIST_WAITS: Duration = Duration::from_secs(2);

/// Where `path` leads, if a look at `home` may leave that out. Else why not. There is one shape: a path inside
/// a hidden folder of the home, such as `~/.agents/work`, which may lead to another disk.
///
/// - No place of `bots`, where a bot writes, is on its way: the bot would say where it leads.
/// - Where it leads is out of the home, or has that shape too.
/// - It neither is nor holds what a hidden folder of the home leads to, and is, holds and is in nothing of
///   [`SETTINGS`], by whatever name.
pub(crate) fn may_be_left_out(
    home: &Path,
    path: &Path,
    bots: &[PathBuf],
) -> Result<PathBuf, &'static str> {
    let in_a_hidden_one = |rest: &Path| {
        let mut parts = rest.components();
        let first = parts.next();
        let first = first.is_some_and(|first| hidden(&first.as_os_str().to_string_lossy()));
        let plain = |part| matches!(part, Component::Normal(_));
        first && parts.next().is_some_and(plain) && parts.all(plain)
    };
    if !path.strip_prefix(home).is_ok_and(in_a_hidden_one) {
        return Err("is not written as a path inside a hidden folder of the home");
    }
    let (links, end) = follow(path);
    let bots = Places::of(bots);
    let is_a_bots = |at: &PathBuf| bots.outermost(at).is_some();
    if links.iter().any(is_a_bots) || is_a_bots(&end) {
        return Err("leads through a place where a bot writes");
    }
    if home.starts_with(&end) || holds(&end, home) {
        return Err("leads to the home, or to what holds it");
    }
    if end
        .strip_prefix(home)
        .is_ok_and(|rest| !in_a_hidden_one(rest))
    {
        return Err("leads to a folder of the home that is not inside a hidden one");
    }
    let settings = SETTINGS.map(|name| home.join(name));
    let leads = settings.iter().map(|at| follow(at).1);
    if leads
        .chain(settings.iter().cloned())
        .any(|at| holds(&end, &at) || holds(&at, &end) || holds(&at, path))
    {
        return Err("is, holds or is in a folder of settings or programs of the owner's");
    }
    let unread = "cannot be told from the home's hidden folders, which are not read";
    for entry in std::fs::read_dir(home).map_err(|_| unread)? {
        let entry = entry.map_err(|_| unread)?;
        if !hidden(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let leads = follow(&entry.path()).1;
        if leads.is_dir() && holds(&end, &leads) {
            return Err("is or holds what a hidden folder of the home leads to");
        }
    }
    Ok(end)
}

/// Whether `at` is `path` or holds it, by its path or by what it is: a folder may have two names.
pub(super) fn holds(at: &Path, path: &Path) -> bool {
    let id = id_of(at);
    path.ancestors()
        .any(|above| above == at || (id.is_some() && id == id_of(above)))
}

/// When the node looks for the links, and how long it waits for that.
#[derive(Clone, Debug)]
pub struct Looks {
    /// How long what a look found is used, from its end, at least ([`Looks::dear`]). A link made since the
    /// look passed by is seen at the next one.
    pub good_for: Duration,
    /// How long a start waits for it with the bots from the app, once the file's bots run. After that
    /// they wait beside the node.
    pub at_start: Duration,
    /// How long after one that failed the node looks again for the bots that wait.
    pub again_in: Duration,
    /// How many files and folders a look goes through at most.
    pub entries: usize,
    /// What a look found is used this many times as long as the look took, when that is longer, up to
    /// [`OLDEST`]. So the disk is read for a small part of the time, however much there is.
    pub dear: u32,
    /// Told on the look's own thread as each begins.
    pub begun: Steps,
}

impl Default for Looks {
    fn default() -> Looks {
        Looks {
            good_for: Duration::from_secs(60),
            at_start: Duration::from_secs(5),
            again_in: Duration::from_secs(600),
            entries: BOUND.entries,
            dear: 20,
            begun: Steps::default(),
        }
    }
}

/// The most threads of one look.
const LOOKERS: usize = 8;

/// How many entries a thread sees before it tells the others.
const TOLD_EVERY: usize = 1024;

/// What the looks at one home found last.
#[derive(Clone)]
pub(crate) struct Links {
    home: PathBuf,
    looks: Looks,
    but: Arc<But>,
    seen: Arc<(Mutex<Seen>, Condvar)>,
}

/// The places no look goes into, each named as it resolves.
#[derive(Default)]
pub(crate) struct But {
    /// Where a bot writes.
    pub bots: Vec<PathBuf>,
    /// What the owner's file leaves out.
    pub left_out: Vec<PathBuf>,
}

/// The folders a look came to see that links lead to, while it goes on.
type Met = Mutex<BTreeSet<PathBuf>>;

#[derive(Default)]
struct Seen {
    looking: bool,
    last: Option<Last>,
    /// Of the look that goes on, or of the last one.
    met: Arc<Met>,
    /// What the last one that ended well found, and all that those which failed since came to see.
    before: BTreeSet<PathBuf>,
}

struct Last {
    ended: Instant,
    took: Duration,
    found: Arc<Found>,
}

impl Links {
    /// Of `home`, named as it resolves.
    pub fn of(home: &Path, looks: Looks) -> Links {
        Links {
            home: home.to_owned(),
            looks,
            but: Arc::default(),
            seen: Arc::default(),
        }
    }

    /// The same, whose next look does not go into the places `but`.
    pub fn but(&self, but: But) -> Links {
        Links {
            but: but.into(),
            ..self.clone()
        }
    }

    /// Whether `last` is still used, by who has it for `least` when it was not dear, and for `most` when it
    /// was.
    fn is_good(&self, last: &Last, least: Duration, most: Duration) -> bool {
        let dear = last.took.saturating_mul(self.looks.dear).min(most);
        last.ended.elapsed() < least.max(dear)
    }

    /// What is known by now, whether a look ended well or not: what the last good one found, what those that
    /// failed since came to see, and what the one that goes on did. It says which folders are closed, and never that another is not.
    pub fn so_far(&self) -> BTreeSet<PathBuf> {
        let now = lock(&self.seen.0);
        let met = lock(&now.met);
        now.before.union(&met).cloned().collect()
    }

    /// [`Links::by`] for a list, which gives nobody a folder: when the look that is made again takes long,
    /// it is what the last one found, however old.
    pub fn to_list(&self, until: Instant) -> Option<Arc<Found>> {
        let known = lock(&self.seen.0)
            .last
            .as_ref()
            .map(|last| last.found.clone());
        let Some(known) = known.filter(|found| found.is_ok()) else {
            return self.by(until);
        };
        let soon = until.min(Instant::now() + LIST_WAITS);
        Some(self.by(soon).unwrap_or(known))
    }

    /// What there is to know, looked for anew when the last look is old. None when that did not end by
    /// `until`: it goes on, for who asks next. It holds its thread, so call it on one that may wait.
    pub fn by(&self, until: Instant) -> Option<Arc<Found>> {
        let (seen, ended) = &*self.seen;
        let mut now = lock(seen);
        // Whoever waited for a look takes what it found.
        let mut waited_for = false;
        loop {
            if let Some(last) = &now.last {
                // Whoever cured what made one fail does not wait as long.
                let most = match *last.found {
                    Ok(_) => OLDEST,
                    Err(_) => self.looks.again_in,
                };
                if waited_for || self.is_good(last, self.looks.good_for, most) {
                    return Some(last.found.clone());
                }
            }
            if let Err(found) = self.begin(&mut now) {
                return Some(Arc::new(Err(found)));
            }
            let left = until.checked_duration_since(Instant::now())?;
            let waited = ended.wait_timeout(now, left);
            now = waited.unwrap_or_else(PoisonError::into_inner).0;
            waited_for = !now.looking;
        }
    }

    /// [`Links::by`] for who asks again and again and does not wait: a look that failed is not made
    /// again before its time.
    pub fn ready(&self) -> Option<Arc<Found>> {
        let mut now = lock(&self.seen.0);
        if let Some(last) = &now.last {
            let least = match *last.found {
                Ok(_) => self.looks.good_for,
                Err(_) => self.looks.again_in,
            };
            if !now.looking && self.is_good(last, least, OLDEST) {
                return Some(last.found.clone());
            }
        }
        self.begin(&mut now).err().map(|why| Arc::new(Err(why)))
    }

    /// Takes `found` for what a look found that ended at `ended` and took `took`.
    #[cfg(test)]
    pub fn found(&self, ended: Instant, took: Duration, found: Found) {
        let found = Arc::new(found);
        *lock(&self.seen.0) = Seen {
            last: Some(Last { ended, took, found }),
            ..Seen::default()
        };
    }

    /// Begins a look, if none is under way.
    fn begin(&self, now: &mut Seen) -> Result<(), String> {
        if now.looking {
            return Ok(());
        }
        let name = || std::thread::Builder::new().name("links".into());
        let links = self.clone();
        let (met, began) = (Arc::new(Met::default()), Instant::now());
        let meets = met.clone();
        let look = move || {
            // On one more thread, so that whatever ends it, whoever waits hears of it.
            let (looker, meets_too) = (links.clone(), meets.clone());
            let look = name().spawn(move || {
                looker.looks.begun.done();
                let entries = looker.looks.entries;
                let bound = Bound { entries, ..BOUND };
                look(&looker.home, &looker.but, bound, &meets_too)
            });
            let found = match look.map(|look| look.join()) {
                Ok(Ok(found)) => found,
                Ok(Err(_)) => Err("the look for links ended by itself".into()),
                Err(e) => Err(format!("cannot look for links: {e}")),
            };
            let (seen, ended) = &*links.seen;
            let mut now = lock(seen);
            now.looking = false;
            let met = std::mem::take(&mut *lock(&meets));
            match found {
                Ok(_) => now.before = met,
                Err(_) => now.before.extend(met),
            }
            now.last = Some(Last {
                ended: Instant::now(),
                took: began.elapsed(),
                found: Arc::new(found),
            });
            drop(now);
            ended.notify_all();
        };
        name()
            .spawn(look)
            .map_err(|e| format!("cannot look for links: {e}"))?;
        now.looking = true;
        now.met = met;
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Looks at `home` as far as `bound`, and into none of the places `but`. Each folder it comes to see that a
/// link leads to is in `met` at once.
pub(crate) fn look(home: &Path, but: &But, bound: Bound, met: &Met) -> Found {
    let look = Look {
        home,
        bots: Places::of(&but.bots),
        left_out: Places::of(&but.left_out),
        met,
        bound,
        me: rustix::process::geteuid().as_raw(),
        entries: AtomicUsize::new(0),
        state: Mutex::default(),
        changed: Condvar::new(),
    };
    let top = Ahead::top(home.to_owned());
    let top = look.inside(&top, |name| hidden(name) || PROGRAMS.contains(&name))?;
    let top = top.into_iter();
    let top = top.filter(|ahead| look.is_walked_from_the_top(&ahead.folder));
    let top = top.map(|ahead| Ahead::top(ahead.folder));
    lock(&look.state).ahead.extend(top);
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..threads.min(LOOKERS) {
            scope.spawn(|| look.run());
        }
    });
    let state = look.state.into_inner();
    let state = state.unwrap_or_else(PoisonError::into_inner);
    match state.failed {
        Some(why) => Err(why),
        None => Ok(lock(met).clone()),
    }
}

/// A folder to look in.
struct Ahead {
    folder: PathBuf,
    /// How many hold it, from `top` on and that one too.
    depth: usize,
    /// The hidden folder of the home, or the one a link led to, that it is in.
    top: Arc<Path>,
}

impl Ahead {
    fn top(folder: PathBuf) -> Ahead {
        Ahead {
            top: folder.as_path().into(),
            folder,
            depth: 1,
        }
    }
}

/// Folders, by their paths and by what they are.
struct Places<'a> {
    paths: &'a [PathBuf],
    ids: HashSet<Id>,
}

impl Places<'_> {
    fn of(paths: &[PathBuf]) -> Places<'_> {
        Places {
            paths,
            ids: paths.iter().filter_map(|place| id_of(place)).collect(),
        }
    }

    /// Whether `folder`, which is `id` if it is there, is one of them.
    fn has(&self, folder: &Path, id: Option<Id>) -> bool {
        self.paths.iter().any(|place| place == folder)
            || id.is_some_and(|id| self.ids.contains(&id))
    }

    /// The one of them that `path`, there or not, is or is in. Of several, the one that holds the others.
    fn outermost<'p>(&self, path: &'p Path) -> Option<&'p Path> {
        if self.paths.is_empty() {
            return None;
        }
        path.ancestors().filter(|at| self.has(at, id_of(at))).last()
    }
}

struct Look<'a> {
    home: &'a Path,
    bots: Places<'a>,
    left_out: Places<'a>,
    met: &'a Met,
    bound: Bound,
    me: u32,
    entries: AtomicUsize,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// The last one goes first, so few wait at a time.
    ahead: Vec<Ahead>,
    busy: usize,
    /// The folders links lead to that were looked in.
    led_to: HashSet<PathBuf>,
    /// How many entries each top folder holds, as far as was told.
    held: HashMap<Arc<Path>, usize>,
    failed: Option<String>,
}

impl Look<'_> {
    fn run(&self) {
        let mut state = lock(&self.state);
        loop {
            if state.failed.is_some() || (state.ahead.is_empty() && state.busy == 0) {
                self.changed.notify_all();
                return;
            }
            let Some(ahead) = state.ahead.pop() else {
                let woken = self.changed.wait(state);
                state = woken.unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            state.busy += 1;
            drop(state);
            let id = id_of(&ahead.folder);
            let shut = [&self.bots, &self.left_out];
            let inside = match shut.iter().any(|places| places.has(&ahead.folder, id)) {
                true => Ok(Vec::new()),
                false => self.inside(&ahead, |_| true),
            };
            state = lock(&self.state);
            state.busy -= 1;
            match inside {
                Ok(inside) => state.ahead.extend(inside),
                Err(why) => state.failed = Some(why),
            }
            self.changed.notify_all();
        }
    }

    /// The folders in that of `at` whose names are `wanted`. Its links are followed.
    fn inside(&self, at: &Ahead, wanted: impl Fn(&str) -> bool) -> Result<Vec<Ahead>, String> {
        let folder = &at.folder;
        let fail = |e: std::io::Error| format!("cannot look for links in {}: {e}", shown(folder));
        let entries = match std::fs::read_dir(folder) {
            // It went, or another thing took its place. What the owner's programs cannot read either,
            // they do not obey.
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::PermissionDenied
                ) =>
            {
                return Ok(Vec::new());
            }
            entries => entries.map_err(fail)?,
        };
        let (mut folders, mut untold) = (Vec::new(), 0);
        for entry in entries {
            let entry = entry.map_err(fail)?;
            untold += 1;
            if untold == TOLD_EVERY {
                self.count(&at.top, std::mem::take(&mut untold))?;
            }
            if !wanted(&entry.file_name().to_string_lossy()) {
                continue;
            }
            let kind = match entry.file_type() {
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                kind => kind.map_err(fail)?,
            };
            if kind.is_symlink() {
                self.link(&entry.path());
            } else if kind.is_dir() {
                folders.push(Ahead {
                    folder: entry.path(),
                    depth: at.depth + 1,
                    top: at.top.clone(),
                });
            }
        }
        self.count(&at.top, untold)?;
        if at.depth >= self.bound.depth && !folders.is_empty() {
            return Err(format!(
                "{} holds folders more than {} deep, as in {}. Take it out of the home, or make it less \
                 deep",
                shown(&at.top),
                self.bound.depth,
                shown(folder)
            ));
        }
        Ok(folders)
    }

    /// Counts `more` entries of `top`.
    fn count(&self, top: &Arc<Path>, more: usize) -> Result<(), String> {
        let mut state = lock(&self.state);
        *state.held.entry(top.clone()).or_default() += more;
        let all = self.entries.fetch_add(more, Ordering::Relaxed) + more;
        if all <= self.bound.entries {
            return Ok(());
        }
        let hidden = state.held.iter().filter(|(top, _)| ***top != *self.home);
        let most = hidden.max_by_key(|(_, held)| **held);
        Err(format!(
            "the home's hidden folders hold more than {} files and folders, most of them in {}. Take that \
             one out of the home, or make it smaller",
            self.bound.entries,
            most.map(|(top, _)| shown(top)).unwrap_or_default()
        ))
    }

    /// Whether `path`, there or not, is in a place a bot writes.
    fn is_in_a_bots(&self, path: &Path) -> bool {
        self.bots.outermost(path).is_some()
    }

    /// Marks where `link` leads and each folder on the way, and goes on in the folder at its end. One on
    /// the way that a bot may have written is the last. Of what is left out of the look, all is marked.
    fn link(&self, link: &Path) {
        let (on_the_way, end) = follow(link);
        let holder = |path: &Path| path.parent().map(Path::to_owned);
        let mut on_the_way: Vec<PathBuf> = on_the_way
            .iter()
            .skip(1)
            .filter_map(|link| holder(link))
            .collect();
        let a_bots = on_the_way.iter().position(|at| self.is_in_a_bots(at));
        on_the_way.truncate(a_bots.map_or(usize::MAX, |at| at + 1));
        let folder = a_bots.is_none() && end.is_dir();
        let last = match folder {
            true => Some(end.clone()),
            false => holder(&end).filter(|_| a_bots.is_none()),
        };
        let all = on_the_way.into_iter();
        let marked: Vec<PathBuf> = all.chain(last).filter(|path| self.matters(path)).collect();
        if marked.is_empty() {
            return;
        }
        let goes_on = folder
            && marked.contains(&end)
            && !self.is_in_a_bots(&end)
            && self.left_out.outermost(&end).is_none();
        let whole = |path: PathBuf| match self.left_out.outermost(&path) {
            Some(all) if self.matters(all) => all.to_owned(),
            _ => path,
        };
        let marked: Vec<PathBuf> = marked.into_iter().map(whole).collect();
        let mut state = lock(&self.state);
        let known =
            |state: &State, path: &Path| path.ancestors().any(|at| state.led_to.contains(at));
        for path in marked {
            // In one that is no bot's, all is no bot's.
            if !known(&state, &path) {
                lock(self.met).insert(path);
            }
        }
        if goes_on && !known(&state, &end) {
            state.led_to.insert(end.clone());
            state.ahead.push(Ahead::top(end));
            self.changed.notify_all();
        }
    }

    /// Whether a bot could be given `path`, or a folder around or inside it, were it not for the link.
    fn matters(&self, path: &Path) -> bool {
        // They hold every folder.
        if self.home.starts_with(path) {
            return false;
        }
        match path.strip_prefix(self.home) {
            Ok(inside) => !inside
                .components()
                .next()
                .is_some_and(|first| hidden(&first.as_os_str().to_string_lossy())),
            // It may be a folder of the home by another name, or have links into it.
            Err(_) => std::fs::metadata(path).is_ok_and(|at| at.uid() == self.me),
        }
    }

    /// Of [`PROGRAMS`], `bin` alone holds what the owner put there by hand.
    fn is_walked_from_the_top(&self, folder: &Path) -> bool {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        hidden(&name) || name == "bin"
    }
}

/// `path` as the owner's terminal shows it.
fn shown(path: &Path) -> String {
    broker::git::for_owner(&path.to_string_lossy(), crate::MOST_SHOWN, false)
}
