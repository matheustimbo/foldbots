//! The `t3` command line, run with an environment built from nothing.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use crate::error::{Result, T3Error, short};
use crate::secret::SessionToken;

const CLI_TIMEOUT: Duration = Duration::from_secs(60);

/// One `t3` binary pointed at one T3 Code profile. Its processes inherit nothing: they see only
/// the variables given with [`T3Cli::var`], `T3CODE_HOME` set to the profile, and `--base-dir`.
#[derive(Clone, Debug)]
pub struct T3Cli {
    binary: PathBuf,
    base_dir: PathBuf,
    vars: Vec<(OsString, OsString)>,
}

impl T3Cli {
    pub fn new(binary: impl Into<PathBuf>, base_dir: impl Into<PathBuf>) -> Self {
        Self {
            binary: binary.into(),
            base_dir: base_dir.into(),
            vars: Vec::new(),
        }
    }

    pub fn var(mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> Self {
        self.vars
            .push((key.as_ref().to_owned(), value.as_ref().to_owned()));
        self
    }

    /// `t3 <args> --base-dir <profile>`, ready to run.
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
    let output = tokio::time::timeout(CLI_TIMEOUT, cli.command(&args).output())
        .await
        .map_err(|_| T3Error::Cli {
            command: COMMAND,
            detail: "timed out".into(),
        })?
        .map_err(|error| T3Error::Cli {
            command: COMMAND,
            detail: error.kind().to_string(),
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
