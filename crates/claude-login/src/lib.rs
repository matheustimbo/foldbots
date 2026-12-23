//! The login of the Claude Code installed on this computer, read for its access token alone.
//!
//! The launcher reads it at each session of a bot whose owner chose `claude-login-in-jail`, and the
//! exit at each model call of that bot, to accept that token and no other. Both read it here, so
//! they agree on what a login is.
//!
//! - **Only the access token leaves this crate.** The file also holds a refresh token, which can
//!   make new logins and log the owner out. It is never put in a value of its own, and the bytes
//!   read are overwritten before [`read`] returns (`tests/memory.rs` looks for them).
//! - **The file is only read.** Nothing here writes, renews or locks it. Claude Code renews it when
//!   the owner uses it.
//! - **A file someone else could have planted or read is refused**: a link, another user's, one
//!   open to group or others, or anything but a regular file. The checks are on the open file, so
//!   the file checked is the file read.
//! - **No error, and no `Debug`, holds a byte of the file.**
//! - **Linux only.** On macOS Claude Code keeps its login in the Keychain, which this does not
//!   read: [`supported`] says so.
//!
//! Not guaranteed: that no copy of the bytes stays in freed memory of this process. The overwrite
//! is plain writes, and an [`AccessToken`] is not overwritten when it is dropped.

use std::fmt;
use std::fs::OpenOptions;
use std::hint::black_box;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rustix::fs::OFlags;
use rustix::io::Errno;
use serde::Deserialize;

/// The login's name in Claude Code's configuration folder.
pub const FILE: &str = ".credentials.json";

/// The variable Claude Code takes an access token from. It sends it as `authorization: Bearer`, to
/// the address in `ANTHROPIC_BASE_URL` too, unless `ANTHROPIC_API_KEY` is set, which goes before it
/// (measured with 2.1.354).
pub const TOKEN_VARIABLE: &str = "CLAUDE_CODE_OAUTH_TOKEN";

/// A file larger than this is no login.
const MAX_FILE: u64 = 64 * 1024;

/// A longer token is not one: it goes in a header and in one variable of an environment.
const MAX_TOKEN: usize = 8 * 1024;

/// Why there is no token to use. It names the file, and never says what the file holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginError {
    path: PathBuf,
    why: Why,
}

/// What is wrong with a login.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Missing,
    Link,
    NotAFile,
    /// It belongs to this user, not to the one who runs this.
    Owner(u32),
    /// Its mode, which lets group or others in.
    Open(u32),
    Unreadable(ErrorKind),
    TooLarge,
    NotALogin,
    NoAccessToken,
}

impl LoginError {
    pub fn why(&self) -> Why {
        self.why
    }
}

impl fmt::Display for LoginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the Claude Code login {} ", self.path.display())?;
        match self.why {
            Why::Missing => f.write_str(
                "is not there: sign in with Claude Code on this computer, or name its \
                 configuration folder in claude_config_dir",
            ),
            Why::Link => f.write_str("is a link: it must be the file itself"),
            Why::NotAFile => f.write_str("is not a regular file"),
            Why::Owner(owner) => write!(f, "belongs to user {owner}, not to the one running this"),
            Why::Open(mode) => write!(
                f,
                "has mode {mode:o}, which lets others in: make it private with chmod 600"
            ),
            Why::Unreadable(kind) => write!(f, "cannot be read: {kind}"),
            Why::TooLarge => write!(f, "is larger than {MAX_FILE} bytes"),
            Why::NotALogin => f.write_str(
                "is not the JSON Claude Code writes: sign in with Claude Code again, and if this \
                 stays, this version of Claude Code writes another form",
            ),
            Why::NoAccessToken => f.write_str(
                "holds no access token of a Claude account: sign in with Claude Code on this \
                 computer",
            ),
        }
    }
}

impl std::error::Error for LoginError {}

/// The access token of a login. Its `Debug` hides it, and it has no `Display`.
#[derive(Clone)]
pub struct AccessToken(String);

impl AccessToken {
    /// The token itself, for the one place that hands it on.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Whether `authorization`, a header's value, is exactly `Bearer <this token>`. The time it
    /// takes depends on the lengths alone.
    pub fn is_bearer(&self, authorization: &[u8]) -> bool {
        let Some(sent) = authorization.strip_prefix(b"Bearer ") else {
            return false;
        };
        sent.len() == self.0.len()
            && black_box(
                sent.iter()
                    .zip(self.0.as_bytes())
                    .fold(0, |differs, (a, b)| differs | (a ^ b)),
            ) == 0
    }
}

impl fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccessToken(<redacted>)")
    }
}

/// What this crate takes of a login.
#[derive(Clone, Debug)]
pub struct Login {
    pub token: AccessToken,
    /// When the token stops working, if the file says.
    expires: Option<SystemTime>,
}

impl Login {
    /// Whether the file says the token no longer works at `now`.
    pub fn expired(&self, now: SystemTime) -> bool {
        self.expires.is_some_and(|expires| expires <= now)
    }
}

/// The fields read. serde passes over every other, the refresh token among them, without keeping
/// it.
#[derive(Deserialize)]
struct File<'a> {
    #[serde(rename = "claudeAiOauth", borrow)]
    account: Option<Account<'a>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Account<'a> {
    #[serde(borrow)]
    access_token: Option<&'a str>,
    /// Milliseconds since 1970.
    expires_at: Option<u64>,
}

/// Why this computer's Claude Code keeps no login this crate can read, if it does not.
pub fn supported() -> Result<(), &'static str> {
    supported_on(std::env::consts::OS)
}

fn supported_on(os: &str) -> Result<(), &'static str> {
    match os {
        "linux" => Ok(()),
        "macos" => Err(
            "on macOS Claude Code keeps its login in the Keychain, which this version does not \
             read: claude-login-in-jail works on Linux only",
        ),
        _ => Err("claude-login-in-jail works on Linux only"),
    }
}

/// Reads the login at `path`.
pub fn read(path: &Path) -> Result<Login, LoginError> {
    let fail = |why| LoginError {
        path: path.to_owned(),
        why,
    };
    // No link followed, no FIFO waited on, no terminal taken.
    let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(path)
        .map_err(|e| {
            fail(match Errno::from_io_error(&e) {
                Some(Errno::LOOP) => Why::Link,
                Some(Errno::NOENT) => Why::Missing,
                _ => Why::Unreadable(e.kind()),
            })
        })?;
    let meta = file
        .metadata()
        .map_err(|e| fail(Why::Unreadable(e.kind())))?;
    judge(
        meta.is_file(),
        meta.uid(),
        meta.mode(),
        rustix::process::geteuid().as_raw(),
    )
    .map_err(fail)?;
    // Room for the largest file at once: a buffer that grew would leave copies behind.
    let mut bytes = Vec::with_capacity(MAX_FILE as usize + 1);
    let login = file
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| Why::Unreadable(e.kind()))
        .and_then(|_| parse(&bytes));
    bytes.fill(0);
    black_box(&bytes);
    login.map_err(fail)
}

/// Whether a file with this owner and mode may hold the login of `me`.
fn judge(regular: bool, owner: u32, mode: u32, me: u32) -> Result<(), Why> {
    if !regular {
        return Err(Why::NotAFile);
    }
    if owner != me {
        return Err(Why::Owner(owner));
    }
    if mode & 0o077 != 0 {
        return Err(Why::Open(mode & 0o7777));
    }
    Ok(())
}

fn parse(bytes: &[u8]) -> Result<Login, Why> {
    if bytes.len() as u64 > MAX_FILE {
        return Err(Why::TooLarge);
    }
    // serde_json's error may quote the file, so it goes no further.
    let file: File = serde_json::from_slice(bytes).map_err(|_| Why::NotALogin)?;
    let account = file.account.ok_or(Why::NoAccessToken)?;
    let token = account
        .access_token
        .filter(|token| !token.is_empty())
        .ok_or(Why::NoAccessToken)?;
    if token.len() > MAX_TOKEN || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Why::NotALogin);
    }
    Ok(Login {
        token: AccessToken(token.to_owned()),
        expires: account
            .expires_at
            .and_then(|ms| UNIX_EPOCH.checked_add(Duration::from_millis(ms))),
    })
}

#[cfg(test)]
mod tests;
