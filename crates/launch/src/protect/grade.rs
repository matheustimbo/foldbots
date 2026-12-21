//! The grade of each listed value, a hint for the app's display: `info` when the value is one
//! of a short list of forms for its key's class, `warn` otherwise, with a reason from a closed
//! set. A grade proves nothing: every value of a key in the table is listed whatever its grade.
//!
//! `info` is given only by this table of key class against program or form. The same program
//! is harmless under one key and not under another: an editor given the commit message file is
//! not an editor given work-tree file names by a diff tool.
//!
//! | class | keys | `info` |
//! |---|---|---|
//! | pager | `core.pager`, `pager.<cmd>` | `less` with `-`/`-+` and any of `F R S X`; `more`; `cat` |
//! | editor | `core.editor`, `sequence.editor` | `vi`, `vim`, `nvim`, `gvim` |
//! | credential | `credential.helper`, `credential.<url>.helper` | `cache`, `cache --timeout=<n>`, `store`, `libsecret`, `osxkeychain` |
//! | signing | `gpg.program`, `gpg.<format>.program` | `gpg`, `gpg2`, `gpgsm`, `ssh-keygen` |
//! | ssh | `core.sshCommand` | `ssh` |
//! | alias | `alias.*` without `!` | a builtin of the installed git, then value-less flags |
//! | URL | remote, submodule and bundle URLs, `url.<base>.*` by base | `http://`, `https://`, `ssh://`, `git://` then a host that starts alphanumeric, or `host:path` |
//! | path | include, hooks folder and file keys | an absolute or `~/` path, no `..`, not through `/proc`, `/dev` or `/sys`, through no folder of the project or a place the bot writes |
//!
//! A program is a bare name, or an absolute path under the path rule; its words are made of the
//! characters [`plain`] allows, one space apart. The owner's `inert_programs` extends the pager
//! and editor classes only, by name, with no option word. Everything else is `warn`: tool keys,
//! `diff.external`, textconv and filter drivers, `<transport>::` URLs, `remote.<name>.vcs`, merge
//! strategies, any program not in its key's class, and every program of a key no class names.
//!
//! Sources, on the machine this was written on (git 2.56.1, saved as `round7/man/`): git-config(1)
//! names `less` for `core.pager` (with `less -S` and `less -+F`), git-var(1) `vi` (and `gvim`) for
//! the editor; vi (here ex-vi) and nvim read no startup file from the working directory with
//! their defaults (`round7/exp/editors.out`), and less reads its lesskey file from the home only
//! (less(1)); vim and gvim were not installed and are taken as given. gitcredentials(7) names
//! the helpers shipped with git; git-config(1) `gpg.program`, `gpg.<format>.program` and
//! `core.sshCommand` name the signing programs and `ssh`.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use super::derive::pathname;
use super::keys::{self, Kind};
use super::walk::walk;

/// Why an entry is `warn`: a closed set, ordered from the least to the most specific, so the
/// most specific wins when one key and origin carry several values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum Reason {
    /// The launcher could not read it, or could not protect what it names.
    #[serde(rename = "could not be read")]
    Unreadable,
    /// A path that is relative, holds `..`, or passes through `/proc`, `/dev` or `/sys`.
    #[serde(rename = "path not absolute and plain")]
    PathNotPlain,
    /// A program, or an option word given to it, not on its key's list.
    #[serde(rename = "not on the inert list for its key")]
    NotInert,
    /// A program git finds by a name of its own: a remote helper, a merge strategy, a
    /// credential helper not shipped with git.
    #[serde(rename = "runs a program git finds by name")]
    Helper,
    /// Names a tool, which runs from its own settings with work-tree files.
    #[serde(rename = "names a tool")]
    Tool,
    /// The shell reads it as more than plain words.
    #[serde(rename = "runs a shell line")]
    ShellLine,
    /// A hook git runs, or a local repository whose hooks a push runs.
    #[serde(rename = "runs a hook")]
    Hook,
    /// At or below a folder the bot writes: its state, the launcher's folder, the socket's.
    #[serde(rename = "in a folder the bot writes")]
    BotPlace,
    /// Names a file in the project, or passes through it.
    #[serde(rename = "runs a project file")]
    ProjectFile,
}

/// A listed entry's grade: a hint, never a proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(tag = "level", rename_all = "snake_case")]
pub enum Level {
    Info,
    Warn { reason: Reason },
}

fn warn(reason: Reason) -> Level {
    Level::Warn { reason }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Pager,
    Editor,
    Credential,
    Signing,
    Ssh,
    Alias,
    Url,
    Path,
}

/// The option words a program on a list accepts.
#[derive(Clone, Copy, Debug)]
enum Args {
    None,
    /// less(1): `-` or `-+`, then any of `F R S X`, none of which takes a value.
    LessFlags,
}

const PAGERS: [(&str, Args); 3] = [
    ("less", Args::LessFlags),
    ("more", Args::None),
    ("cat", Args::None),
];
const EDITORS: [&str; 4] = ["vi", "vim", "nvim", "gvim"];
const SIGNING: [&str; 4] = ["gpg", "gpg2", "gpgsm", "ssh-keygen"];
const CREDENTIAL_HELPERS: [&str; 4] = ["cache", "store", "libsecret", "osxkeychain"];
const URL_SCHEMES: [&str; 4] = ["http://", "https://", "ssh://", "git://"];
const SPECIAL: [&str; 3] = ["/proc", "/dev", "/sys"];

fn class(key: &str, kind: Kind) -> Option<Class> {
    match kind {
        Kind::Path | Kind::Hooks | Kind::Include => return Some(Class::Path),
        Kind::Alias => return Some(Class::Alias),
        Kind::Credential => return Some(Class::Credential),
        Kind::Url | Kind::UrlBase => return Some(Class::Url),
        _ => {}
    }
    let parts = keys::parts(key)?;
    match (
        parts.section.as_str(),
        parts.subsection,
        parts.variable.as_str(),
    ) {
        ("core", None, "pager") | ("pager", None, _) => Some(Class::Pager),
        ("core", None, "editor") | ("sequence", None, "editor") => Some(Class::Editor),
        ("gpg", _, "program") => Some(Class::Signing),
        ("core", None, "sshcommand") => Some(Class::Ssh),
        _ => None,
    }
}

/// The only characters a graded program line holds, besides single spaces between words.
pub fn plain(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_./+@,=-".contains(c)
}

/// A name an owner may add to the pager and editor classes: one plain word, no path.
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
    }
}

/// A value-less flag: `--name` or `-x`.
fn flag(word: &str) -> bool {
    match word.strip_prefix("--") {
        Some(long) => {
            long.starts_with(|c: char| c.is_ascii_alphanumeric())
                && long.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        }
        None => {
            word.len() == 2
                && word.starts_with('-')
                && word.chars().nth(1).is_some_and(|c| c.is_ascii_alphabetic())
        }
    }
}

/// What the grader needs of the run: the project, the places the bot writes, the owner's own
/// pagers and editors, and the installed git's builtins.
pub struct Grader<'a> {
    /// The project root as the settings name it, and with every link resolved.
    pub root: &'a Path,
    pub real: &'a Path,
    pub home: &'a Path,
    /// The folders the bot writes, as they resolve.
    pub bot: &'a [PathBuf],
    pub inert: &'a [String],
    pub builtins: &'a BTreeSet<String>,
}

impl Grader<'_> {
    /// The grade of `value` of `key`. `base` is the folder a relative path is read from: the
    /// including file's for an include, the project root otherwise.
    pub fn grade(&self, key: &str, kind: Kind, value: &str, base: &Path) -> Level {
        match (class(key, kind), kind) {
            (Some(Class::Path), _) => self.path(value, base),
            (Some(Class::Url), Kind::UrlBase) => {
                match keys::parts(key).and_then(|p| p.subsection) {
                    Some(target) => self.url(target),
                    None => warn(Reason::Unreadable),
                }
            }
            (Some(Class::Url), _) => self.url(value),
            (Some(Class::Alias), _) => self.alias(value),
            (Some(Class::Credential), _) => credential(value),
            (Some(class), _) => self.program(value, class, kind == Kind::Program),
            (None, Kind::Tool) => warn(Reason::Tool),
            (None, Kind::Helper) => warn(Reason::Helper),
            (None, Kind::BangCommand) if !value.starts_with('!') => warn(Reason::NotInert),
            (None, Kind::Program) => warn(match value.starts_with('/') {
                true => Reason::NotInert,
                false if value.contains('/') => Reason::ProjectFile,
                false => Reason::NotInert,
            }),
            (None, _) => warn(line_reason(value.strip_prefix('!').unwrap_or(value))),
        }
    }

    /// A program line of a class that names programs. `whole_path`: git runs the whole value as
    /// one program's path, without a shell.
    fn program(&self, value: &str, class: Class, whole_path: bool) -> Level {
        if whole_path && value.contains(' ') {
            return warn(line_reason(value));
        }
        let Some(words) = words(value) else {
            return warn(Reason::ShellLine);
        };
        let Some((program, args)) = words.split_first() else {
            return warn(Reason::ShellLine);
        };
        if program.contains('=') {
            return warn(Reason::ShellLine);
        }
        if program.contains('/') && !program.starts_with('/') {
            return warn(Reason::ProjectFile);
        }
        let base = program.rsplit('/').next().unwrap_or(program);
        let accepted = self
            .args_of(class, base)
            .is_some_and(|accepted| args.iter().all(|word| accepts(accepted, word)));
        if !accepted {
            return warn(Reason::NotInert);
        }
        match program.starts_with('/') {
            true => self.absolute(Path::new(program)),
            false => Level::Info,
        }
    }

    fn args_of(&self, class: Class, name: &str) -> Option<Args> {
        let owners = || {
            matches!(class, Class::Pager | Class::Editor) && self.inert.iter().any(|n| n == name)
        };
        let listed = match class {
            Class::Pager => PAGERS.iter().find(|(n, _)| *n == name).map(|(_, a)| *a),
            Class::Editor => EDITORS.contains(&name).then_some(Args::None),
            Class::Signing => SIGNING.contains(&name).then_some(Args::None),
            Class::Ssh => (name == "ssh").then_some(Args::None),
            _ => None,
        };
        listed.or_else(|| owners().then_some(Args::None))
    }

    /// An alias without `!`: a builtin of the installed git, then value-less flags.
    fn alias(&self, value: &str) -> Level {
        if value.starts_with('!') {
            return warn(Reason::ShellLine);
        }
        match words(value).as_deref() {
            Some([first, rest @ ..])
                if self.builtins.contains(*first) && rest.iter().all(|w| flag(w)) =>
            {
                Level::Info
            }
            _ => warn(Reason::NotInert),
        }
    }

    /// A remote's URL. Git's rules (`transport.c`, `connect.c`, and `round6/exp/url-colon.out`):
    /// `<transport>::` names a helper, `<scheme>://` a URL whose scheme picks the transport, a
    /// `:` before any `/` an ssh host, and anything else a local path, whose hooks a push runs.
    fn url(&self, value: &str) -> Level {
        if let Some((transport, _)) = value.split_once("::") {
            let helper = !transport.is_empty()
                && transport
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-._~".contains(c));
            if helper {
                return warn(match transport.eq_ignore_ascii_case("ext") {
                    true => Reason::ShellLine,
                    false => Reason::Helper,
                });
            }
        }
        if let Some(rest) = URL_SCHEMES.iter().find_map(|s| value.strip_prefix(s)) {
            let host = rest.starts_with(|c: char| c.is_ascii_alphanumeric());
            return match host && rest.chars().all(|c| c.is_ascii_graphic()) {
                true => Level::Info,
                false => warn(Reason::NotInert),
            };
        }
        let local = match value.split_once("://") {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("file") => rest,
            Some((scheme, _)) if is_scheme(scheme) => return warn(Reason::Helper),
            _ => value,
        };
        let ssh = match (local.find(':'), local.find('/')) {
            (Some(colon), Some(slash)) => colon < slash,
            (Some(_), None) => true,
            (None, _) => false,
        };
        if ssh {
            let host = local.split(':').next().unwrap_or_default();
            let strict = host.starts_with(|c: char| c.is_ascii_alphanumeric())
                && host
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._@-".contains(c))
                && !value.contains("::")
                && value.chars().all(|c| c.is_ascii_graphic());
            return match strict {
                true => Level::Info,
                false => warn(Reason::NotInert),
            };
        }
        warn(self.touches(&self.root.join(local)).unwrap_or(Reason::Hook))
    }

    /// A pathname value of an include, a hooks folder or a file key.
    fn path(&self, value: &str, base: &Path) -> Level {
        let Ok(expanded) = pathname(value, self.home) else {
            return warn(Reason::Unreadable);
        };
        let Some(path) = expanded else {
            return Level::Info;
        };
        let raw = value.strip_prefix(":(optional)").unwrap_or(value);
        let full = base.join(path);
        match raw.starts_with('/') || raw.starts_with("~/") {
            true => self.absolute(&full),
            false => warn(self.touches(&full).unwrap_or(Reason::PathNotPlain)),
        }
    }

    /// The path rule, for an absolute path: no `..`, not through `/proc`, `/dev` or `/sys`, and
    /// at no step, as written or as its links lead, at or below the project or a place the bot
    /// writes.
    fn absolute(&self, path: &Path) -> Level {
        if let Some(reason) = self.touches(path) {
            return warn(reason);
        }
        let dotdot = path.components().any(|c| c == Component::ParentDir);
        let special = steps(self.real, path)
            .iter()
            .any(|step| SPECIAL.iter().any(|s| step.starts_with(s)));
        match dotdot || special {
            true => warn(Reason::PathNotPlain),
            false => Level::Info,
        }
    }

    /// Why `path` is not apart from what the bot writes, if it is not: one of its steps, as
    /// written or as its links lead, is at or below the project or a place the bot writes.
    fn touches(&self, path: &Path) -> Option<Reason> {
        let steps = steps(self.real, path);
        let at = |base: &Path| steps.iter().any(|step| step.starts_with(base));
        if at(self.root) || at(self.real) {
            return Some(Reason::ProjectFile);
        }
        self.bot
            .iter()
            .any(|place| at(place))
            .then_some(Reason::BotPlace)
    }
}

/// Every folder and file `path` passes through: its ancestors as written, and each step of its
/// walk as links lead.
fn steps(real: &Path, path: &Path) -> Vec<PathBuf> {
    let walked = walk(real, path);
    path.ancestors()
        .map(Path::to_path_buf)
        .chain(walked.visited)
        .chain([walked.resolved])
        .collect()
}

fn is_scheme(scheme: &str) -> bool {
    scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
}

/// The reason for a command line of a key no class names.
fn line_reason(value: &str) -> Reason {
    match words(value).as_deref() {
        None | Some([]) => Reason::ShellLine,
        Some([program, ..]) if program.contains('=') => Reason::ShellLine,
        Some([program, ..]) if program.contains('/') && !program.starts_with('/') => {
            Reason::ProjectFile
        }
        Some(_) => Reason::NotInert,
    }
}

/// gitcredentials(7): `!` starts a shell line, an absolute path runs with its arguments, and any
/// other name runs `git credential-<name>`.
fn credential(value: &str) -> Level {
    if value.starts_with('!') {
        return warn(Reason::ShellLine);
    }
    let timeout = |w: &str| {
        w.strip_prefix("--timeout=")
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    };
    match words(value).as_deref() {
        Some([name]) if CREDENTIAL_HELPERS.contains(name) => Level::Info,
        Some(["cache", t]) if timeout(t) => Level::Info,
        Some([name, ..]) if is_program_name(name) && !CREDENTIAL_HELPERS.contains(name) => {
            warn(Reason::Helper)
        }
        Some(_) => warn(Reason::NotInert),
        None => warn(Reason::ShellLine),
    }
}

#[cfg(test)]
mod tests;
