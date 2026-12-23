//! Where the hidden files of the owner's home lead by a link. Who writes there writes what the
//! owner's shell, editors and programs read and run: a `dotfiles/claude` that `~/.claude/settings.json`
//! is a link into is as good as `~/.claude`.
//!
//! Every link in a hidden folder of the home, or in its `bin`, is looked for at any depth, and so is
//! every link in the folders those lead to. The look ends at [`Bound`]: past it nothing is known, and
//! no folder of the home is a bot's ([`Found`]). It does not go into the home itself or what holds it,
//! which a link may lead to and which hold every folder, nor into another user's folder.
//!
//! A home may have millions of hidden entries, on a disk that is slow or does not answer. So the look is
//! on threads of its own, one look at a time, and who asks waits only as long as it says
//! ([`Links::by`]). What it found is good for a while ([`GOOD_FOR`]).

use std::collections::{BTreeSet, HashSet};
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::{PROGRAMS, hidden};
use crate::config::follow;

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

/// How long what a look found is used, from its end. A link made meanwhile is seen at the next one.
pub(crate) const GOOD_FOR: Duration = Duration::from_secs(60);

/// The most threads of one look.
const LOOKERS: usize = 8;

/// How many entries a thread sees before it tells the others.
const TOLD_EVERY: usize = 1024;

/// What the looks at one home found last.
#[derive(Clone)]
pub(crate) struct Links {
    home: PathBuf,
    good_for: Duration,
    seen: Arc<(Mutex<Seen>, Condvar)>,
}

#[derive(Default)]
struct Seen {
    looking: bool,
    last: Option<(Instant, Arc<Found>)>,
}

impl Links {
    /// Of `home`, named as it resolves. What a look found is used for `good_for`.
    pub fn of(home: &Path, good_for: Duration) -> Links {
        Links {
            home: home.to_owned(),
            good_for,
            seen: Arc::default(),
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
                && (waited_for || at.elapsed() < self.good_for)
            {
                return Some(found.clone());
            }
            if !now.looking {
                if let Err(e) = self.begin() {
                    return Some(Arc::new(Err(format!("cannot look for links: {e}"))));
                }
                now.looking = true;
            }
            let left = until.checked_duration_since(Instant::now())?;
            let waited = ended.wait_timeout(now, left);
            now = waited.unwrap_or_else(PoisonError::into_inner).0;
            waited_for = !now.looking;
        }
    }

    fn begin(&self) -> std::io::Result<()> {
        let (home, all) = (self.home.clone(), self.seen.clone());
        let name = || std::thread::Builder::new().name("links".into());
        name().spawn(move || {
            // On one more thread, so that whatever ends it, whoever waits hears of it.
            let look = name().spawn(move || look(&home, BOUND));
            let found = match look.map(|look| look.join()) {
                Ok(Ok(found)) => found,
                Ok(Err(_)) => Err("the look for links ended by itself".into()),
                Err(e) => Err(format!("cannot look for links: {e}")),
            };
            let (seen, ended) = &*all;
            *lock(seen) = Seen {
                looking: false,
                last: Some((Instant::now(), Arc::new(found))),
            };
            ended.notify_all();
        })?;
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Looks at `home` as far as `bound`.
pub(crate) fn look(home: &Path, bound: Bound) -> Found {
    let look = Look {
        home,
        bound,
        me: rustix::process::geteuid().as_raw(),
        entries: AtomicUsize::new(0),
        state: Mutex::default(),
        changed: Condvar::new(),
    };
    let top = look.inside(home, 0, |name| hidden(name) || PROGRAMS.contains(&name))?;
    let top = top.into_iter();
    let top = top.filter(|(folder, _)| look.is_walked_from_the_top(folder));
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

/// A folder to look in, and how many hold it since the one the look began at.
type Ahead = (PathBuf, usize);

struct Look<'a> {
    home: &'a Path,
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
            let Some((folder, depth)) = state.ahead.pop() else {
                let woken = self.changed.wait(state);
                state = woken.unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            state.busy += 1;
            drop(state);
            let inside = self.inside(&folder, depth, |_| true);
            state = lock(&self.state);
            state.busy -= 1;
            match inside {
                Ok(inside) => state.ahead.extend(inside),
                Err(why) => state.failed = Some(why),
            }
            self.changed.notify_all();
        }
    }

    /// The folders in `folder` whose names are `wanted`. Its links are followed.
    fn inside(
        &self,
        folder: &Path,
        depth: usize,
        wanted: impl Fn(&str) -> bool,
    ) -> Result<Vec<Ahead>, String> {
        let fail =
            |e: std::io::Error| format!("cannot look for links in {}: {e}", folder.display());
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
                self.count(std::mem::take(&mut untold))?;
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
                folders.push((entry.path(), depth + 1));
            }
        }
        self.count(untold)?;
        if depth >= self.bound.depth && !folders.is_empty() {
            return Err(format!(
                "its hidden folders are more than {} deep, at {}",
                self.bound.depth,
                folder.display()
            ));
        }
        Ok(folders)
    }

    fn count(&self, more: usize) -> Result<(), String> {
        let all = self.entries.fetch_add(more, Ordering::Relaxed) + more;
        match all > self.bound.entries {
            true => Err(format!(
                "its hidden folders hold more than {} files and folders",
                self.bound.entries
            )),
            false => Ok(()),
        }
    }

    /// Marks where `link` leads and each folder on the way, and goes on in the folder at its end.
    fn link(&self, link: &Path) {
        let (on_the_way, end) = follow(link);
        let folder = end.is_dir();
        let holder = |path: &Path| path.parent().map(Path::to_owned);
        let last = match folder {
            true => Some(end.clone()),
            false => holder(&end),
        };
        let all = on_the_way.iter().skip(1).filter_map(|link| holder(link));
        let marked: Vec<PathBuf> = all.chain(last).filter(|path| self.matters(path)).collect();
        if marked.is_empty() {
            return;
        }
        let goes_on = folder && marked.contains(&end);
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
            state.ahead.push((end, 1));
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
