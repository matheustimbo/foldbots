//! The folder of a start that runs no turn: `--version`, or what an engine asks a provider from
//! another folder than the bot's project.
//!
//! Such a start needs nothing of the project, and must answer while a session of the bot is open:
//! an engine that gets no answer takes the provider for broken. So it takes no lock and runs over an
//! empty project of its own, with a git directory and a mount point of its own, in the same jail
//! over the same filter as a session. It shares the bot's state and exit with the session.
//!
//! The folder is `<private>/asks-<pid>-<n>`, locked while its launcher or its inner half lives and
//! removed when the run ends. One that a killed launcher left is unlocked once what it ran has
//! ended, and the next such start removes it. The
//! provider writes in the empty project and in the git directory, so it may leave folders there that
//! no one may enter, links, and folders as deep as it likes: what removes them opens every folder to
//! this user first, follows no link, crosses no mount, and holds a few descriptors at any depth.

use std::ffi::{CStr, CString};
use std::fs::{DirBuilder, File};
use std::io::ErrorKind;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, Dir, Mode, OFlags, RenameFlags, ResolveFlags};
use rustix::io::Errno;

use crate::owner::{Error, error};
use crate::settings::{Private, Settings};

/// What the names of these folders start with.
pub const PREFIX: &str = "asks-";

/// How many names one start tries: a folder just made may be taken for a left one by another start.
const TRIES: u32 = 100;

/// The folder of one start, removed when dropped.
pub struct Asks {
    at: PathBuf,
    lock: File,
}

impl Asks {
    /// Removes what killed launchers left in `private`, then makes a folder there.
    pub fn new(private: &Path) -> Result<Asks, Error> {
        clear(private);
        let fail = |e: std::io::Error| error!("cannot make a folder in {}: {e}", private.display());
        for n in 0..TRIES {
            let at = private.join(format!("{PREFIX}{}-{n}", std::process::id()));
            match make(&at) {
                Ok(Some(lock)) => return Ok(Asks { at, lock }),
                Ok(None) => {}
                Err(e) if matches!(e.kind(), ErrorKind::AlreadyExists | ErrorKind::NotFound) => {}
                Err(e) => return Err(fail(e)),
            }
        }
        Err(error!("no folder can be made in {}", private.display()))
    }

    /// What tells other starts that this folder is in use.
    pub fn lock(&self) -> &File {
        &self.lock
    }

    /// The bot's settings over this folder: an empty project, shown where the bot's own is, and
    /// everything the launcher makes for a run.
    pub fn settings(&self, bot: &Settings) -> Settings {
        Settings {
            inside: Some(bot.inside().to_path_buf()),
            project: self.at.join("project"),
            private: self.at.clone(),
            ..bot.clone()
        }
    }
}

impl Drop for Asks {
    fn drop(&mut self) {
        remove(&self.at);
    }
}

/// Makes the folder at `at` and locks it, or gives nothing when another start locked it first.
fn make(at: &Path) -> std::io::Result<Option<File>> {
    DirBuilder::new().mode(0o700).create(at)?;
    let lock = File::open(at)?;
    let locked = {
        // Here and not above, so that what is done before the lock is done before this too.
        #[cfg(test)]
        tests::before_the_lock();
        lock.try_lock()
    };
    if locked.is_err() {
        return Ok(None);
    }
    // Not found when another start took it for a left one before the lock. Made in what is locked,
    // not by its path: a third start's folder may have the name by then.
    rustix::fs::mkdirat(&lock, "project", Mode::RWXU)?;
    Ok(Some(lock))
}

/// Removes every folder of an earlier start that no one holds. What cannot be removed stays,
/// and is said.
fn clear(private: &Path) {
    for entry in std::fs::read_dir(private).into_iter().flatten().flatten() {
        if !entry.file_name().to_string_lossy().starts_with(PREFIX) {
            continue;
        }
        let at = entry.path();
        if let Ok(folder) = File::open(&at) {
            clear_one(&at, &folder);
        }
    }
}

/// Removes the folder at `at`, opened there as `folder`, and ends what is left of its start.
fn clear_one(at: &Path, folder: &File) {
    if folder.try_lock().is_err() {
        return;
    }
    // Its own start may have removed it since, and another made one of the same name, which runs. The
    // one that is locked and still there stays there: only who has its lock removes it.
    let is = |meta: std::fs::Metadata| (meta.dev(), meta.ino());
    let there = std::fs::symlink_metadata(at).map(is).ok();
    if there.is_none() || there != folder.metadata().map(is).ok() {
        return;
    }
    crate::handoff::reap(&Private(at).mount());
    remove(at);
}

/// Removes the folder at `at` and all below it, or says why it stays.
fn remove(at: &Path) {
    match remove_tree(at) {
        Err(e) if e.kind() != ErrorKind::NotFound => {
            crate::say(&format!("cannot remove {}: {e}", at.display()));
        }
        _ => {}
    }
}

/// Removes the folder at `at` and all below it, whatever a bot left there: this module's docs say
/// how.
pub fn remove_tree(at: &Path) -> std::io::Result<()> {
    opened(rustix::fs::CWD, at, ResolveFlags::empty())
        .and_then(|folder| empty(&folder))
        .map_err(std::io::Error::from)
        .and_then(|()| std::fs::remove_dir(at))
}

/// Opens the folder `name` of `parent`, never through a link of that name, which this user may
/// read, write and enter from then on.
fn opened<P: rustix::path::Arg>(
    parent: impl AsFd,
    name: P,
    resolve: ResolveFlags,
) -> Result<OwnedFd, Errno> {
    let folder = OFlags::DIRECTORY | OFlags::CLOEXEC;
    // One that no one may read opens so, and its mode is then changed by what was opened.
    let flags = folder | OFlags::PATH | OFlags::NOFOLLOW;
    let found = rustix::fs::openat2(parent, name, flags, Mode::empty(), resolve)?;
    let itself = format!("/proc/self/fd/{}", found.as_raw_fd());
    std::fs::set_permissions(itself, PermissionsExt::from_mode(0o700))
        .map_err(|e| Errno::from_io_error(&e).unwrap_or(Errno::IO))?;
    rustix::fs::openat(&found, ".", folder | OFlags::RDONLY, Mode::empty())
}

/// Removes everything in `folder`. A folder in it gives up its own folders to `folder` and goes, so
/// none is ever entered below another.
fn empty(folder: &OwnedFd) -> Result<(), Errno> {
    let mut moved = 0u64;
    loop {
        let names = names(folder)?;
        if names.is_empty() {
            return Ok(());
        }
        for name in names {
            if unlinked(folder, &name)? {
                continue;
            }
            let below = child(folder, &name)?;
            for inner in self::names(&below)? {
                if unlinked(&below, &inner)? {
                    continue;
                }
                // Moving a folder writes in it.
                child(&below, &inner)?;
                loop {
                    let to = format!("moved-{moved}");
                    moved += 1;
                    let alone = RenameFlags::NOREPLACE;
                    match rustix::fs::renameat_with(&below, &*inner, folder, &to, alone) {
                        Err(Errno::EXIST) => {}
                        done => break done?,
                    }
                }
            }
            rustix::fs::unlinkat(folder, &*name, AtFlags::REMOVEDIR)?;
        }
    }
}

/// The folder `name` that `parent` holds, unless something is mounted there.
fn child(parent: &OwnedFd, name: &CStr) -> Result<OwnedFd, Errno> {
    opened(parent, name, ResolveFlags::NO_XDEV)
}

/// Removes `name` of `folder` when it is no folder, and says whether it was none.
fn unlinked(folder: &OwnedFd, name: &CStr) -> Result<bool, Errno> {
    match rustix::fs::unlinkat(folder, name, AtFlags::empty()) {
        Ok(()) => Ok(true),
        Err(Errno::ISDIR | Errno::PERM) => Ok(false),
        Err(e) => Err(e),
    }
}

fn names(folder: &OwnedFd) -> Result<Vec<CString>, Errno> {
    let mut names = Vec::new();
    for entry in Dir::read_from(folder)? {
        let entry = entry?;
        if !matches!(entry.file_name().to_bytes(), b"." | b"..") {
            names.push(entry.file_name().to_owned());
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::cell::Cell;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use super::{Asks, Errno, PREFIX, Private, child, clear, clear_one};
    use crate::handoff::SEALS;
    use crate::handoff::tests::{holder, lives, plan_of};

    thread_local! {
        /// What happens once, right before this thread's next start locks the folder it opened.
        static THEN: Cell<Option<Box<dyn FnOnce()>>> = const { Cell::new(None) };
    }

    pub fn before_the_lock() {
        if let Some(then) = THEN.take() {
            then();
        }
    }

    #[test]
    fn a_folder_goes_with_its_start_and_a_left_one_with_the_next() {
        let private = tempfile::tempdir().unwrap();
        let names = || std::fs::read_dir(private.path()).unwrap().count();
        std::fs::create_dir(private.path().join("git")).unwrap();
        let left = private.path().join(format!("{PREFIX}1-0"));
        std::fs::create_dir_all(left.join("project/deep")).unwrap();
        let one = Asks::new(private.path()).unwrap();
        assert!(!left.exists(), "left by a killed launcher");
        let two = Asks::new(private.path()).unwrap();
        assert!(one.at.join("project").is_dir(), "in use, and removed");
        assert_ne!(one.at, two.at);
        drop(one);
        assert!(two.at.join("project").is_dir());
        drop(two);
        assert_eq!(names(), 1, "only the bot's own folder stays");
    }

    /// A start opens a folder that is then removed by its own start, and another start with the same
    /// process ID makes one of that name: neither that folder nor what runs over it is a left one's.
    #[test]
    fn a_folder_that_took_the_name_of_a_left_one_stays() {
        let private = tempfile::tempdir().unwrap();
        let at = private.path().join(format!("{PREFIX}1-0"));
        let plan = plan_of(&Private(&at).mount());
        for (replaced, stays) in [(true, true), (false, false)] {
            std::fs::create_dir_all(at.join("project")).unwrap();
            let opened = std::fs::File::open(&at).unwrap();
            if replaced {
                std::fs::remove_dir_all(&at).unwrap();
                std::fs::create_dir_all(at.join("project")).unwrap();
            }
            let mut runs = holder("foldbots-plan", &plan, SEALS);
            clear_one(&at, &opened);
            let there = at.join("project").is_dir();
            let lives = lives(&mut runs);
            assert_eq!((there, lives), (stays, stays), "replaced: {replaced}");
        }
    }

    /// Another start takes the folder for a left one before it is locked, and a third with the same
    /// process ID may make one of that name: the first works in neither, but in one that it holds.
    #[test]
    fn a_start_whose_folder_was_replaced_before_the_lock_takes_another() {
        for replaced in [true, false] {
            let private = tempfile::tempdir().unwrap();
            let root = private.path().to_path_buf();
            let first = root.join(format!("{PREFIX}{}-0", std::process::id()));
            THEN.set(Some(Box::new(move || {
                clear(&root);
                assert!(!first.exists(), "not locked yet, and kept");
                if replaced {
                    std::fs::create_dir(&first).unwrap();
                }
            })));
            let asks = Asks::new(private.path()).unwrap();
            assert!(THEN.take().is_none(), "no folder was opened");
            clear(private.path());
            let there = asks.at.join("project").is_dir();
            assert!(there, "in use, and removed; replaced: {replaced}");
        }
    }

    /// The folder has a `project` already when it is locked: another start's, so it is left as it is.
    #[test]
    fn a_start_works_in_no_project_that_another_made() {
        let private = tempfile::tempdir().unwrap();
        let first = private
            .path()
            .join(format!("{PREFIX}{}-0", std::process::id()));
        let others = first.join("project");
        let made = others.clone();
        THEN.set(Some(Box::new(move || {
            std::fs::create_dir(&made).unwrap();
            std::fs::write(made.join("file"), "another's").unwrap();
        })));
        let asks = Asks::new(private.path()).unwrap();
        assert!(THEN.take().is_none(), "no folder was opened");
        assert_ne!(asks.at, first);
        let project = asks.at.join("project");
        assert_eq!(std::fs::read_dir(project).unwrap().count(), 0);
        drop(asks);
        let kept = std::fs::read_to_string(others.join("file")).unwrap();
        assert_eq!(kept, "another's");
    }

    /// Whatever the umask lets through. It is the whole process's, so this runs in one of its own.
    #[test]
    fn the_folders_of_a_start_are_this_users_alone() {
        const ALONE: &str = "FOLDBOTS_ASKS_WITHOUT_UMASK";
        if std::env::var_os(ALONE).is_none() {
            let own = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "asks::tests::the_folders_of_a_start_are_this_users_alone",
                ])
                .env(ALONE, "1")
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&own.stdout);
            assert!(own.status.success(), "{said}");
            assert!(said.contains("1 passed"), "it ran nothing: {said}");
            return;
        }
        let private = tempfile::tempdir().unwrap();
        rustix::process::umask(rustix::fs::Mode::empty());
        let asks = Asks::new(private.path()).unwrap();
        for folder in [asks.at.clone(), asks.at.join("project")] {
            let mode = std::fs::metadata(&folder).unwrap().permissions().mode();
            assert_eq!(mode & 0o7777, 0o700, "{}", folder.display());
        }
    }

    fn mode(path: &Path, mode: u32) {
        std::fs::set_permissions(path, PermissionsExt::from_mode(mode)).unwrap();
    }

    /// What a provider may leave in its empty project: a folder no one may enter, in one no one
    /// may write, and a link to a folder that is not the start's.
    fn hostile(project: &Path, outside: &Path) {
        std::fs::create_dir_all(project.join("x/y")).unwrap();
        std::fs::write(project.join("x/y/file"), "").unwrap();
        std::os::unix::fs::symlink(outside, project.join("x/link")).unwrap();
        std::os::unix::fs::symlink(outside, project.join("link")).unwrap();
        for closed in ["x/y", "x"] {
            mode(&project.join(closed), 0);
        }
        mode(project, 0o500);
    }

    #[test]
    fn a_folder_the_provider_closed_goes_too_and_nothing_it_links_to() {
        let lab = tempfile::tempdir().unwrap();
        // The owner's own path to it may go through a link, as a home folder's does.
        std::os::unix::fs::symlink(lab.path(), lab.path().join("way")).unwrap();
        let (private, outside) = (lab.path().join("way/private"), lab.path().join("outside"));
        std::fs::create_dir(&private).unwrap();
        std::fs::create_dir_all(outside.join("kept")).unwrap();
        mode(&outside, 0o500);
        let left = private.join(format!("{PREFIX}1-0"));
        std::fs::create_dir_all(left.join("project")).unwrap();
        hostile(&left.join("project"), &outside);

        let one = Asks::new(&private).unwrap();
        assert!(!left.exists(), "one that a killed launcher left");
        hostile(&one.at.join("project"), &outside);
        drop(one);
        assert_eq!(std::fs::read_dir(&private).unwrap().count(), 0);
        let after = std::fs::metadata(&outside).unwrap().permissions().mode();
        assert_eq!(after & 0o7777, 0o500, "through a link");
        assert!(outside.join("kept").is_dir(), "through a link");
    }

    /// A link in the place of a left folder, and one that takes a folder's place as it is looked at.
    #[test]
    fn no_link_is_taken_for_a_folder() {
        let lab = tempfile::tempdir().unwrap();
        let (private, outside) = (lab.path().join("private"), lab.path().join("outside"));
        std::fs::create_dir(&private).unwrap();
        std::fs::create_dir_all(outside.join("kept")).unwrap();
        mode(&outside, 0o500);
        let link = format!("{PREFIX}1-0");
        std::os::unix::fs::symlink(&outside, private.join(&link)).unwrap();

        drop(Asks::new(&private).unwrap());
        let folder = std::fs::File::open(&private).unwrap().into();
        let link = std::ffi::CString::new(link).unwrap();
        assert_eq!(child(&folder, &link).unwrap_err(), Errno::NOTDIR);
        let after = std::fs::metadata(&outside).unwrap().permissions().mode();
        assert_eq!(after & 0o7777, 0o500, "through the link");
        assert!(outside.join("kept").is_dir(), "through the link");
    }

    #[test]
    fn a_mount_is_not_entered() {
        let root = std::fs::File::open("/").unwrap().into();
        assert_eq!(child(&root, c"proc").unwrap_err(), Errno::XDEV);
    }

    /// Deeper than a process may hold descriptors, and than one path may name.
    #[test]
    fn a_folder_of_any_depth_goes() {
        use rustix::fs::{Mode, OFlags, mkdirat, openat};
        let private = tempfile::tempdir().unwrap();
        let asks = Asks::new(private.path()).unwrap();
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let mut at = openat(
            rustix::fs::CWD,
            asks.at.join("project"),
            flags,
            Mode::empty(),
        )
        .unwrap();
        for _ in 0..5000 {
            mkdirat(&at, "d", Mode::RWXU).unwrap();
            at = openat(&at, "d", flags, Mode::empty()).unwrap();
        }
        drop(at);
        drop(asks);
        assert_eq!(std::fs::read_dir(private.path()).unwrap().count(), 0);
    }

    /// Many starts at once, each of which does `with` before it asks for a folder and `then` in it:
    /// each has a folder of its own, whoever clears meanwhile.
    fn race(with: impl Fn() + Sync, then: impl Fn() + Sync) {
        let private = tempfile::tempdir().unwrap();
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..50 {
                        with();
                        let asks = Asks::new(private.path()).unwrap();
                        then();
                        assert!(asks.at.join("project").is_dir());
                    }
                });
            }
        });
        assert_eq!(std::fs::read_dir(private.path()).unwrap().count(), 0);
    }

    #[test]
    fn starts_that_race_have_a_folder_each() {
        race(|| {}, || {});
    }

    /// The same, where one in ten stops right before the lock and one in ten once it has its folder,
    /// so that others come between.
    #[test]
    fn starts_that_race_and_stop_have_a_folder_each() {
        let stop = || {
            let now = std::time::UNIX_EPOCH.elapsed().unwrap();
            if now.subsec_micros().is_multiple_of(10) {
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
        };
        race(|| THEN.set(Some(Box::new(stop))), stop);
    }
}
