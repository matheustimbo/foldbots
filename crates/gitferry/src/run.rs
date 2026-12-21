//! Running git: one way, with a cleared environment, every program git could run from config
//! switched off where this tool can, its own process group, a deadline, and bounded output.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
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
}

/// One git to run.
pub(crate) struct Git<'a> {
    base: &'a Base,
    git_dir: &'a Path,
    args: Vec<OsString>,
    env: Vec<(OsString, OsString)>,
    memory: Option<u64>,
}

#[derive(Debug)]
pub(crate) struct Output {
    /// `None` when a signal ended it.
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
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
    #[error("git could not run: {0}")]
    Io(#[from] io::Error),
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

    /// Runs git to its end or to `deadline`, feeding it `input`, and returns its exit and output.
    /// Past the deadline its whole process group is killed. When git ends, whatever it left in its
    /// group is killed too.
    pub(crate) fn run(
        self,
        input: Option<&mut (dyn Read + Send)>,
        deadline: Instant,
    ) -> Result<Output, RunError> {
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
                stop(&mut child, pid);
                return Err(io::Error::from(error).into());
            }
        }
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let keep = limits::OUTPUT;
        thread::scope(|scope| {
            if let (Some(mut stdin), Some(input)) = (stdin, input) {
                scope.spawn(move || {
                    // A git that stops reading closes the pipe; what it does then is its answer.
                    let _ = io::copy(input, &mut stdin);
                    let _ = stdin.flush();
                });
            }
            let out = scope.spawn(move || stdout.map(|s| bounded(s, keep)).unwrap_or_default());
            let err = scope.spawn(move || stderr.map(|s| bounded(s, keep)).unwrap_or_default());
            let ended = wait(&mut child, pid, deadline);
            let stdout = out.join().unwrap_or_default();
            let stderr = err.join().unwrap_or_default();
            match ended {
                Ok(Some(code)) => Ok(Output {
                    code: Some(code),
                    stdout,
                    stderr,
                }),
                Ok(None) => Ok(Output {
                    code: None,
                    stdout,
                    stderr,
                }),
                Err(error) => Err(error),
            }
        })
    }
}

/// Waits for git's end or the deadline, then kills its process group while git is a zombie,
/// so the group's id cannot have gone to another process yet, and reaps it.
fn wait(child: &mut Child, pid: Pid, deadline: Instant) -> Result<Option<i32>, RunError> {
    let mut pause = Duration::from_millis(1);
    loop {
        let exited = rustix::process::waitid(
            WaitId::Pid(pid),
            WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
        )
        .map_err(io::Error::from)?;
        if exited.is_some() {
            let _ = rustix::process::kill_process_group(pid, Signal::KILL);
            let status = child.wait()?;
            return Ok(status.code());
        }
        if Instant::now() >= deadline {
            stop(child, pid);
            return Err(RunError::Deadline);
        }
        thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(50));
    }
}

fn stop(child: &mut Child, pid: Pid) {
    let _ = rustix::process::kill_process_group(pid, Signal::KILL);
    let _ = child.wait();
}

/// Reads `stream` to its end and keeps its first `keep` bytes.
fn bounded(mut stream: impl Read, keep: usize) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return kept,
            Ok(n) => {
                let room = keep.saturating_sub(kept.len());
                kept.extend_from_slice(chunk.get(..n.min(room)).unwrap_or_default());
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return kept,
        }
    }
}
