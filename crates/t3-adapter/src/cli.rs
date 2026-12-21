//! The `t3` command line, run with an environment built from nothing.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::PathBuf;
use std::process::{ExitStatus, Output, Stdio};
use std::time::Duration;

use broker::Slot;
use rustix::io::Errno;
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, ChildStderr, ChildStdout};
use tokio::sync::watch;

use crate::error::{Result, T3Error, short};
use crate::secret::SessionToken;

const CLI_TIMEOUT: Duration = Duration::from_secs(60);

/// The most standard output a `t3` command may write, in bytes. Past it the command fails. A
/// listing entry is about a kilobyte, so this holds some sixteen thousand.
pub const MAX_CLI_OUTPUT: usize = 16 * 1024 * 1024;

/// The most standard error a `t3` command may write, in bytes. Past it the command fails.
const MAX_CLI_STDERR: usize = 64 * 1024;

/// How long a timed-out command's process group gets to leave after SIGTERM, before SIGKILL.
const GRACE: Duration = Duration::from_secs(2);

/// One `t3` binary pointed at one T3 Code profile. Its processes inherit nothing: they see only
/// the variables given with [`T3Cli::var`], `T3CODE_HOME` set to the profile, and `--base-dir`.
/// Each command runs in its own process group. Debug output names the variables and never shows
/// their values.
#[derive(Clone)]
pub struct T3Cli {
    binary: PathBuf,
    base_dir: PathBuf,
    vars: Vec<(OsString, OsString)>,
    timeout: Duration,
}

impl fmt::Debug for T3Cli {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<_> = self.vars.iter().map(|(name, _)| name).collect();
        f.debug_struct("T3Cli")
            .field("binary", &self.binary)
            .field("base_dir", &self.base_dir)
            .field("vars", &names)
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl T3Cli {
    pub fn new(binary: impl Into<PathBuf>, base_dir: impl Into<PathBuf>) -> Self {
        Self {
            binary: binary.into(),
            base_dir: base_dir.into(),
            vars: Vec::new(),
            timeout: CLI_TIMEOUT,
        }
    }

    /// How long one command may run. Sixty seconds by default.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn var(mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> Self {
        self.vars
            .push((key.as_ref().to_owned(), value.as_ref().to_owned()));
        self
    }

    /// `t3 <args> --base-dir <profile>`, ready to run, in a process group of its own.
    pub fn command<I, S>(&self, args: I) -> tokio::process::Command
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut command = tokio::process::Command::new(&self.binary);
        command
            .args(args)
            .arg("--base-dir")
            .arg(&self.base_dir)
            .env_clear()
            .envs(self.vars.iter().map(|(key, value)| (key, value)))
            .env("T3CODE_HOME", &self.base_dir)
            .stdin(Stdio::null())
            .process_group(0)
            .kill_on_drop(true);
        command
    }
}

impl T3Cli {
    /// Runs `t3 <args>` to its end and returns what it wrote to standard output. A failure to
    /// start, a non-zero exit, or the timeout is an error that names `command`. `slot` is held
    /// until the command's process group is gone, also when this future is dropped first.
    pub(crate) async fn stdout(
        &self,
        command: &'static str,
        args: &[&str],
        slot: Slot,
    ) -> Result<Vec<u8>> {
        let failed = |detail: String| T3Error::Cli { command, detail };
        let output = run(self.command(args), self.timeout, Some(slot))
            .await
            .map_err(|error| failed(error.kind().to_string()))?
            .ok_or_else(|| failed("timed out".into()))?;
        if !output.status.success() {
            return Err(failed(output.status.to_string()));
        }
        Ok(output.stdout)
    }
}

/// What a session may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    OrchestrationRead,
    OrchestrationOperate,
    SettingsWrite,
    ProvidersManage,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::OrchestrationRead => "orchestration:read",
            Scope::OrchestrationOperate => "orchestration:operate",
            Scope::SettingsWrite => "settings:write",
            Scope::ProvidersManage => "providers:manage",
        }
    }
}

/// Issues a session with `t3 auth session issue --token-only`. The lifetime is rounded up to
/// whole minutes.
pub async fn issue_session(cli: &T3Cli, scopes: &[Scope], ttl: Duration) -> Result<SessionToken> {
    const COMMAND: &str = "auth session issue";
    let minutes = ttl.as_secs().div_ceil(60).max(1);
    let mut args = vec![
        "auth".to_owned(),
        "session".into(),
        "issue".into(),
        "--token-only".into(),
    ];
    args.extend(["--ttl".to_owned(), format!("{minutes}m")]);
    for scope in scopes {
        args.extend(["--scope".to_owned(), scope.as_str().to_owned()]);
    }
    let output = run(cli.command(&args), cli.timeout, None)
        .await
        .map_err(|error| T3Error::Cli {
            command: COMMAND,
            detail: error.kind().to_string(),
        })?
        .ok_or(T3Error::Cli {
            command: COMMAND,
            detail: "timed out".into(),
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let last = stderr
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or_default();
        return Err(T3Error::Cli {
            command: COMMAND,
            detail: format!("{}: {}", output.status, short(last.trim())),
        });
    }
    let token = String::from_utf8(output.stdout).map_err(|_| T3Error::Cli {
        command: COMMAND,
        detail: "the token is not UTF-8".into(),
    })?;
    let token = token.trim();
    if token.is_empty() || token.contains(char::is_whitespace) {
        return Err(T3Error::Cli {
            command: COMMAND,
            detail: "the output is not a single token".into(),
        });
    }
    Ok(SessionToken::new(token))
}

/// Runs a command to its end and returns its output, or `None` once `timeout` has passed. Then
/// its whole process group is stopped, as it is when the caller drops this future. A command
/// that ends on its own has what is left of its group killed before its leader is reaped. `slot`
/// is held until the group's leader is reaped.
async fn run(
    mut command: tokio::process::Command,
    timeout: Duration,
    slot: Option<Slot>,
) -> std::io::Result<Option<Output>> {
    let mut group = Group::spawn(command.stdout(Stdio::piped()).stderr(Stdio::piped()), slot)?;
    let (stdout, stderr) = group.pipes();
    let finished = tokio::time::timeout(timeout, async {
        tokio::try_join!(
            async {
                group.exited().await;
                Ok(())
            },
            read_bounded(stdout, MAX_CLI_OUTPUT),
            read_bounded(stderr, MAX_CLI_STDERR)
        )
    })
    .await;
    match finished {
        Ok(Ok(((), stdout, stderr))) => {
            // A helper the leader left behind would outlive the call: nothing else stops it.
            let status = group.reap().await?;
            Ok(Some(Output {
                status,
                stdout,
                stderr,
            }))
        }
        // Output past its bound, or a pipe that failed: the command goes now.
        Ok(Err(error)) => {
            group.stop().await;
            Err(error)
        }
        Err(_) => {
            group.stop().await;
            Ok(None)
        }
    }
}

/// Reads a pipe to its end. Past `max` bytes it fails at once, keeping nothing, so the caller
/// can stop the command instead of reading on.
async fn read_bounded(
    pipe: Option<impl AsyncRead + Unpin>,
    max: usize,
) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    if let Some(pipe) = pipe {
        pipe.take(max as u64 + 1).read_to_end(&mut bytes).await?;
    }
    if bytes.len() > max {
        return Err(std::io::Error::new(
            std::io::ErrorKind::FileTooLarge,
            "the output is over its bound",
        ));
    }
    Ok(bytes)
}

/// The process group of one command, from its spawn to its leader's reaping. The leader is reaped
/// only after the group's last signal, which kills what is left of the group. Until then the
/// kernel keeps the leader's id, which is the group's id, from passing to another process, so a
/// signal to the group cannot reach anyone else.
///
/// A group is stopped at most once: the stop owns the leader, runs on a task of its own, and the
/// caller waits on that task. Dropped before the reaping, as when the caller drops the command's
/// future, the group starts the stop if none has started, and a stop already running goes on.
/// The broker's slot for the call goes only when the stop has reaped the leader.
struct Group(Option<Leader>);

struct Leader {
    id: Pid,
    child: Child,
    /// Turns true once the leader has exited, unreaped. One blocking thread per leader waits for
    /// it, from the spawn until the leader exits.
    exit: watch::Receiver<bool>,
    /// Dropped with the leader, after its reaping.
    _slot: Option<Slot>,
}

impl Group {
    fn spawn(command: &mut tokio::process::Command, slot: Option<Slot>) -> std::io::Result<Self> {
        let child = command.spawn()?;
        let id = child
            .id()
            .and_then(|id| i32::try_from(id).ok())
            .and_then(Pid::from_raw)
            .ok_or_else(|| std::io::Error::other("the child has no process id"))?;
        let (exited, exit) = watch::channel(false);
        tokio::task::spawn_blocking(move || {
            while let Err(Errno::INTR) = waitid(
                WaitId::Pid(id),
                WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
            ) {}
            let _ = exited.send(true);
        });
        Ok(Self(Some(Leader {
            id,
            child,
            exit,
            _slot: slot,
        })))
    }

    fn leader(&mut self) -> &mut Leader {
        self.0
            .as_mut()
            .expect("the group is held until it is reaped")
    }

    fn pipes(&mut self) -> (Option<ChildStdout>, Option<ChildStderr>) {
        let child = &mut self.leader().child;
        (child.stdout.take(), child.stderr.take())
    }

    async fn exited(&self) {
        if let Some(leader) = &self.0 {
            leader.exited().await;
        }
    }

    /// Kills what is left of the group, then reaps the leader, which has exited.
    async fn reap(&mut self) -> std::io::Result<ExitStatus> {
        let leader = self.leader();
        leader.signal(Signal::KILL);
        leader.child.wait().await
    }

    /// Stops the group and waits for the stop, which goes on if this future is dropped.
    async fn stop(&mut self) {
        if let Some(leader) = self.0.take() {
            let _ = tokio::spawn(leader.stop()).await;
        }
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        let Some(leader) = self.0.take() else {
            return;
        };
        if leader.reaped() {
            return;
        }
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => {
                runtime.spawn(leader.stop());
            }
            // No runtime to wait on: the group goes at once. The leader is reaped after this,
            // when `kill_on_drop` drops it, and the slot goes with it now.
            Err(_) => leader.signal(Signal::KILL),
        }
    }
}

impl Leader {
    /// Tokio forgets the id once it has reaped the leader.
    fn reaped(&self) -> bool {
        self.child.id().is_none()
    }

    /// Signals the group, unless the leader is reaped and the id may belong to another process.
    fn signal(&self, signal: Signal) {
        if !self.reaped() {
            let _ = kill_process_group(self.id, signal);
        }
    }

    /// Resolves once the leader has exited, without reaping it.
    async fn exited(&self) {
        // A closed channel means the wait failed, and no exit will be seen: as good as exited.
        let _ = self.exit.clone().wait_for(|exited| *exited).await;
    }

    /// SIGTERM first, so a wrapper such as the installed `t3` can unmount what it mounted, SIGKILL
    /// after `GRACE`, and only then the reaping.
    async fn stop(mut self) {
        self.signal(Signal::TERM);
        let _ = tokio::time::timeout(GRACE, self.exited()).await;
        self.signal(Signal::KILL);
        let _ = self.child.wait().await;
    }
}

#[cfg(test)]
mod tests;
