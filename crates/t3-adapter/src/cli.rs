//! The `t3` command line, run with an environment built from nothing.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::PathBuf;
use std::process::{Output, Stdio};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process_group};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Child;

use crate::error::{Result, T3Error, short};
use crate::secret::SessionToken;

const CLI_TIMEOUT: Duration = Duration::from_secs(60);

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
    let output = run(cli.command(&args), cli.timeout)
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
/// its whole process group is stopped: SIGTERM first, so a wrapper such as the installed `t3` can
/// unmount what it mounted, and SIGKILL after `GRACE`.
async fn run(
    mut command: tokio::process::Command,
    timeout: Duration,
) -> std::io::Result<Option<Output>> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let group = child
        .id()
        .and_then(|id| i32::try_from(id).ok())
        .and_then(Pid::from_raw);
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let finished = tokio::time::timeout(timeout, async {
        let (status, stdout, stderr) =
            tokio::join!(child.wait(), read_all(stdout), read_all(stderr));
        status.map(|status| Output {
            status,
            stdout,
            stderr,
        })
    })
    .await;
    match finished {
        Ok(output) => output.map(Some),
        Err(_) => {
            stop_group(group, &mut child).await;
            Ok(None)
        }
    }
}

async fn read_all(pipe: Option<impl AsyncRead + Unpin>) -> Vec<u8> {
    let mut bytes = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_end(&mut bytes).await;
    }
    bytes
}

async fn stop_group(group: Option<Pid>, child: &mut Child) {
    if let Some(group) = group {
        let _ = kill_process_group(group, Signal::TERM);
    }
    let _ = tokio::time::timeout(GRACE, child.wait()).await;
    if let Some(group) = group {
        let _ = kill_process_group(group, Signal::KILL);
    }
    let _ = child.start_kill();
    let _ = child.wait().await;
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

    /// The installed `t3` is a shell wrapper around the real CLI. On a timeout the whole process
    /// group must go, not only the wrapper.
    #[tokio::test]
    async fn a_timed_out_cli_is_stopped_with_its_whole_process_group() {
        let dir = tempfile::tempdir().expect("temp dir");
        let script = dir.path().join("t3");
        let pid_file = dir.path().join("child.pid");
        std::fs::write(
            &script,
            "#!/bin/sh\n/usr/bin/sleep 300 &\necho $! > \"$PID_FILE\"\nwait\n",
        )
        .expect("script");
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .expect("script mode");
        let cli = T3Cli::new(&script, dir.path())
            .var("PID_FILE", &pid_file)
            .with_timeout(Duration::from_millis(500));

        let result = issue_session(&cli, &[], Duration::from_secs(60)).await;
        assert!(
            matches!(result, Err(T3Error::Cli { ref detail, .. }) if detail == "timed out"),
            "{result:?}"
        );
        let child = std::fs::read_to_string(&pid_file).expect("the wrapper started its child");
        let child = child.trim();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while alive(child) && std::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let survived = alive(child);
        if survived {
            let _ = std::process::Command::new("/usr/bin/kill")
                .args(["-KILL", child])
                .status();
        }
        assert!(
            !survived,
            "the wrapper's child {child} outlived the timeout"
        );
    }
}
