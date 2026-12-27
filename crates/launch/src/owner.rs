//! What the launcher reads of the owner's repository, with git, before the bot starts.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Weak, mpsc};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process_group};

/// A launcher failure, with what went wrong in words.
#[derive(Debug, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// Makes an [`Error`] from a format string.
macro_rules! error {
    ($($arg:tt)*) => { $crate::owner::Error(format!($($arg)*)) };
}
pub(crate) use error;

/// Settings on every git the launcher runs, so that git runs no program: `core.fsmonitor`
/// runs whenever git reads the index, `rev-parse --shared-index-path` included (an experiment
/// in the work's evidence); hooks run from a path that is no folder; the untracked cache writes;
/// and an empty `core.askPass` asks no program for a password.
pub const NOTHING_RUNS: [&str; 4] = [
    "core.fsmonitor=false",
    "core.hooksPath=/dev/null",
    "core.untrackedCache=false",
    "core.askPass=",
];

/// Kept by whoever waits for a git run. Dropped, it ends that git with its process group.
#[derive(Debug, Default)]
pub struct Waiting(Arc<()>);

impl Waiting {
    pub fn caller(&self) -> Caller {
        Caller(Arc::downgrade(&self.0))
    }
}

/// What a git run watches: whether its [`Waiting`] is still kept.
#[derive(Debug, Clone)]
pub struct Caller(Weak<()>);

/// How often a git run looks at its [`Caller`].
const LOOK: Duration = Duration::from_millis(5);

impl Caller {
    /// [`Command::output`] in a process group of its own, killed whole once the caller is gone.
    fn output(&self, command: &mut Command) -> std::io::Result<Output> {
        let mut child = command
            .process_group(0)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let (stdout, stderr) = (reader(child.stdout.take()), reader(child.stderr.take()));
        let ended = (|| {
            let stdout = self.wait(|| stdout.try_recv().ok())??;
            let stderr = self.wait(|| stderr.try_recv().ok())??;
            // The child is reaped only here, so until then its ID names its group and no other.
            let status = self.wait(|| child.try_wait().transpose())??;
            Ok(Output {
                status,
                stdout,
                stderr,
            })
        })();
        if ended.is_err() {
            if let Some(group) = Pid::from_raw(child.id() as i32) {
                let _ = kill_process_group(group, Signal::KILL);
            }
            let _ = child.wait();
        }
        ended
    }

    /// Asks `ready` until it answers, or fails once the caller is gone.
    fn wait<T>(&self, mut ready: impl FnMut() -> Option<T>) -> std::io::Result<T> {
        loop {
            if self.0.strong_count() == 0 {
                return Err(std::io::Error::other("stopped: its caller no longer waits"));
            }
            if let Some(found) = ready() {
                return Ok(found);
            }
            std::thread::sleep(LOOK);
        }
    }
}

/// Reads `pipe` to its end on a thread of its own, which a process that keeps the pipe open
/// holds without holding the caller.
fn reader(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<std::io::Result<Vec<u8>>> {
    let (say, read) = mpsc::channel();
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let ended = pipe.map_or(Ok(0), |mut pipe| pipe.read_to_end(&mut all));
        let _ = say.send(ended.map(|_| all));
    });
    read
}

/// The owner's git, run by an absolute path.
#[derive(Debug, Clone)]
pub struct Git {
    pub program: PathBuf,
    /// The owner's home folder, where git reads the owner's global config.
    pub home: PathBuf,
    /// The search path git runs with.
    pub path: OsString,
    /// Whom each run ends with. With none, a run takes as long as git does.
    pub caller: Option<Caller>,
}

impl Git {
    /// Runs git in `dir` with `args`, from a cleared environment: the owner's home, the search
    /// path, no terminal prompt and no optional index write. Nothing of the launcher's caller
    /// reaches it, so no `GIT_DIR`, `GIT_CONFIG_GLOBAL` or `GIT_CONFIG_COUNT` points it elsewhere.
    /// Git reads the system, global, local and worktree config from their default places: the
    /// system file, `~/.gitconfig` and `~/.config/git/config`. An owner whose own environment
    /// sets `XDG_CONFIG_HOME`, `GIT_CONFIG_GLOBAL`, `GIT_CONFIG_SYSTEM` or `GIT_CONFIG_NOSYSTEM`
    /// has config the launcher does not read: the crate's "Not guaranteed" says so.
    ///
    /// Git runs no program of the owner's: [`NOTHING_RUNS`] turns off the monitor that reading
    /// the index starts, hooks and the untracked cache, and the commands the launcher runs read
    /// config, refs and paths only, so no editor, pager or credential helper is asked for.
    pub fn run<S: AsRef<OsStr>>(&self, dir: &Path, args: &[S]) -> Result<Output, Error> {
        let mut command = Command::new(&self.program);
        command
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", &self.path)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .arg("--no-pager");
        for setting in NOTHING_RUNS {
            command.args(["-c", setting]);
        }
        command.arg("-C").arg(dir).args(args).stdin(Stdio::null());
        match &self.caller {
            None => command.output(),
            Some(caller) => caller.output(&mut command),
        }
        .map_err(|e| error!("cannot run {}: {e}", self.program.display()))
    }

    /// [`Git::run`], failing unless git exits 0, with its output as text.
    pub fn text<S: AsRef<OsStr>>(&self, dir: &Path, args: &[S]) -> Result<String, Error> {
        let out = self.run(dir, args)?;
        if !out.status.success() {
            return Err(error!(
                "git {} in {} failed: {}",
                args.iter()
                    .map(|a| a.as_ref().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" "),
                dir.display(),
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        String::from_utf8(out.stdout).map_err(|_| error!("git printed a path that is not UTF-8"))
    }
}

/// Where the owner's `HEAD` points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Head {
    /// A branch under `refs/heads/`, with its commit, or none while the branch is unborn.
    Branch {
        name: String,
        commit: Option<String>,
    },
    Detached(String),
}

/// The owner's repository, as the bot's git directory starts from it.
#[derive(Debug, Clone)]
pub struct Owner {
    /// The repository's common git directory: where its objects and refs live.
    pub common_dir: PathBuf,
    /// The index of the project's work tree, if it has one.
    pub index: Option<PathBuf>,
    pub head: Head,
    /// `sha1` or `sha256`.
    pub object_format: String,
    /// The shared index a split index names (`core.splitIndex`), if the index is split.
    pub shared_index: Option<PathBuf>,
}

impl Owner {
    pub fn objects(&self) -> PathBuf {
        self.common_dir.join("objects")
    }
}

/// Reads the owner's repository at `project`: none when the project has no `.git`. A `.git` file
/// (a linked worktree) is followed as git follows it. A `.git` that git cannot read, or whose
/// work tree is not `project`, is an error. `project` is named as it resolves: a link that was put on its
/// way since leads to a repository that is not the project's.
pub fn read(git: &Git, project: &Path) -> Result<Option<Owner>, Error> {
    match std::fs::symlink_metadata(project.join(".git")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(error!("cannot read {}/.git: {e}", project.display())),
        Ok(_) => {}
    }
    let found = git.text(
        project,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-common-dir",
            "--git-path",
            "index",
            "--show-object-format",
        ],
    )?;
    let lines: Vec<&str> = found.lines().collect();
    let [top, common, index, format] = lines[..] else {
        return Err(error!("git rev-parse printed {} lines, not 4", lines.len()));
    };
    let canonical = |p: &Path| {
        p.canonicalize()
            .map_err(|e| error!("cannot resolve {}: {e}", p.display()))
    };
    if canonical(Path::new(top))? != project {
        return Err(error!(
            "the project's .git belongs to the work tree {top}, not to the project {}",
            project.display()
        ));
    }
    if !matches!(format, "sha1" | "sha256") {
        return Err(error!(
            "the owner's repository uses the object format {format}"
        ));
    }
    let common_dir = canonical(Path::new(common))?;
    if !common_dir.join("objects").is_dir() {
        return Err(error!(
            "the owner's repository has no objects folder in {common}"
        ));
    }
    borrows_nothing(&common_dir)?;
    let index = Some(PathBuf::from(index)).filter(|p| p.is_file());
    let shared = git.text(
        project,
        &["rev-parse", "--path-format=absolute", "--shared-index-path"],
    )?;
    let shared_index = Some(shared.trim_end_matches('\n'))
        .filter(|p| !p.is_empty())
        .map(PathBuf::from);
    let head = read_head(git, project)?;
    Ok(Some(Owner {
        common_dir,
        index,
        head,
        object_format: format.to_owned(),
        shared_index,
    }))
}

/// The jail shows the owner's own `objects` folder alone, so objects it borrows from another
/// store through `objects/info/alternates` would be missing inside. Any byte but white space in
/// that file refuses the start.
fn borrows_nothing(common_dir: &Path) -> Result<(), Error> {
    let file = common_dir.join("objects/info/alternates");
    match std::fs::read(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(error!("cannot read {}: {e}", file.display())),
        Ok(text) if text.iter().all(u8::is_ascii_whitespace) => Ok(()),
        Ok(_) => Err(error!(
            "the owner's repository borrows objects from other stores, named in {}. The jail \
             shows only its own objects folder, so the bot's git could not read them. Copy them \
             in with `git repack -a -d` and empty that file",
            file.display()
        )),
    }
}

fn read_head(git: &Git, project: &Path) -> Result<Head, Error> {
    let commit = git.run(project, &["rev-parse", "-q", "--verify", "HEAD^{commit}"])?;
    let commit = commit
        .status
        .success()
        .then(|| String::from_utf8_lossy(&commit.stdout).trim().to_owned());
    let symbolic = git.run(project, &["symbolic-ref", "-q", "HEAD"])?;
    if !symbolic.status.success() {
        return commit
            .map(Head::Detached)
            .ok_or_else(|| error!("the owner's HEAD is neither a branch nor a commit"));
    }
    let target = String::from_utf8_lossy(&symbolic.stdout).trim().to_owned();
    let name = target
        .strip_prefix("refs/heads/")
        .filter(|name| plain_ref_name(name))
        .ok_or_else(|| error!("the owner's HEAD points at {target:?}, not at a branch"))?;
    Ok(Head::Branch {
        name: name.to_owned(),
        commit,
    })
}

/// A branch name the launcher writes as a path: no empty, `.` or `..` component, no NUL.
pub fn plain_ref_name(name: &str) -> bool {
    !name.contains('\0')
        && name
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used)]

    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use super::{Git, plain_ref_name, read};

    /// A repository with one commit in a fresh folder, and the git that reads it, both with a
    /// home of their own and an empty environment.
    fn repo(lab: &Path) -> (PathBuf, Git) {
        let home = lab.join("home");
        let project = lab.join("project");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("f"), "x\n").unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["add", "f"],
            &[
                "-c",
                "user.name=lab",
                "-c",
                "user.email=lab@example.invalid",
                "commit",
                "-qm",
                "i",
            ],
        ] {
            run(&home, &project, args);
        }
        (project, lab_git(&home))
    }

    /// The launcher's git for a lab whose owner's home is `home`.
    pub(crate) fn lab_git(home: &Path) -> Git {
        Git {
            program: "/usr/bin/git".into(),
            home: home.to_path_buf(),
            path: "/usr/bin:/bin".into(),
            caller: None,
        }
    }

    fn run(home: &Path, dir: &Path, args: &[&str]) {
        let status = Command::new("/usr/bin/git")
            .env_clear()
            .env("HOME", home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .arg("-C")
            .arg(dir)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}");
    }

    #[test]
    fn a_plain_repository_has_no_shared_index() {
        let lab = tempfile::tempdir().unwrap();
        let (project, git) = repo(lab.path());
        let owner = read(&git, &project).unwrap().unwrap();
        assert_eq!(owner.shared_index, None);
    }

    #[test]
    fn a_split_index_is_found_with_its_shared_index() {
        let lab = tempfile::tempdir().unwrap();
        let (project, git) = repo(lab.path());
        run(
            &lab.path().join("home"),
            &project,
            &["update-index", "--split-index"],
        );
        let owner = read(&git, &project).unwrap().unwrap();
        let shared = owner.shared_index.expect("a shared index");
        assert!(
            shared.is_absolute() && shared.is_file(),
            "{}",
            shared.display()
        );
        assert!(shared.starts_with(&owner.common_dir));
    }

    #[test]
    fn an_owner_that_borrows_objects_is_refused() {
        let lab = tempfile::tempdir().unwrap();
        let (source, _) = repo(&lab.path().join("source"));
        let home = lab.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let project = lab.path().join("project");
        let shared = [
            "clone",
            "-q",
            "--shared",
            source.to_str().unwrap(),
            project.to_str().unwrap(),
        ];
        run(&home, lab.path(), &shared);
        let git = lab_git(&home);
        let error = read(&git, &project).unwrap_err();
        assert!(error.0.contains("objects/info/alternates"), "{error}");
        std::fs::write(project.join(".git/objects/info/alternates"), "").unwrap();
        assert!(
            read(&git, &project).is_ok(),
            "an empty alternates file borrows nothing"
        );
    }

    /// A link put on the way to the project leads to another repository, and that one is not the project's.
    #[test]
    fn a_repository_behind_a_link_on_the_way_is_refused() {
        let lab = tempfile::tempdir().unwrap();
        let lab = lab.path().canonicalize().unwrap();
        let (_, git) = repo(&lab.join("real"));
        std::os::unix::fs::symlink("real", lab.join("above")).unwrap();
        let error = read(&git, &lab.join("above/project")).unwrap_err();
        assert!(error.0.contains("belongs to the work tree"), "{error}");
    }

    #[test]
    fn a_core_worktree_elsewhere_is_refused_and_one_naming_the_project_is_not() {
        let lab = tempfile::tempdir().unwrap();
        let (project, git) = repo(lab.path());
        let elsewhere = lab.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        let home = lab.path().join("home");
        run(
            &home,
            &project,
            &["config", "core.worktree", elsewhere.to_str().unwrap()],
        );
        let error = read(&git, &project).unwrap_err();
        assert!(error.0.contains("belongs to the work tree"), "{error}");
        run(&home, &project, &["config", "core.worktree", ".."]);
        assert!(read(&git, &project).unwrap().is_some());
    }

    /// A program the owner's config names, which writes a line to `mark` when it runs.
    fn canary(at: &Path, mark: &Path) {
        std::fs::write(at, format!("#!/bin/sh\necho ran >>{}\n", mark.display())).unwrap();
        std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// `git rev-parse --shared-index-path` reads the index, and reading the index runs
    /// `core.fsmonitor`, even when the index is not split. The owner's git that the launcher
    /// runs reads, and runs nothing of the owner's config: the monitor, a hook, an editor or a
    /// pager. The control is the owner's own `git status`.
    #[test]
    fn reading_the_owner_runs_none_of_its_programs() {
        let lab = tempfile::tempdir().unwrap();
        let (project, git) = repo(lab.path());
        let home = lab.path().join("home");
        let mark = lab.path().join("mark");
        canary(&lab.path().join("mon.sh"), &mark);
        let mon = lab.path().join("mon.sh");
        for (key, value) in [
            ("core.fsmonitor", mon.to_str().unwrap()),
            ("core.pager", mon.to_str().unwrap()),
            ("core.editor", mon.to_str().unwrap()),
            ("core.askPass", mon.to_str().unwrap()),
            ("core.hooksPath", lab.path().to_str().unwrap()),
        ] {
            run(&home, &project, &["config", key, value]);
        }
        for hook in ["post-index-change", "reference-transaction"] {
            canary(&lab.path().join(hook), &mark);
        }
        read(&git, &project).unwrap().unwrap();
        assert!(
            !mark.exists(),
            "the launcher's git ran a program of the owner's"
        );
        run(&home, &project, &["status", "--porcelain"]);
        assert!(mark.exists(), "control: the owner's git status ran nothing");
    }

    /// Git starts from a cleared environment: the owner's home, the search path, and the two
    /// variables that keep it from prompting and from writing the index. Nothing of the
    /// launcher's caller, `GIT_CONFIG_GLOBAL`, `GIT_DIR` or `GIT_CONFIG_COUNT` included, reaches
    /// it: the test runs under cargo, whose variables would show.
    #[test]
    fn git_starts_from_a_cleared_environment() {
        let lab = tempfile::tempdir().unwrap();
        let recorder = lab.path().join("git");
        let out = lab.path().join("env");
        std::fs::write(
            &recorder,
            format!("#!/bin/sh\n/usr/bin/env >{}\n", out.display()),
        )
        .unwrap();
        std::fs::set_permissions(&recorder, std::fs::Permissions::from_mode(0o755)).unwrap();
        let git = Git {
            program: recorder,
            home: "/lab/home".into(),
            path: "/usr/bin:/bin".into(),
            caller: None,
        };
        // Another test's fork can hold the script open for writing until it execs.
        let busy = |e: &super::Error| e.0.contains("Text file busy");
        let mut tries = 0;
        while let Err(e) = git.run(lab.path(), &["config", "--list"]) {
            tries += 1;
            assert!(busy(&e) && tries < 100, "{e}");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let env = std::fs::read_to_string(&out).unwrap();
        // Only counts leave the test: the caller's environment is not the lab's to print.
        let expected = ["GIT_OPTIONAL_LOCKS", "GIT_TERMINAL_PROMPT", "HOME", "PATH"];
        let names: Vec<&str> = env
            .lines()
            .filter_map(|l| l.split_once('=').map(|(k, _)| k))
            .filter(|k| !["PWD", "SHLVL", "_"].contains(k))
            .collect();
        let others = names.iter().filter(|k| !expected.contains(k)).count();
        assert_eq!(others, 0, "{others} variables of the caller reached git");
        assert_eq!(names.len(), expected.len(), "a variable is missing");
        assert!(env.contains("HOME=/lab/home\n") && env.contains("PATH=/usr/bin:/bin\n"));
    }

    #[test]
    fn a_ref_name_that_would_leave_its_folder_is_refused() {
        assert!(plain_ref_name("main"));
        assert!(plain_ref_name("feat/x"));
        for bad in ["", "../x", "a//b", "a/./b", "a/..", "/abs", "a\0b"] {
            assert!(!plain_ref_name(bad), "{bad:?}");
        }
    }
}
