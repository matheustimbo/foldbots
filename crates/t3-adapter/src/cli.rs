//! The `t3` command line, run with an environment built from nothing.

use crate::error::Result;
use crate::secret::SessionToken;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct T3Cli {
    binary: PathBuf,
    base_dir: PathBuf,
}

impl T3Cli {
    pub fn new(binary: impl Into<PathBuf>, base_dir: impl Into<PathBuf>) -> Self {
        Self {
            binary: binary.into(),
            base_dir: base_dir.into(),
        }
    }

    pub fn var(self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> Self {
        let _ = (key.as_ref(), value.as_ref());
        todo!()
    }

    pub fn command<I, S>(&self, args: I) -> tokio::process::Command
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let _ = args;
        todo!("{:?} {:?}", self.binary, self.base_dir)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    OrchestrationRead,
    OrchestrationOperate,
    SettingsWrite,
    ProvidersManage,
}

pub async fn issue_session(cli: &T3Cli, scopes: &[Scope], ttl: Duration) -> Result<SessionToken> {
    todo!("{cli:?} {scopes:?} {ttl:?}")
}
