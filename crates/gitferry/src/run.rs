//! Running git: one way, with a cleared environment, every program git could run from config
//! switched off where this tool can, its own process group, a deadline, and bounded output.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Resource, Rlimit, Signal, WaitId, WaitIdOptions};

use crate::limits;

/// What every git this tool runs is given. Nothing of the tool's own environment reaches git.
#[derive(Clone, Debug)]
pub(crate) struct Base {
    /// The git program, by absolute path.
    pub git: PathBuf,
    /// `PATH` for git and what it starts, such as a remote helper.
    pub path: OsString,
    /// An empty folder the tool owns: `HOME` and the working folder.
    pub home: PathBuf,
    /// An empty folder the tool owns: `core.hooksPath`, so no hook runs.
    pub hooks: PathBuf,
    /// The most bytes of a git's standard output kept. More is an error, never a cut.
    pub output: usize,
    /// Set once the caller no longer waits: a git that may be stopped is stopped.
    pub cancel: Arc<AtomicBool>,
}

impl Base {
    pub(crate) fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

/// How a git is stopped at its deadline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    /// Killed at once, also when the caller stops waiting. For gits that write only to the
    /// tool's own folders.
    Kill,
    /// Asked to end (`SIGTERM`), so git removes its lock files, and killed after
    /// [`limits::GRACE`]. Never stopped because the caller left: once started, it runs to its
    /// end or its deadline. For gits that write to the owner's repository or a remote.
    Gently,
}

/// One git to run.
pub(crate) struct Git<'a> {
    base: &'a Base,
    git_dir: &'a Path,
    args: Vec<OsString>,
    env: Vec<(OsString, OsString)>,
    memory: Option<u64>,
    stop: Stop,
}

#[derive(Debug)]
pub(crate) struct Output {
    /// `None` when a signal ended it.
    pub code: Option<i32>,
    /// Empty when it went to a reader instead (see [`Git::stream`]).
    pub stdout: Vec<u8>,
    /// Cut to [`Base::output`] bytes: it is only ever shown.
    pub stderr: Vec<u8>,
}

impl Output {
    pub(crate) fn ok(&self) -> bool {
        self.code == Some(0)
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum RunError {
    #[error("git did not end by its deadline")]
    Deadline,
    #[error("the caller stopped waiting")]
    Cancelled,
    #[error("git said more than the bound on its output")]
    Overflow,
    #[error("git could not run: {0}")]
    Io(#[from] io::Error),
}

/// Where a git's standard output goes.
enum Sink<'s> {
    /// Kept whole, up to the bound; past it, [`RunError::Overflow`].
    Keep,
    /// Handed over as it comes, chunk by chunk, none of it kept.
    Each(&'s mut (dyn FnMut(&[u8]) + Send)),
}

impl<'a> Git<'a> {
    /// Git with `git_dir` as its repository, named by `GIT_DIR`, never found from a folder.
    pub(crate) fn new(base: &'a Base, git_dir: &'a Path) -> Self {
        let hooks = base.hooks.as_os_str();
        let mut args: Vec<OsString> = Vec::new();
        for (key, value) in [
            ("core.hooksPath", hooks),
            ("core.fsmonitor", OsStr::new("false")),
            ("core.untrackedCache", OsStr::new("false")),
            ("gc.auto", OsStr::new("0")),
            ("maintenance.auto", OsStr::new("false")),
        ] {
            let mut setting = OsString::from(key);
            setting.push("=");
            setting.push(value);
            args.extend(["-c".into(), setting]);
        }
        args.extend([
            "-c".into(),
            format!("core.maxTreeDepth={}", limits::TREE_DEPTH).into(),
        ]);
        Self {
            base,
            git_dir,
            args,
            env: Vec::new(),
            memory: None,
            stop: Stop::Kill,
        }
    }

    pub(crate) fn arg(mut self, arg: impl Into<OsString>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub(crate) fn args<I: IntoIterator<Item = S>, S: Into<OsString>>(mut self, args: I) -> Self {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    /// Variables on top of the base, which they may replace.
    pub(crate) fn envs(mut self, env: &[(OsString, OsString)]) -> Self {
        self.env.extend_from_slice(env);
        self
    }

    /// Bounds git's address space. Set before git reads its input, so a git fed on standard input
    /// meets the bound before the input can make it allocate.
    pub(crate) fn memory(mut self, bytes: u64) -> Self {
        self.memory = Some(bytes);
        self
    }

    /// Stops this git as [`Stop::Gently`] says: for a git that writes where a kill would leave a
    /// lock or a half-written file behind.
    pub(crate) fn gently(mut self) -> Self {
        self.stop = Stop::Gently;
        self
    }

    /// Runs git to its end or to `deadline`, feeding it `input`, and returns its exit and output.
    /// Output past the bound is [`RunError::Overflow`].
    pub(crate) fn run(
        self,
        input: Option<&mut (dyn Read + Send)>,
        deadline: Instant,
    ) -> Result<Output, RunError> {
        self.execute(input, deadline, Sink::Keep)
    }

    /// [`Git::run`], with standard output handed to `each` as it comes instead of kept.
    pub(crate) fn stream(
        self,
        input: Option<&mut (dyn Read + Send)>,
        deadline: Instant,
        each: &mut (dyn FnMut(&[u8]) + Send),
    ) -> Result<Output, RunError> {
        self.execute(input, deadline, Sink::Each(each))
    }

    /// Past the deadline, or once the caller left for a git that may be killed, its whole process
    /// group is stopped. When git ends, whatever it left in its group is killed too.
    fn execute(
        self,
        input: Option<&mut (dyn Read + Send)>,
        deadline: Instant,
        sink: Sink<'_>,
    ) -> Result<Output, RunError> {
        if self.stop == Stop::Kill && self.base.cancelled() {
            return Err(RunError::Cancelled);
        }
        let mut command = Command::new(&self.base.git);
        command
            .args(&self.args)
            .env_clear()
            .env("PATH", &self.base.path)
            .env("HOME", &self.base.home)
            .env("GIT_DIR", self.git_dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("LC_ALL", "C")
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .current_dir(&self.base.home)
            .process_group(0)
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn()?;
        let pid = Pid::from_child(&child);
        if let Some(bytes) = self.memory {
            let limit = Rlimit {
                current: Some(bytes),
                maximum: Some(bytes),
            };
            if let Err(error) = rustix::process::prlimit(Some(pid), Resource::As, limit) {
                kill(&mut child, pid);
                return Err(io::Error::from(error).into());
            }
        }
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let bound = self.base.output;
        let cancel = (self.stop == Stop::Kill).then_some(&*self.base.cancel);
        let stop = self.stop;
        thread::scope(|scope| {
            if let (Some(mut stdin), Some(input)) = (stdin, input) {
                scope.spawn(move || {
                    // A git that stops reading closes the pipe; what it does then is its answer.
                    let _ = io::copy(input, &mut stdin);
                    let _ = stdin.flush();
                });
            }
            let out = scope.spawn(move || match (stdout, sink) {
                (Some(stream), Sink::Keep) => keep(stream, bound),
                (Some(stream), Sink::Each(each)) => {
                    hand_over(stream, each);
                    (Vec::new(), false)
                }
                (None, _) => (Vec::new(), false),
            });
            let err = scope.spawn(move || stderr.map(|s| keep(s, bound).0).unwrap_or_default());
            let ended = wait(&mut child, pid, deadline, stop, cancel);
            let (stdout, overflowed) = out.join().unwrap_or_default();
            let stderr = err.join().unwrap_or_default();
            let code = ended?;
            if overflowed {
                return Err(RunError::Overflow);
            }
            Ok(Output {
                code,
                stdout,
                stderr,
            })
        })
    }
}

/// Waits for git's end, the deadline, or the caller's leaving, then kills its process group while
/// git is a zombie, so the group's id cannot have gone to another process yet, and reaps it.
fn wait(
    child: &mut Child,
    pid: Pid,
    deadline: Instant,
    stop: Stop,
    cancel: Option<&AtomicBool>,
) -> Result<Option<i32>, RunError> {
    let mut pause = Duration::from_millis(1);
    let mut asked_at: Option<Instant> = None;
    loop {
        let exited = rustix::process::waitid(
            WaitId::Pid(pid),
            WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
        )
        .map_err(io::Error::from)?;
        if exited.is_some() {
            let _ = rustix::process::kill_process_group(pid, Signal::KILL);
            let status = child.wait()?;
            return match asked_at {
                Some(_) => Err(RunError::Deadline),
                None => Ok(status.code()),
            };
        }
        let now = Instant::now();
        if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
            kill(child, pid);
            return Err(RunError::Cancelled);
        }
        match (stop, asked_at) {
            (Stop::Kill, _) if now >= deadline => {
                kill(child, pid);
                return Err(RunError::Deadline);
            }
            (Stop::Gently, None) if now >= deadline => {
                let _ = rustix::process::kill_process_group(pid, Signal::TERM);
                asked_at = Some(now);
            }
            (Stop::Gently, Some(asked)) if now >= asked + limits::GRACE => {
                kill(child, pid);
                return Err(RunError::Deadline);
            }
            _ => {}
        }
        thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(50));
    }
}

fn kill(child: &mut Child, pid: Pid) {
    let _ = rustix::process::kill_process_group(pid, Signal::KILL);
    let _ = child.wait();
}

/// Reads `stream` to its end and keeps its first `bound` bytes; whether there was more.
fn keep(mut stream: impl Read, bound: usize) -> (Vec<u8>, bool) {
    let mut kept = Vec::new();
    let mut more = false;
    let mut chunk = [0u8; 64 * 1024];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return (kept, more),
            Ok(n) => {
                let room = bound.saturating_sub(kept.len());
                more |= n > room;
                kept.extend_from_slice(chunk.get(..n.min(room)).unwrap_or_default());
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return (kept, more),
        }
    }
}

/// Reads `stream` to its end, handing each chunk to `each`.
fn hand_over(mut stream: impl Read, each: &mut (dyn FnMut(&[u8]) + Send)) {
    let mut chunk = [0u8; 64 * 1024];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => each(chunk.get(..n).unwrap_or_default()),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}
