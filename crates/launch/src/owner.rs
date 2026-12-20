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
    let index = Some(PathBuf::from(index)).filter(|p| p.is_file());
    let head = read_head(git, project)?;
    Ok(Some(Owner {
        common_dir,
        index,
        head,
        object_format: format.to_owned(),
    }))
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
    use super::plain_ref_name;

    #[test]
    fn a_ref_name_that_would_leave_its_folder_is_refused() {
        assert!(plain_ref_name("main"));
        assert!(plain_ref_name("feat/x"));
        for bad in ["", "../x", "a//b", "a/./b", "a/..", "/abs", "a\0b"] {
            assert!(!plain_ref_name(bad), "{bad:?}");
        }
    }
}
