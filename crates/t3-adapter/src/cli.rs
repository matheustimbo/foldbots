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
/// its whole process group is stopped, as it is when the caller drops this future. `slot` is
/// held until the group's leader is reaped.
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
/// only after the group's last signal. Until then the kernel keeps the leader's id, which is the
/// group's id, from passing to another process, so a signal to the group cannot reach anyone
/// else. Dropped before the reaping, as when the caller drops the command's future, it stops the
/// group on a task of its own, and the broker's slot for the call goes only when that task has
/// reaped the leader.
struct Group(Option<Leader>);

struct Leader {
    id: Pid,
    child: Child,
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
        Ok(Self(Some(Leader {
            id,
            child,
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

    async fn reap(&mut self) -> std::io::Result<ExitStatus> {
        self.leader().child.wait().await
    }

    async fn stop(&mut self) {
        self.leader().stop().await;
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        let Some(mut leader) = self.0.take() else {
            return;
        };
        if leader.reaped() {
            return;
        }
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => {
                runtime.spawn(async move { leader.stop().await });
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

    /// Resolves once the leader has exited, without reaping it. The wait runs on a blocking thread,
    /// which stays until the leader exits, even when this future is dropped.
    async fn exited(&self) {
        let id = self.id;
        let _ = tokio::task::spawn_blocking(move || {
            while let Err(Errno::INTR) = waitid(
                WaitId::Pid(id),
                WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
            ) {}
        })
        .await;
    }

    /// SIGTERM first, so a wrapper such as the installed `t3` can unmount what it mounted, SIGKILL
    /// after `GRACE`, and only then the reaping.
    async fn stop(&mut self) {
        self.signal(Signal::TERM);
        let _ = tokio::time::timeout(GRACE, self.exited()).await;
        self.signal(Signal::KILL);
        let _ = self.child.wait().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_shows_variable_names_and_no_values() {
        let cli = T3Cli::new("/opt/t3", "/tmp/profile").var("API_KEY", "tok-secret-123");
        let shown = format!("{cli:?}");
        assert!(shown.contains("API_KEY"), "{shown}");
        assert!(!shown.contains("tok-secret-123"), "{shown}");
    }

    fn alive(pid: &str) -> bool {
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|stat| stat.rsplit(") ").next().map(|rest| !rest.starts_with('Z')))
            .unwrap_or(false)
    }

    /// A stand-in `t3` in `dir` that runs `body`, its environment pointing `PID_FILE`,
    /// `LEADER_FILE`, and `TERM_FILE` into `dir`.
    ///
    /// A test thread that forks while another writes its script keeps the script open for
    /// writing in the child until the child execs, and running the script then fails with
    /// ETXTBSY. So this returns once the script has run, with `probe`, which makes it exit.
    fn stand_in(dir: &std::path::Path, body: &str) -> T3Cli {
        let script = dir.join("t3");
        std::fs::write(
            &script,
            format!("#!/bin/sh\n[ \"$1\" != probe ] || exit 0\n{body}"),
        )
        .expect("script");
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .expect("script mode");
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while let Err(error) = std::process::Command::new(&script).arg("probe").status() {
            assert!(
                error.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && std::time::Instant::now() < deadline,
                "the stand-in does not run: {error}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        ["PID_FILE", "LEADER_FILE", "TERM_FILE"]
            .into_iter()
            .fold(T3Cli::new(&script, dir), |cli, name| {
                cli.var(name, dir.join(name))
            })
    }

    /// The contents of `dir/name` once the stand-in has written it.
    async fn written(dir: &std::path::Path, name: &str) -> String {
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            if let Ok(text) = std::fs::read_to_string(dir.join(name))
                && text.ends_with('\n')
            {
                return text.trim().to_owned();
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the stand-in never wrote {name}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Waits up to 3 s for `pid` to die. Kills it, the test's own `sleep`, if it does not.
    async fn outlived(pid: &str) -> bool {
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while alive(pid) && std::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let survived = alive(pid);
        if survived {
            let _ = std::process::Command::new("/usr/bin/kill")
                .args(["-KILL", pid])
                .status();
        }
        survived
    }

    const WRAPPER: &str = "trap 'echo term > \"$TERM_FILE\"; exit 0' TERM\n\
                           /usr/bin/sleep 300 &\necho $! > \"$PID_FILE\"\nwait\n";

    /// The installed `t3` is a shell wrapper around the real CLI. On a timeout the whole process
    /// group must go, not only the wrapper.
    #[tokio::test]
    async fn a_timed_out_cli_is_stopped_with_its_whole_process_group() {
        let dir = tempfile::tempdir().expect("temp dir");
        let cli = stand_in(dir.path(), WRAPPER).with_timeout(Duration::from_millis(500));
        let result = issue_session(&cli, &[], Duration::from_secs(60)).await;
        assert!(
            matches!(result, Err(T3Error::Cli { ref detail, .. }) if detail == "timed out"),
            "{result:?}"
        );
        let child = written(dir.path(), "PID_FILE").await;
        assert!(
            !outlived(&child).await,
            "the wrapper's child {child} outlived the timeout"
        );
    }

    /// A caller that drops the call, as an outer timeout does, stops the group like a timeout
    /// does: SIGTERM first, so the wrapper can tidy up, and nothing of the group left after.
    #[tokio::test]
    async fn a_dropped_cli_call_stops_its_whole_process_group() {
        let dir = tempfile::tempdir().expect("temp dir");
        let cli = stand_in(dir.path(), WRAPPER);
        let call = issue_session(&cli, &[], Duration::from_secs(60));
        let _ = tokio::time::timeout(Duration::from_millis(500), call).await;
        let child = written(dir.path(), "PID_FILE").await;
        assert!(
            !outlived(&child).await,
            "the wrapper's child {child} outlived the dropped call"
        );
        assert!(
            dir.path().join("TERM_FILE").exists(),
            "the wrapper got no SIGTERM"
        );
    }

    #[tokio::test]
    async fn standard_error_past_its_bound_fails_the_command() {
        let dir = tempfile::tempdir().expect("temp dir");
        let cli = stand_in(
            dir.path(),
            "/usr/bin/head -c \"$STDERR_BYTES\" /dev/zero >&2\necho out\n",
        );
        for (bytes, fits) in [(MAX_CLI_STDERR, true), (MAX_CLI_STDERR + 1, false)] {
            let cli = cli.clone().var("STDERR_BYTES", bytes.to_string());
            let result = cli.stdout("listing", &["x"], Slot::untracked()).await;
            assert_eq!(result.is_ok(), fits, "{bytes}: {result:?}");
        }
    }

    /// A command past its output bound is stopped at once, not left to run to its timeout while
    /// the rest of its output is read and dropped.
    #[tokio::test]
    async fn output_past_its_bound_stops_the_command_at_once() {
        let dir = tempfile::tempdir().expect("temp dir");
        let over = MAX_CLI_STDERR + 1;
        let cli = stand_in(
            dir.path(),
            &format!(
                "echo $$ > \"$PID_FILE\"\n/usr/bin/head -c {over} /dev/zero >&2\n\
                 exec /usr/bin/sleep 300\n"
            ),
        )
        .with_timeout(Duration::from_secs(6));
        let started = std::time::Instant::now();
        let result = cli.stdout("listing", &["x"], Slot::untracked()).await;
        let took = started.elapsed();
        let pid = written(dir.path(), "PID_FILE").await;
        let survived = outlived(&pid).await;
        assert!(
            matches!(result, Err(T3Error::Cli { ref detail, .. }) if detail != "timed out"),
            "{result:?}"
        );
        assert!(took < Duration::from_secs(4), "stopped after {took:?}");
        assert!(!survived, "the command {pid} outlived its overflow");
    }

    /// A leader that exits while a descendant in a session of its own holds its output open stays
    /// unreaped until its group has been stopped. Until it is reaped, its id, which is the group's
    /// id, cannot pass to another process, so the group stop cannot signal someone else.
    #[tokio::test]
    async fn a_leader_is_not_reaped_while_its_group_may_still_be_signalled() {
        let dir = tempfile::tempdir().expect("temp dir");
        let cli = stand_in(
            dir.path(),
            "echo $$ > \"$LEADER_FILE\"\n/usr/bin/setsid /usr/bin/sleep 300 &\n\
             echo $! > \"$PID_FILE\"\n",
        )
        .with_timeout(Duration::from_millis(1500));
        let call =
            tokio::spawn(async move { issue_session(&cli, &[], Duration::from_secs(60)).await });
        let leader = written(dir.path(), "LEADER_FILE").await;
        let detached = written(dir.path(), "PID_FILE").await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        let unreaped = std::path::Path::new("/proc").join(&leader).exists();
        let result = call.await.expect("the call ran");
        let reaped_after = !std::path::Path::new("/proc").join(&leader).exists();
        let _ = std::process::Command::new("/usr/bin/kill")
            .args(["-KILL", &detached])
            .status();
        assert!(
            unreaped,
            "the leader {leader} was reaped while its group could still be signalled"
        );
        assert!(
            matches!(result, Err(T3Error::Cli { ref detail, .. }) if detail == "timed out"),
            "{result:?}"
        );
        assert!(reaped_after, "the leader {leader} was never reaped");
    }
}
