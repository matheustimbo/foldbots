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
//! A home may have millions of hidden entries, on a disk that is slow or does not answer. So the look is
//! on threads of its own, one look at a time, and who asks waits only as long as it says
//! ([`Links::by`], [`Links::ready`]). What it found is good for a while ([`Looks`]).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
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

/// When the node looks for the links, and how long it waits for that.
#[derive(Clone, Debug)]
pub struct Looks {
    /// How long what a look found is used, from its end. A link made since the look passed by is seen
    /// at the next one.
    pub good_for: Duration,
    /// How long a start waits for it with the bots from the app, once the file's bots run. After that
    /// they wait beside the node.
    pub at_start: Duration,
    /// How long after one that failed the node looks again for the bots that wait.
    pub again_in: Duration,
    /// Told on the look's own thread as each begins.
    pub begun: Steps,
}

impl Default for Looks {
    fn default() -> Looks {
        Looks {
            good_for: Duration::from_secs(60),
            at_start: Duration::from_secs(5),
            again_in: Duration::from_secs(600),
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
    /// The places no look goes into.
    but: Arc<[PathBuf]>,
    seen: Arc<(Mutex<Seen>, Condvar)>,
}

#[derive(Default)]
struct Seen {
    looking: bool,
    last: Option<(Instant, Arc<Found>)>,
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

    /// The same, whose next look does not go into `places`, each named as it resolves.
    pub fn but(&self, places: Vec<PathBuf>) -> Links {
        Links {
            but: places.into(),
            ..self.clone()
        }
    }

    /// What there is to know, looked for anew when the last look is old. None when that did not end by
    /// `until`: it goes on, for who asks next. It holds its thread, so call it on one that may wait.
    pub fn by(&self, until: Instant) -> Option<Arc<Found>> {
        let (seen, ended) = &*self.seen;
        let mut now = lock(seen);
        // Whoever waited for a look takes what it found.
        let mut waited_for = false;
        loop {
            if let Some((at, found)) = &now.last
                && (waited_for || at.elapsed() < self.looks.good_for)
            {
                return Some(found.clone());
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
        if let Some((at, found)) = &now.last {
            let good_for = match **found {
                Ok(_) => self.looks.good_for,
                Err(_) => self.looks.again_in,
            };
            if !now.looking && at.elapsed() < good_for {
                return Some(found.clone());
            }
        }
        self.begin(&mut now).err().map(|why| Arc::new(Err(why)))
    }

    /// Takes `found` for what a look found that ended `at`.
    #[cfg(test)]
    pub fn found(&self, at: Instant, found: Found) {
        *lock(&self.seen.0) = Seen {
            looking: false,
            last: Some((at, Arc::new(found))),
        };
    }

    /// Begins a look, if none is under way.
    fn begin(&self, now: &mut Seen) -> Result<(), String> {
        if now.looking {
            return Ok(());
        }
        let name = || std::thread::Builder::new().name("links".into());
        let links = self.clone();
        let look = move || {
            // On one more thread, so that whatever ends it, whoever waits hears of it.
            let looker = links.clone();
            let look = name().spawn(move || {
                looker.looks.begun.done();
                look(&looker.home, &looker.but, BOUND)
            });
            let found = match look.map(|look| look.join()) {
                Ok(Ok(found)) => found,
                Ok(Err(_)) => Err("the look for links ended by itself".into()),
                Err(e) => Err(format!("cannot look for links: {e}")),
            };
            let (seen, ended) = &*links.seen;
            *lock(seen) = Seen {
                looking: false,
                last: Some((Instant::now(), Arc::new(found))),
            };
            ended.notify_all();
        };
        name()
            .spawn(look)
            .map_err(|e| format!("cannot look for links: {e}"))?;
        now.looking = true;
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Looks at `home` as far as `bound`, and into none of the places `but`.
pub(crate) fn look(home: &Path, but: &[PathBuf], bound: Bound) -> Found {
    let look = Look {
        home,
        but,
        but_ids: but.iter().filter_map(|place| id_of(place)).collect(),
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
        None => Ok(state.found),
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

struct Look<'a> {
    home: &'a Path,
    /// The places a bot writes, by their paths and by what they are.
    but: &'a [PathBuf],
    but_ids: HashSet<Id>,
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
    found: BTreeSet<PathBuf>,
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
            let inside = match self.is_a_bots(&ahead.folder) {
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

    /// Whether `folder` is one of the places a bot writes.
    fn is_a_bots(&self, folder: &Path) -> bool {
        self.but.iter().any(|place| place == folder)
            || id_of(folder).is_some_and(|id| self.but_ids.contains(&id))
    }

    /// Whether `path`, there or not, is in one of them.
    fn is_in_a_bots(&self, path: &Path) -> bool {
        path.ancestors().any(|at| self.is_a_bots(at))
    }

    /// Marks where `link` leads and each folder on the way, and goes on in the folder at its end. One on
    /// the way that a bot may have written is the last.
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
        let goes_on = folder && marked.contains(&end) && !self.is_in_a_bots(&end);
        let mut state = lock(&self.state);
        let known =
            |state: &State, path: &Path| path.ancestors().any(|at| state.led_to.contains(at));
        for path in marked {
            // In one that is no bot's, all is no bot's.
            if !known(&state, &path) {
                state.found.insert(path);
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
