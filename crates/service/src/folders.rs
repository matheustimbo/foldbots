//! Which folders of the owner's home a bot from the app may see and take.
//!
//! A folder is named from the home on, `Projetos/cartazes`, and reached from the home's own
//! descriptor one name at a time ([`Ground::enter`]), through no link and no mount. So what was judged is
//! what was opened, whatever a rename does to the path meanwhile. What a caller then hands on is a
//! path again, and the folder is judged once more after the bot is up.
//!
//! An **ordinary** folder can be opened. It is a real folder below the home, and it and each one on the
//! way there:
//!
//! - has a name that is not hidden, that shows as what it is ([`plain`]), and that does not read the
//!   same as another's beside it;
//! - is this user's, and closed to others' writes;
//! - has no mount beginning at it;
//! - is not a folder of programs of the home ([`PROGRAMS`]), none of [`Ground`]'s `never`, and none
//!   that a hidden file of the home leads to by a link ([`links`]);
//! - is no bot's;
//! - does not look like a copy of a home ([`KEYS`]), and is no bare repository;
//! - has no `.git` that leads to a repository out of the ordinary, or to a bot's.
//!
//! One can be **chosen** when it also is not of the first level of the home, and holds no mount, no
//! bot's folder, nothing of `never`, and no copy of a home.
//!
//! What cannot be told is refused: while it is not known where the hidden files lead, as in a home with
//! more of them than the look goes through ([`links::BOUND`]), no folder is a bot's, a new one included.
//!
//! # What these rules cannot see
//!
//! - **What a file holds.** Passwords in an ordinary file, or keys under a name that is not in [`KEYS`].
//! - **A copy of a home far inside.** It is looked for [`COPY_DEPTH`] levels down, among the first
//!   [`COPY_ENTRIES`] files and folders and [`COPY_FOLDERS`] folders, the nearer first, and not beyond a
//!   mount. A bot given a folder that holds one further in reads its keys.
//! - **Projects inside the bot's folder.** The files the mould protects ([`crate::config::PROTECTED`])
//!   are those at the top of the folder the bot works in. In a folder of several projects the bot can
//!   write `one/.claude/settings.json` or `one/.envrc`, and that runs as the owner when the owner next
//!   uses that project.
//! - **What changes later.** A folder is judged when its bot is made and at each start of the bot. The
//!   end of a `takeBack` does not judge it again, nor does a start once the bot is up; only `make` does.
//!   A link made in the last [`links::GOOD_FOR`] may be missed too.
//! - **Why a folder is not shown.** One link of a hidden file into a folder closes that folder whole:
//!   with `~/.local/bin/s` a link to `~/Projetos/scripts.sh`, all of `Projetos` is in no list, and the
//!   phone is told no reason. The same goes for `Documentos` when a program's hidden folder links to it.
//!   A typed path is refused, with the reason on the node's terminal.
//! - **A disk that does not answer.** The look for links is on threads of its own. The rest of `make`
//!   is on the node's: a disk that hangs there holds up the node, and the socket alone answers.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::ffi::OsStr;
use std::io::Read;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};
use node_protocol::{Choice, FOLDER_PATH_MAX, FOLDERS_MAX, Folder, FolderIs, FolderProblem};
use rustix::fs::{
    AtFlags, CWD, Dir, FileType, Mode, OFlags, ResolveFlags, Stat, fstat, mkdirat, openat, openat2,
    statat, unlinkat,
};
use rustix::io::Errno;

use crate::config::follow;

mod links;

#[cfg(test)]
use links::BOUND;
pub(crate) use links::{Found, GOOD_FOR, Links};

/// The folder of the home where a new bot gets one of its own.
pub const FOLDBOTS: &str = "FoldBots";

/// Folders of the home that hold programs, or what a package manager keeps for its own.
const PROGRAMS: [&str; 3] = ["bin", "go", "snap"];

/// What only a home has at its top, or a copy of one: keys, passwords and startup files. The last is a
/// login.
const KEYS: [&str; 16] = [
    ".ssh",
    ".gnupg",
    ".aws",
    ".kube",
    ".mozilla",
    ".claude.json",
    ".bashrc",
    ".zshrc",
    ".profile",
    ".bash_profile",
    ".zprofile",
    ".netrc",
    ".git-credentials",
    ".password-store",
    ".docker/config.json",
    ".claude/.credentials.json",
];

/// How far a copy of a home is looked for inside a folder: levels, the nearer first,
const COPY_DEPTH: usize = 3;
/// files and folders,
const COPY_ENTRIES: usize = 10_000;
/// and folders opened.
const COPY_FOLDERS: usize = 1_000;

/// What stands beside a `bin` when both are of one set of programs.
const BESIDE_BIN: [&str; 4] = ["lib", "pkg", "packages", "share"];

const OF_PROGRAMS: &str = "programs of the owner's are there";

/// The most bytes of a `.git` file, or of what names a repository's common folder.
const LINK_FILE_MAX: u64 = 4096;

/// The most bytes of a new folder's name, before its number.
const FRESH_MAX: usize = 200;

/// How many folders of one name `FoldBots` may have.
const FRESH_NUMBERS: u32 = 1000;

/// How many repositories that lead to another are followed.
const REPOSITORIES: usize = 4;

/// The most times an open is tried again while something else is renamed.
const RACES: usize = 100;

/// Why a folder will not do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unfit {
    pub problem: FolderProblem,
    /// The bot in the way.
    pub bot: Option<String>,
    /// For the terminal alone: it may name the owner's places.
    pub why: String,
}

impl Unfit {
    fn new(problem: FolderProblem, why: impl Into<String>) -> Unfit {
        Unfit {
            problem,
            bot: None,
            why: why.into(),
        }
    }

    pub(crate) fn cannot_work(why: impl Into<String>) -> Unfit {
        Unfit::new(FolderProblem::CannotWork, why)
    }

    fn taken(bot: &str, how: &str) -> Unfit {
        Unfit {
            bot: Some(bot.to_owned()),
            ..Unfit::new(FolderProblem::TakenByBot, format!("bot {bot} {how}"))
        }
    }
}

/// What tells one folder from another, whatever its path.
type Id = (u64, u64);

fn id(stat: &Stat) -> Id {
    (stat.st_dev, stat.st_ino)
}

/// What [`Ground`] is made from. Taking it down costs nothing, so whoever has it holds nobody up.
pub(crate) struct Plan {
    pub home: PathBuf,
    /// What no bot may have, each with what it is.
    pub never: Vec<(String, PathBuf)>,
    /// The bots' folders.
    pub taken: Vec<(String, PathBuf)>,
}

/// The home as it is now, and what in it is no bot's to have.
pub(crate) struct Ground {
    home: PathBuf,
    /// The mounts of the moment.
    mounts: Vec<PathBuf>,
    /// By folder: whose it is.
    never: HashMap<Id, String>,
    /// Folders above one of `never`, with what they hold.
    above_never: HashMap<Id, String>,
    taken: HashMap<Id, String>,
    above_taken: HashMap<Id, String>,
    /// The paths of `taken`, there or not.
    names_taken: HashSet<PathBuf>,
    /// Why it is not known where the home's hidden files lead. Then no folder is a bot's.
    unseen: Option<String>,
}

/// A folder that was opened, on its way down from the home.
struct At {
    fd: OwnedFd,
    path: PathBuf,
    id: Id,
    depth: usize,
}

/// What can be done with an ordinary folder.
enum Stands {
    Free,
    Holds(Unfit),
}

/// A page of folders, and whether others follow.
pub(crate) type Page = (Vec<Folder>, bool);

/// A folder a bot may work in.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Fit {
    pub path: PathBuf,
    pub git: bool,
    pub id: (u64, u64),
}

impl Ground {
    /// Looks at the disk for `plan`. What the home's hidden files lead to, `linked`, is no bot's either.
    pub fn new(plan: Plan, linked: &Found) -> Result<Ground, String> {
        let Plan { home, never, taken } = plan;
        let mountinfo = launch::mounts::own_mountinfo().map_err(|e| e.0)?;
        let home = home
            .canonicalize()
            .map_err(|e| format!("the owner's home {}: {e}", home.display()))?;
        let mut ground = Ground {
            mounts: launch::mounts::points_within(&mountinfo, &home),
            never: HashMap::new(),
            above_never: HashMap::new(),
            taken: HashMap::new(),
            above_taken: HashMap::new(),
            names_taken: taken.iter().map(|(_, path)| path.clone()).collect(),
            unseen: linked.as_ref().err().cloned(),
            home,
        };
        for (what, path) in never {
            // As it is named and as it leads: a link to it is as good as it.
            let (_, end) = follow(&path);
            mark(&mut ground.never, &mut ground.above_never, &end, &what);
        }
        for path in linked.iter().flatten() {
            let what = "a hidden file or folder of the home is a link to it, or into it";
            mark(&mut ground.never, &mut ground.above_never, path, what);
        }
        // By what they are too: a disk that takes `GO` for `go` has them under more names.
        for name in PROGRAMS {
            let path = ground.home.join(name);
            mark(
                &mut ground.never,
                &mut ground.above_never,
                &path,
                OF_PROGRAMS,
            );
        }
        for (bot, path) in taken {
            let (_, end) = follow(&path);
            mark(&mut ground.taken, &mut ground.above_taken, &end, &bot);
        }
        Ok(ground)
    }

    /// `folder` as it is named from the home on.
    pub fn relative(&self, folder: &Path) -> Option<String> {
        let rest = folder.strip_prefix(&self.home).ok()?;
        rest.to_str()
            .filter(|rest| !rest.is_empty())
            .map(Into::into)
    }

    /// The folders in `path`, or in the home without one, that come after the name `after`. None when
    /// `until` came first.
    pub fn list(
        &self,
        path: Option<&str>,
        after: Option<&str>,
        until: Instant,
    ) -> Result<Option<Page>, Unfit> {
        let at = match path.map(|path| self.walk(path)) {
            None => self.top()?,
            // It is listed before it is there.
            Some(Err(no)) if path == Some(FOLDBOTS) && no.problem == FolderProblem::Missing => {
                return Ok(Some((Vec::new(), false)));
            }
            Some(at) => at?,
        };
        let top = at.depth == 0;
        let mut folders = Vec::new();
        if top && after.is_none() {
            folders.push(self.foldbots(&at));
        }
        let after = after.filter(|after| !(top && *after == FOLDBOTS)).map(key);
        let Some(names) = names(&at.fd, until)? else {
            return Ok(None);
        };
        for (key, name) in names {
            if after.as_ref().is_some_and(|after| key <= *after) || (top && name == FOLDBOTS) {
                continue;
            }
            if Instant::now() > until {
                return Ok(None);
            }
            let Some(folder) = self.entry(&at, &name) else {
                continue;
            };
            if folders.len() == FOLDERS_MAX {
                return Ok(Some((folders, true)));
            }
            folders.push(folder);
        }
        Ok(Some((folders, false)))
    }

    /// The folder `path`, if a bot may work in it.
    pub fn fit(&self, path: &str) -> Result<Fit, Unfit> {
        let at = self.walk(path)?;
        if at.depth == 1 {
            return Err(top_folder());
        }
        match self.stands(&at) {
            Stands::Free => Ok(Fit {
                git: repository(&at.fd),
                id: at.id,
                path: at.path,
            }),
            Stands::Holds(no) => Err(no),
        }
    }

    /// Where the new folder `path` would be: nothing is there, and what is to hold it can.
    pub fn room_at(&self, path: &str) -> Result<PathBuf, Unfit> {
        check(path)?;
        let (holder, name) = path.rsplit_once('/').ok_or_else(top_folder)?;
        let at = self.walk(holder)?;
        let new = at.path.join(name);
        match statat(&at.fd, name, AtFlags::SYMLINK_NOFOLLOW) {
            Err(Errno::NOENT) if !self.names_taken.contains(&new) => Ok(new),
            // A phone does not learn which files there are.
            Ok(stat) if FileType::from_raw_mode(stat.st_mode) != FileType::Directory => Err(
                Unfit::new(FolderProblem::NotAllowed, "what is there is no folder"),
            ),
            Ok(_) | Err(Errno::NOENT) => {
                Err(Unfit::new(FolderProblem::Exists, "it is there already"))
            }
            Err(e) => Err(Unfit::cannot_work(format!("cannot look at it: {e}"))),
        }
    }

    /// The path in `FoldBots` of a new folder for `name`, with a number when there is one already.
    /// `FoldBots` is made when it is missing.
    pub fn fresh(&self, name: &str) -> Result<String, Unfit> {
        let home = self.top()?;
        match mkdirat(&home.fd, FOLDBOTS, Mode::RWXU) {
            Ok(()) => sync(&home.fd)?,
            Err(Errno::EXIST) => {}
            Err(e) => return Err(Unfit::cannot_work(format!("cannot make {FOLDBOTS}: {e}"))),
        }
        self.walk(FOLDBOTS)?;
        let slug = slug(name);
        for number in 1..FRESH_NUMBERS {
            let path = match number {
                1 => format!("{FOLDBOTS}/{slug}"),
                _ => format!("{FOLDBOTS}/{slug}-{number}"),
            };
            match self.room_at(&path) {
                Ok(_) => return Ok(path),
                // `FoldBots` will do, so it is the name that is not to be had.
                Err(no)
                    if matches!(
                        no.problem,
                        FolderProblem::Exists | FolderProblem::NotAllowed
                    ) => {}
                Err(no) => return Err(no),
            }
        }
        Err(Unfit::cannot_work(format!(
            "{FOLDBOTS} has too many folders named {slug}"
        )))
    }

    /// Whether `choice` asks for the folder `path`, which the node `made` or not.
    pub fn is_for(choice: &Choice, path: &str, made: bool) -> bool {
        match choice {
            Choice::Use { path: asked } => !made && asked == path,
            Choice::Make { path: asked } => made && asked == path,
            Choice::Fresh { name } => {
                let first = format!("{FOLDBOTS}/{}", slug(name));
                let number = path.strip_prefix(&first);
                made && number.is_some_and(|number| {
                    number.is_empty()
                        || number
                            .strip_prefix('-')
                            .is_some_and(|n| n.parse::<u32>().is_ok())
                })
            }
        }
    }

    /// Makes the folder `path`, this user's alone. One that is there already is
    /// [`Exists`](FolderProblem::Exists). With any other error the folder may be there, and is the
    /// node's to remove.
    pub fn make(&self, path: &str) -> Result<(), Unfit> {
        let (holder, name) = path.rsplit_once('/').ok_or_else(top_folder)?;
        let at = self.walk(holder)?;
        match mkdirat(&at.fd, name, Mode::RWXU) {
            Ok(()) => sync(&at.fd),
            Err(Errno::EXIST) => Err(Unfit::new(FolderProblem::Exists, "it is there already")),
            Err(e) => Err(Unfit::cannot_work(format!("cannot make it: {e}"))),
        }
    }

    /// Removes the folder `path` if it is empty, and says whether it is gone. It looks at no rule but
    /// the way there, through no link and no mount: a folder others can write by now goes all the
    /// same.
    pub fn remove(&self, path: &str) -> bool {
        let Some((holder, name)) = path.rsplit_once('/').filter(|_| check(path).is_ok()) else {
            return false;
        };
        let Ok(home) = open_folder(CWD, &self.home) else {
            return false;
        };
        let at = holder.split('/').try_fold(home, |at, name| step(&at, name));
        let at = match at {
            Ok(at) => at,
            Err(e) => return e == Errno::NOENT,
        };
        match unlinkat(&at, name, AtFlags::REMOVEDIR) {
            // It is gone. A disk that does not keep that brings back an empty folder at the worst.
            Ok(()) => {
                let _ = sync(&at);
                true
            }
            Err(e) => e == Errno::NOENT,
        }
    }

    /// The folder `path`, ordinary all the way.
    fn walk(&self, path: &str) -> Result<At, Unfit> {
        self.walk_from(path, REPOSITORIES)
    }

    /// [`Ground::walk`], following `left` more repositories that lead to another.
    fn walk_from(&self, path: &str, left: usize) -> Result<At, Unfit> {
        check(path)?;
        path.split('/')
            .try_fold(self.top()?, |at, name| self.enter(&at, name, left))
    }

    /// The home itself.
    fn top(&self) -> Result<At, Unfit> {
        if let Some(why) = &self.unseen {
            return Err(Unfit::cannot_work(format!(
                "no folder of the home is a bot's while it is not known where the home's hidden files \
                 lead: {why}"
            )));
        }
        let fail = |e: Errno| Unfit::cannot_work(format!("cannot open the home: {e}"));
        let fd = open_folder(CWD, &self.home).map_err(fail)?;
        let stat = fstat(&fd).map_err(fail)?;
        closed_to_others(&stat)?;
        // What holds the home or is the home, forbidden, forbids all of it.
        let mut above = self.home.ancestors();
        if let Some(what) = above.find_map(|at| self.never.get(&id_of(at)?)) {
            return Err(Unfit::new(
                FolderProblem::NotAllowed,
                format!("the home is in {what}"),
            ));
        }
        Ok(At {
            id: id(&stat),
            path: self.home.clone(),
            depth: 0,
            fd,
        })
    }

    /// The folder `name` of `at`, if it is ordinary. `name` passed [`check`].
    fn enter(&self, at: &At, name: &str, left: usize) -> Result<At, Unfit> {
        let not = |why: &str| Err(Unfit::new(FolderProblem::NotAllowed, why));
        if at.depth == 0 && PROGRAMS.contains(&name) {
            return not(OF_PROGRAMS);
        }
        let composed = ComposingNormalizerBorrowed::new_nfc().normalize(name);
        if composed != name && statat(&at.fd, &*composed, AtFlags::SYMLINK_NOFOLLOW).is_ok() {
            return not("its name reads the same as another beside it");
        }
        let fd = match step(&at.fd, name) {
            Ok(fd) => fd,
            Err(Errno::NOENT | Errno::NOTDIR) => {
                return Err(Unfit::new(FolderProblem::Missing, "it is not there"));
            }
            Err(Errno::LOOP) => return not("it, or one on the way, is a link"),
            Err(Errno::XDEV) => return not("it, or one on the way, is a mount"),
            Err(e) => return Err(Unfit::cannot_work(format!("cannot open it: {e}"))),
        };
        let stat = fstat(&fd).map_err(|e| Unfit::cannot_work(e.to_string()))?;
        let into = At {
            path: at.path.join(name),
            id: id(&stat),
            depth: at.depth + 1,
            fd,
        };
        if let Some(what) = self.never.get(&into.id) {
            return not(what);
        }
        if let Some(bot) = self.taken.get(&into.id) {
            return Err(Unfit::taken(bot, "works in it, or in one around it"));
        }
        closed_to_others(&stat)?;
        if any_of(&into.fd, &KEYS)? {
            return not("it has what a home has at its top, keys or startup files");
        }
        if bare(&into.fd)? {
            return not("it is a bare repository, or in one");
        }
        self.repository_is_ordinary(&into, left)?;
        Ok(into)
    }

    /// Whether the `.git` of `at`, if it has one, is its own, or leads to that of an ordinary folder
    /// that is no bot's.
    fn repository_is_ordinary(&self, at: &At, left: usize) -> Result<(), Unfit> {
        let not = |why: String| Err(Unfit::new(FolderProblem::NotAllowed, why));
        let git = match statat(&at.fd, ".git", AtFlags::SYMLINK_NOFOLLOW) {
            Err(Errno::NOENT) => return Ok(()),
            Err(e) => return Err(Unfit::cannot_work(format!("cannot look at its .git: {e}"))),
            Ok(stat) => stat,
        };
        let own = at.path.join(".git");
        let named = match FileType::from_raw_mode(git.st_mode) {
            FileType::Directory => own.clone(),
            FileType::RegularFile => {
                let text = small_file(&at.fd, ".git", LINK_FILE_MAX);
                let to = text
                    .as_deref()
                    .and_then(|text| text.strip_prefix(b"gitdir:"));
                match to.map(|to| at.path.join(OsStr::from_bytes(to.trim_ascii()))) {
                    Some(to) => to,
                    None => return not("its .git says no repository".into()),
                }
            }
            _ => return not("its .git is a link, or no file git reads".into()),
        };
        let real = |path: &Path| {
            path.canonicalize().map_err(|_| {
                let why = "its .git leads to no repository";
                Unfit::new(FolderProblem::NotAllowed, why)
            })
        };
        let named = real(&named)?;
        let points = named.join("commondir");
        let common = match small_file(CWD, &points, LINK_FILE_MAX) {
            Some(to) => real(&named.join(OsStr::from_bytes(to.trim_ascii())))?,
            // Git follows a link there, and reads more than this does.
            None if points.symlink_metadata().is_ok() => {
                return not("its repository names another in a way git does not write".into());
            }
            None => named.clone(),
        };
        if !named.starts_with(&common) {
            return not("its .git leads to more than one repository".into());
        }
        // What the launcher shows a bot is this folder, through whatever link it is reached.
        if real(&common.join("objects"))? != common.join("objects") {
            return not("the objects of its repository are a link".into());
        }
        if common == own {
            return Ok(());
        }
        // The folder whose own repository this is, or is a part of.
        let holder = common
            .ancestors()
            .filter(|at| at.file_name() == Some(OsStr::new(".git")))
            .last()
            .and_then(Path::parent)
            .and_then(|at| self.relative(at));
        let Some(left) = left.checked_sub(1) else {
            return not("its .git leads from repository to repository".into());
        };
        match holder.map(|holder| self.walk_from(&holder, left)) {
            Some(Ok(_)) => Ok(()),
            Some(Err(no)) => not(format!(
                "its repository is that of a folder that will not do: {}",
                no.why
            )),
            None => not("its repository is of no ordinary folder of the home".into()),
        }
    }

    /// Whether `at`, which is ordinary, can be chosen as far as what it holds goes.
    fn stands(&self, at: &At) -> Stands {
        if let Some(bot) = self.above_taken.get(&at.id) {
            return Stands::Holds(Unfit::taken(bot, "works inside it"));
        }
        let why = if let Some(what) = self.above_never.get(&at.id) {
            format!("it holds a folder no bot may have: {what}")
        } else if self.mounts.iter().any(|m| m.starts_with(&at.path)) {
            "it holds a mount".into()
        } else if at.depth > 1 && holds_copy(&at.fd) {
            "it holds a folder with what a home has at its top, keys or startup files".into()
        } else {
            return Stands::Free;
        };
        Stands::Holds(Unfit::new(FolderProblem::NotAllowed, why))
    }

    /// `name` in `at` as a list shows it, if it does.
    fn entry(&self, at: &At, name: &str) -> Option<Folder> {
        let folder = |is, git| Folder {
            name: name.to_owned(),
            is,
            git,
        };
        check(name).ok()?;
        check(&self.relative(&at.path.join(name))?).ok()?;
        match self.enter(at, name, REPOSITORIES) {
            Err(Unfit {
                problem: FolderProblem::TakenByBot,
                bot: Some(bot),
                ..
            }) => {
                let fd = step(&at.fd, name).ok()?;
                Some(folder(FolderIs::TakenByBot { bot }, repository(&fd)))
            }
            Err(_) => None,
            Ok(into) => {
                let is = match self.stands(&into) {
                    Stands::Holds(Unfit { bot: Some(_), .. }) => FolderIs::HoldsBot,
                    Stands::Holds(_) => FolderIs::OpenOnly,
                    Stands::Free if into.depth == 1 => FolderIs::OpenOnly,
                    Stands::Free => FolderIs::Free,
                };
                Some(folder(is, repository(&into.fd)))
            }
        }
    }

    /// `FoldBots`, which a list of the home always has.
    fn foldbots(&self, home: &At) -> Folder {
        self.entry(home, FOLDBOTS).unwrap_or(Folder {
            name: FOLDBOTS.into(),
            is: FolderIs::OpenOnly,
            git: false,
        })
    }
}

fn top_folder() -> Unfit {
    let why = "it is a folder of the first level of the home";
    Unfit::new(FolderProblem::TopFolder, why)
}

/// Puts `path` in `at`, and each folder above it in `above`, each once, under `what`.
fn mark(at: &mut HashMap<Id, String>, above: &mut HashMap<Id, String>, path: &Path, what: &str) {
    if let Some(id) = id_of(path) {
        at.entry(id).or_insert_with(|| what.to_owned());
    }
    for holder in path.ancestors().skip(1).filter_map(id_of) {
        above.entry(holder).or_insert_with(|| what.to_owned());
    }
}

fn id_of(path: &Path) -> Option<Id> {
    rustix::fs::stat(path).ok().map(|stat| id(&stat))
}

/// The folder that holds the programs of `folder`, when that is the `bin` of one set of them.
pub(crate) fn holds_programs(folder: &Path) -> Option<PathBuf> {
    let holder = folder.parent()?;
    let set = folder.file_name() == Some(OsStr::new("bin"))
        && BESIDE_BIN.iter().any(|name| holder.join(name).is_dir());
    set.then(|| holder.to_owned())
}

fn hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// Whether `name` shows as what it is: no character that hides, reorders or only looks like a space
/// ([`broker::git::shown`]), and none that ends in one.
fn plain(name: &str) -> bool {
    broker::git::for_owner(name, usize::MAX, false) == name && name.trim() == name
}

/// `path` as a path from the home on, before anything is looked at on disk: what is hidden is told
/// the same whether it is there or not.
fn check(path: &str) -> Result<(), Unfit> {
    let not = |why| Err(Unfit::new(FolderProblem::NotAllowed, why));
    let mut names = path.split('/');
    if names
        .clone()
        .any(|n| matches!(n, "" | "." | "..") || n.contains('\0'))
    {
        return not("it is no path from the home on");
    }
    if names.clone().any(hidden) {
        return not("it, or one on the way, is hidden");
    }
    if !names.clone().all(plain) {
        return not("its name, or one on the way, hides what it says");
    }
    if path.chars().count() > FOLDER_PATH_MAX || names.any(|name| name.len() > 255) {
        return Err(Unfit::cannot_work("its name is too long"));
    }
    Ok(())
}

fn closed_to_others(stat: &Stat) -> Result<(), Unfit> {
    let open = |why| Err(Unfit::new(FolderProblem::OthersCanWrite, why));
    if stat.st_uid != rustix::process::geteuid().as_raw() {
        return open("it, or one on the way, is another user's");
    }
    if stat.st_mode & 0o022 != 0 {
        return open("others can write in it, or in one on the way: chmod g-w,o-w closes it");
    }
    Ok(())
}

/// Whether `at` has one of `names`, whatever it is.
fn any_of(at: &OwnedFd, names: &[&str]) -> Result<bool, Unfit> {
    for name in names {
        match statat(at, *name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(_) => return Ok(true),
            Err(Errno::NOENT | Errno::NOTDIR) => {}
            Err(e) => return Err(Unfit::cannot_work(format!("cannot look inside it: {e}"))),
        }
    }
    Ok(false)
}

/// Whether a folder in `at` has [`KEYS`] at its top, as far as this looks ([`COPY_DEPTH`],
/// [`COPY_ENTRIES`], [`COPY_FOLDERS`]). Beyond a mount, through a link and in a `.git` it does not.
fn holds_copy(at: &OwnedFd) -> bool {
    let (mut entries, mut folders) = (0, 0);
    let mut ahead = VecDeque::from([(PathBuf::from("."), 0)]);
    while let Some((path, depth)) = ahead.pop_front() {
        folders += 1;
        if folders > COPY_FOLDERS {
            return false;
        }
        let Ok(fd) = step(at, path.as_path()) else {
            continue;
        };
        let Some(read) = readable(&fd).ok().and_then(|fd| Dir::read_from(fd).ok()) else {
            continue;
        };
        for entry in read.flatten() {
            entries += 1;
            if entries > COPY_ENTRIES {
                return false;
            }
            let name = entry.file_name().to_bytes();
            if matches!(name, b"." | b"..") {
                continue;
            }
            if depth > 0 && is_key(&fd, name) {
                return true;
            }
            let folder = matches!(entry.file_type(), FileType::Directory | FileType::Unknown);
            if folder && depth < COPY_DEPTH && name != b".git" {
                ahead.push_back((path.join(OsStr::from_bytes(name)), depth + 1));
            }
        }
    }
    false
}

/// Whether `name`, which is in `at`, is one of [`KEYS`], or holds one.
fn is_key(at: &OwnedFd, name: &[u8]) -> bool {
    KEYS.iter().any(|key| match key.split_once('/') {
        None => key.as_bytes() == name,
        Some((first, _)) => {
            first.as_bytes() == name && statat(at, *key, AtFlags::SYMLINK_NOFOLLOW).is_ok()
        }
    })
}

/// Whether git would take `at` itself for a repository.
fn bare(at: &OwnedFd) -> Result<bool, Unfit> {
    Ok(any_of(at, &["HEAD"])? && any_of(at, &["objects"])? && any_of(at, &["refs"])?)
}

fn repository(at: &OwnedFd) -> bool {
    statat(at, ".git", AtFlags::SYMLINK_NOFOLLOW).is_ok()
}

/// The bytes of a regular file of at most `max`, not followed through a link.
pub(crate) fn small_file(at: impl AsFd, name: impl rustix::path::Arg, max: u64) -> Option<Vec<u8>> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = std::fs::File::from(openat(at, name, flags, Mode::empty()).ok()?);
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = Vec::new();
    file.take(max + 1).read_to_end(&mut text).ok()?;
    (text.len() as u64 <= max).then_some(text)
}

fn open_folder(at: impl AsFd, path: &Path) -> rustix::io::Result<OwnedFd> {
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    openat(at, path, flags, Mode::empty())
}

/// The folder `name` of `at`, or a path from there on: no link, no mount. A subvolume of the same mount is a folder.
fn step(at: &OwnedFd, name: impl rustix::path::Arg + Copy) -> rustix::io::Result<OwnedFd> {
    let resolve = ResolveFlags::BENEATH
        | ResolveFlags::NO_SYMLINKS
        | ResolveFlags::NO_MAGICLINKS
        | ResolveFlags::NO_XDEV;
    // It opens a link itself, so what it is, is read of what was opened.
    let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut tries = 0;
    let fd = loop {
        match openat2(at, name, flags, Mode::empty(), resolve) {
            // A rename or a mount somewhere raced it.
            Err(Errno::AGAIN) if tries < RACES => tries += 1,
            opened => break opened?,
        }
    };
    match FileType::from_raw_mode(fstat(&fd)?.st_mode) {
        FileType::Directory => Ok(fd),
        FileType::Symlink => Err(Errno::LOOP),
        _ => Err(Errno::NOTDIR),
    }
}

fn sync(at: &OwnedFd) -> Result<(), Unfit> {
    readable(at)
        .and_then(rustix::fs::fsync)
        .map_err(|e| Unfit::cannot_work(format!("cannot write it to the disk: {e}")))
}

/// `at` opened to be read: what the walk opens is only a place.
fn readable(at: &OwnedFd) -> rustix::io::Result<OwnedFd> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    openat(at, ".", flags, Mode::empty())
}

/// What a name is sorted by.
fn key(name: &str) -> (String, String) {
    (name.to_lowercase(), name.to_owned())
}

/// The names in `at` that may be of folders, in order. None when `until` came first.
#[allow(clippy::type_complexity)]
fn names(
    at: &OwnedFd,
    until: Instant,
) -> Result<Option<BTreeSet<((String, String), String)>>, Unfit> {
    let fail = |e: Errno| Unfit::cannot_work(format!("cannot list it: {e}"));
    let fd = readable(at).map_err(fail)?;
    let mut names = BTreeSet::new();
    for entry in Dir::read_from(&fd).map_err(fail)? {
        if Instant::now() > until {
            return Ok(None);
        }
        let entry = entry.map_err(fail)?;
        let folder = matches!(entry.file_type(), FileType::Directory | FileType::Unknown);
        if let (true, Ok(name)) = (folder, entry.file_name().to_str()) {
            names.insert((key(name), name.to_owned()));
        }
    }
    Ok(Some(names))
}

/// `name` as the name of a folder: in lower case, without accents, a hyphen for what is neither
/// letter nor digit, and `bot` when nothing is left.
fn slug(name: &str) -> String {
    let apart = |text: &str| {
        DecomposingNormalizerBorrowed::new_nfd()
            .normalize(text)
            .into_owned()
    };
    // Once more after the small letters: that of `İ` brings an accent of its own.
    let small = apart(&apart(name).to_lowercase());
    let mut bare = String::new();
    for c in small
        .chars()
        .filter(|c| !('\u{300}'..='\u{36F}').contains(c))
    {
        if c.is_alphanumeric() && plain(c.encode_utf8(&mut [0; 4])) {
            bare.push(c);
        } else if !bare.is_empty() && !bare.ends_with('-') {
            bare.push('-');
        }
    }
    let whole = ComposingNormalizerBorrowed::new_nfc().normalize(&bare);
    let mut end = whole.len().min(FRESH_MAX);
    while !whole.is_char_boundary(end) {
        end -= 1;
    }
    match whole[..end].trim_end_matches('-') {
        "" => "bot".into(),
        slug => slug.into(),
    }
}

#[cfg(test)]
mod tests;
