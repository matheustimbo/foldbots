//! What the launcher reads of the owner's repository, with git, before the bot starts.

use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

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

/// Variables that would point git at another repository, work tree, index or object store than
/// the one in the folder it runs in. The rest of the launcher's environment passes on, so git
/// reads the owner's own global and system config.
const REDIRECTS: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_CEILING_DIRECTORIES",
    "GIT_DISCOVERY_ACROSS_FILESYSTEM",
    "GIT_PREFIX",
];

/// The owner's git, run by an absolute path.
#[derive(Debug, Clone)]
pub struct Git {
    pub program: PathBuf,
    /// Variables set on top of the launcher's own environment, such as a test's `HOME`.
    pub env: Vec<(String, String)>,
}

impl Git {
    /// Runs git in `dir` with `args`, no pager, no terminal prompt, and no optional index write.
    /// Only commands that read config, refs or paths are run, so no hook and no `core.fsmonitor`
    /// runs.
    pub fn run<S: AsRef<OsStr>>(&self, dir: &Path, args: &[S]) -> Result<Output, Error> {
        let mut command = Command::new(&self.program);
        for name in REDIRECTS {
            command.env_remove(name);
        }
        command
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .arg("--no-pager")
            .arg("-C")
            .arg(dir)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| error!("cannot run {}: {e}", self.program.display()))
    }

    /// The home folder git expands `~` against.
    pub fn home(&self) -> Option<PathBuf> {
        match self.env.iter().rev().find(|(k, _)| k == "HOME") {
            Some((_, home)) => Some(PathBuf::from(home)),
            None => std::env::var_os("HOME").map(PathBuf::from),
        }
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
/// work tree is not `project`, is an error.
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
    if canonical(Path::new(top))? != canonical(project)? {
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
mod tests {
    #![allow(clippy::unwrap_used)]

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
        let git = Git {
            program: "/usr/bin/git".into(),
            env: vec![
                ("HOME".into(), home.to_str().unwrap().into()),
                ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ],
        };
        (project, git)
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
        let git = Git {
            program: "/usr/bin/git".into(),
            env: vec![
                ("HOME".into(), home.to_str().unwrap().into()),
                ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ],
        };
        let error = read(&git, &project).unwrap_err();
        assert!(error.0.contains("objects/info/alternates"), "{error}");
        std::fs::write(project.join(".git/objects/info/alternates"), "").unwrap();
        assert!(
            read(&git, &project).is_ok(),
            "an empty alternates file borrows nothing"
        );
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

    #[test]
    fn a_ref_name_that_would_leave_its_folder_is_refused() {
        assert!(plain_ref_name("main"));
        assert!(plain_ref_name("feat/x"));
        for bad in ["", "../x", "a//b", "a/./b", "a/..", "/abs", "a\0b"] {
            assert!(!plain_ref_name(bad), "{bad:?}");
        }
    }
}
