//! Which config values the launcher stays quiet about: those it can prove run nothing from the
//! project. Every other value is reported, so the owner is told.
//!
//! The proof is read on the raw value, before any shell reading, and accepts only these forms,
//! made of the characters [`plain`] allows with single spaces between words:
//!
//! - a path-valued key (not a command line) whose value is one absolute path, or one below the
//!   owner's home as `~/`, that ends outside the project through no link in it (the caller
//!   walks it);
//! - an include of a file that ends outside the project (its settings are still read);
//! - a hooks folder outside the project;
//! - a command-valued key whose value is one program and the option words [`INERT`] accepts for
//!   it, where the program is a bare name or an absolute path outside the project whose base
//!   name is on [`INERT`] or on the owner's own list (settings, `inert_programs`, no options);
//! - a credential helper's name, run as `git credential-<name>`, under the same rule as
//!   `git-credential-<name>`;
//! - an alias without `!`: a git subcommand name and value-less flags (`--oneline`, `-p`);
//! - an empty value, which runs nothing from the config.
//!
//! Git looks a bare name up in the owner's own `PATH`, which the launcher does not see: a `PATH`
//! that holds a project folder runs a project file under an inert name.

use std::path::PathBuf;

use serde::Serialize;

/// Why a value is reported: a closed set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum Reason {
    /// It names a program, a hooks folder or a file in the project.
    #[serde(rename = "runs a project file")]
    ProjectFile,
    /// The shell reads it as more than plain words.
    #[serde(rename = "runs a shell line")]
    ShellLine,
    /// Its program, or an option word given to it, is not on the inert list.
    #[serde(rename = "program not on the inert list")]
    NotInert,
    /// The launcher could not read it in the strict form, or could not protect what it names.
    #[serde(rename = "could not be read")]
    Unreadable,
}

/// What the raw value proves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Quiet,
    /// Quiet when this absolute path ends outside the project through no link in it.
    Outside(PathBuf),
    Reported(Reason),
}

/// The option words a program on the list accepts.
#[derive(Clone, Copy, Debug)]
enum Args {
    None,
    /// less(1): `-` or `-+`, then any of `F R S X`, none of which takes a value.
    LessFlags,
    /// git-credential-cache(1): `--timeout=<seconds>`.
    Timeout,
}

/// Programs that run no project file by convention, each from the git manual that suggests it
/// (git 2.56.1 here, saved in the work's evidence):
/// - pagers: git-config(1) `core.pager` ("usually less", `less -S`, `less -+F`), and `cat`,
///   `more`;
/// - editors: git-var(1) `GIT_EDITOR` ("usually vi", gvim), and the editors git-difftool's
///   `--tool-help` names (`vimdiff`, `gvimdiff`, `nvimdiff` run `vim`, `gvim`, `nvim`);
/// - diff and merge viewers: `git difftool --tool-help`;
/// - credential helpers shipped with git: gitcredentials(7), the ones in `/usr/lib/git-core`;
/// - signing: git-config(1) `gpg.program` (`gpg`), `gpg.<format>.program` (`gpgsm`,
///   `ssh-keygen`);
/// - `ssh`: git-config(1) `core.sshCommand`; `sendmail`: git-send-email(1);
/// - `true`, which runs nothing.
///
/// An owner adds names in the settings' `inert_programs`.
const INERT: [(&str, Args); 27] = [
    ("less", Args::LessFlags),
    ("more", Args::None),
    ("cat", Args::None),
    ("vi", Args::None),
    ("vim", Args::None),
    ("gvim", Args::None),
    ("nvim", Args::None),
    ("vimdiff", Args::None),
    ("gvimdiff", Args::None),
    ("nvimdiff", Args::None),
    ("meld", Args::None),
    ("kdiff3", Args::None),
    ("kompare", Args::None),
    ("tkdiff", Args::None),
    ("xxdiff", Args::None),
    ("opendiff", Args::None),
    ("git-credential-cache", Args::Timeout),
    ("git-credential-store", Args::None),
    ("git-credential-libsecret", Args::None),
    ("git-credential-osxkeychain", Args::None),
    ("gpg", Args::None),
    ("gpg2", Args::None),
    ("gpgsm", Args::None),
    ("ssh-keygen", Args::None),
    ("ssh", Args::None),
    ("sendmail", Args::None),
    ("true", Args::None),
];

/// The only characters a quiet value holds, besides single spaces between words.
pub fn plain(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_./+@,=-".contains(c)
}

/// A name an owner may add to the list: one plain word, no path.
pub fn is_program_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('-') && name.chars().all(|c| plain(c) && c != '/')
}

fn words(value: &str) -> Option<Vec<&str>> {
    let words: Vec<&str> = value.split(' ').collect();
    let plain_words = words.iter().all(|w| !w.is_empty() && w.chars().all(plain));
    plain_words.then_some(words)
}

fn accepts(args: Args, word: &str) -> bool {
    match args {
        Args::None => false,
        Args::LessFlags => word
            .strip_prefix('-')
            .map(|f| f.strip_prefix('+').unwrap_or(f))
            .is_some_and(|f| !f.is_empty() && f.chars().all(|c| "FRSX".contains(c))),
        Args::Timeout => word
            .strip_prefix("--timeout=")
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())),
    }
}

fn args_of(name: &str, extra: &[String]) -> Option<Args> {
    INERT
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, args)| *args)
        .or_else(|| extra.iter().any(|n| n == name).then_some(Args::None))
}

/// A command line git runs, through the shell when it holds a space or a shell character.
pub fn command(value: &str, extra: &[String]) -> Verdict {
    if value.is_empty() {
        return Verdict::Quiet;
    }
    let Some(words) = words(value) else {
        return Verdict::Reported(Reason::ShellLine);
    };
    let Some((program, args)) = words.split_first() else {
        return Verdict::Reported(Reason::ShellLine);
    };
    if program.contains('=') {
        return Verdict::Reported(Reason::ShellLine);
    }
    if program.contains('/') && !program.starts_with('/') {
        return Verdict::Reported(Reason::ProjectFile);
    }
    let base = program.rsplit('/').next().unwrap_or(program);
    let inert = args_of(base, extra)
        .is_some_and(|accepted| args.iter().all(|word| accepts(accepted, word)));
    match (inert, program.starts_with('/')) {
        (false, _) => Verdict::Reported(Reason::NotInert),
        (true, true) => Verdict::Outside(PathBuf::from(program)),
        (true, false) => Verdict::Quiet,
    }
}

/// One program's path, run without a shell.
pub fn program(value: &str, extra: &[String]) -> Verdict {
    match value.contains(' ') {
        false => command(value, extra),
        true if value.starts_with('/') => Verdict::Reported(Reason::NotInert),
        true => Verdict::Reported(Reason::ProjectFile),
    }
}

/// gitcredentials(7): `!` starts a shell line, an absolute path runs with its arguments, and
/// any other name runs `git credential-<name>`.
pub fn credential(value: &str, extra: &[String]) -> Verdict {
    match value.strip_prefix('!') {
        Some(line) => command(line, extra),
        None if value.is_empty() || value.starts_with('/') => command(value, extra),
        None => command(&format!("git-credential-{value}"), extra),
    }
}

/// An alias: with `!`, a shell line; without, a git command line, which may carry `-c` settings
/// or options that run commands (measured: `-c core.fsmonitor=./fsm status` ran `fsm`).
pub fn alias(value: &str, extra: &[String]) -> Verdict {
    if let Some(line) = value.strip_prefix('!') {
        return command(line, extra);
    }
    if value.is_empty() {
        return Verdict::Quiet;
    }
    let flag = |w: &str| match w.strip_prefix("--") {
        Some(long) => {
            long.starts_with(|c: char| c.is_ascii_alphanumeric())
                && long.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        }
        None => {
            w.len() == 2
                && w.starts_with('-')
                && w.chars().nth(1).is_some_and(|c| c.is_ascii_alphabetic())
        }
    };
    let subcommand = |w: &str| {
        w.starts_with(|c: char| c.is_ascii_alphanumeric())
            && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    match words(value).as_deref() {
        Some([first, rest @ ..]) if subcommand(first) && rest.iter().all(|w| flag(w)) => {
            Verdict::Quiet
        }
        _ => Verdict::Reported(Reason::NotInert),
    }
}

/// A pathname value in the strict form: plain characters, after an optional `:(optional)` and
/// an optional leading `~/`, which git expands itself.
pub fn path(value: &str) -> bool {
    let value = value.strip_prefix(":(optional)").unwrap_or(value);
    let value = value.strip_prefix("~/").unwrap_or(value);
    !value.is_empty() && value.chars().all(plain)
}

/// A remote's URL. `ext::` runs a command of its own; a local path runs that repository's hooks
/// on a push (measured: a push to `./sub.git` ran its `pre-receive`), so a local path is quiet
/// only when absolute and outside the project. Git's rules (`transport.c`, `connect.c`): a
/// `<transport>::` prefix names a helper, `<scheme>://` a URL, and a `:` before any `/` an
/// ssh host.
pub fn url(value: &str) -> Verdict {
    if let Some((transport, _)) = value.split_once("::") {
        let helper = !transport.is_empty()
            && transport
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-._~".contains(c));
        if helper {
            return match transport.eq_ignore_ascii_case("ext") {
                true => Verdict::Reported(Reason::NotInert),
                false => Verdict::Quiet,
            };
        }
    }
    let local = match value.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("file") => rest,
        Some(_) => return Verdict::Quiet,
        None => value,
    };
    let ssh = match (local.find(':'), local.find('/')) {
        (Some(colon), Some(slash)) => colon < slash,
        (Some(_), None) => true,
        (None, _) => false,
    };
    match (ssh, local.starts_with('/')) {
        (true, _) => Verdict::Quiet,
        (false, true) => Verdict::Outside(PathBuf::from(local)),
        (false, false) => Verdict::Reported(Reason::ProjectFile),
    }
}

#[cfg(test)]
mod tests;
