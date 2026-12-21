//! The hook files of the owner's hooks folder, read for the files they source or run.
//!
//! Git runs a hook by its githooks(5) name from `core.hooksPath`, and runs a hook file with no
//! `#!` line through `sh` (measured: such a hook ran, `exp/a-facts.out`). Only hook files that
//! `shell` reads as they run are read: no `#!` line, or one naming `sh`, `bash` or `dash`,
//! directly or through `env`. A hook run by any other program, `zsh` and `ksh` among them, is
//! unresolved. A hook file is walked like any path first, so one that is a link protects
//! where it leads.
//!
//! Husky 9 sets `core.hooksPath` to `.husky/_` and writes there one stub per hook, which
//! sources `.husky/_/h`; `h` runs the owner's hook from the parent folder, `.husky/<hook>`, with
//! `node_modules/.bin` first in `PATH`. So when the folder's last part is `_`, its parent is
//! protected and read too.

use std::io::Read;
use std::path::{Path, PathBuf};

use rustix::fs::{FileType, Mode, OFlags};

/// githooks(5), "HOOKS", git 2.56.1.
pub const NAMES: [&str; 28] = [
    "applypatch-msg",
    "pre-applypatch",
    "post-applypatch",
    "pre-commit",
    "pre-merge-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "pre-rebase",
    "post-checkout",
    "post-merge",
    "pre-push",
    "pre-receive",
    "update",
    "proc-receive",
    "post-receive",
    "post-update",
    "reference-transaction",
    "push-to-checkout",
    "pre-auto-gc",
    "post-rewrite",
    "sendemail-validate",
    "fsmonitor-watchman",
    "p4-changelist",
    "p4-prepare-changelist",
    "p4-post-changelist",
    "p4-pre-submit",
    "post-index-change",
];

/// The most of one hook file that is read.
const MAX_LEN: u64 = 1 << 20;

const SHELLS: [&str; 3] = ["sh", "bash", "dash"];

/// The hook files in `folder`: every hook name there, whatever it is.
pub fn files(folder: &Path) -> Vec<PathBuf> {
    NAMES
        .iter()
        .map(|name| folder.join(name))
        .filter(|path| std::fs::symlink_metadata(path).is_ok())
        .collect()
}

/// A file's text, when a shell runs it; otherwise why it is not read. Only a regular file is
/// read, opened without waiting (a FIFO never blocks the launcher), and no more of it than
/// [`MAX_LEN`].
pub fn shell_text(path: &Path) -> Result<String, &'static str> {
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
    let fd =
        rustix::fs::open(path, flags, Mode::empty()).map_err(|_| "a file that cannot be read")?;
    let stat = rustix::fs::fstat(&fd).map_err(|_| "a file that cannot be read")?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
        return Err("a hook that is no regular file");
    }
    let mut bytes = Vec::new();
    std::fs::File::from(fd)
        .take(MAX_LEN + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "a file that cannot be read")?;
    if bytes.len() as u64 > MAX_LEN {
        return Err("a file larger than the launcher reads");
    }
    let text = String::from_utf8(bytes).map_err(|_| "a file that is not text")?;
    let Some(line) = text.lines().next().and_then(|l| l.strip_prefix("#!")) else {
        return Ok(text);
    };
    let mut words = line.split_whitespace();
    let program = words.next().and_then(|p| p.rsplit('/').next());
    let program = match program {
        Some("env") => words.find(|w| !w.starts_with('-')),
        other => other,
    };
    match program {
        Some(name) if SHELLS.contains(&name) => Ok(text),
        _ => Err("a file run by a program that is not a shell"),
    }
}
