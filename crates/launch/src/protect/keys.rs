//! The git settings whose value runs a program or names a file git reads as code, surveyed in
//! the manual pages of git 2.56.1 on the machine this was written on: git-config(1) whole, and
//! the configuration sections of git-archive, git-difftool, git-mergetool, git-help,
//! git-web--browse, git-send-email, git-svn, git-remote-ext, gitattributes, gitcredentials and
//! githooks. Each row of [`KEYS`] names the page that describes it.
//!
//! Left out on purpose:
//! - Settings that name data, such as `commit.template`, `blame.ignoreRevsFile`,
//!   `sendemail.aliasesFile`, `user.signingKey` or `http.cookieFile`: a bot that changes such a
//!   file changes no program the owner runs.
//! - Settings git writes to, such as `trace2.eventTarget`, and `fsmonitor.socketDir`, where git
//!   talks to a daemon instead of running one.
//! - `diff.tool`, `merge.tool`, `web.browser`, `help.browser`, `man.viewer` and
//!   `instaweb.browser` name a tool, which runs from its own `<tool>.cmd` or `<tool>.path`, listed
//!   here; a path in them runs nothing (`man.viewer = ./viewer` and `web.browser = ./browser`
//!   ran nothing, measured in `exp/a-facts.out`). They are rows of kind [`Kind::Tool`], so the
//!   report can say so.
//! - Remote helpers named by a URL's `<transport>::` or by `remote.<name>.vcs`: git runs
//!   `git-remote-<transport>` from its search path, never from the work tree. `ext::` runs a
//!   command of the URL's own, so an `ext::` URL of a remote or a submodule, or one a URL is
//!   rewritten to, is reported. Git runs it only where `protocol.ext.allow` (or
//!   `protocol.allow`) lets it, `never` by default (git-config(1), `protocol.allow`); the
//!   launcher does not read that policy and reports the URL either way. A URL that is a local
//!   path is reported unless it is absolute and outside the project: a push runs that
//!   repository's hooks (measured, `round6/exp/alias-facts.out`).
//!
//! Settings of tools that are not installed on the machine the survey ran on are not covered
//! beyond the rows below: `git-lfs` was not installed, and its rows follow git-lfs-config(5) as
//! published upstream, not as read here. A tool that reads its own settings from git config
//! (an editor plugin, a hook manager) is not covered.

/// How a setting's value leads to a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A pathname, interpolated as git-config(1) "Values" says (`~/`, `~user/`, `%(prefix)/`,
    /// `:(optional)`), relative to the root of the work tree when relative.
    Path,
    /// `core.hooksPath`: a [`Kind::Path`] to a folder whose hook files are read too.
    Hooks,
    /// An included config file, relative to the folder of the file that includes it.
    Include,
    /// One program's path, run without a shell: the whole value is one path.
    Program,
    /// A command line, run by a shell when it holds any shell character.
    Command,
    /// A command line only when it starts with `!`, right at its start (a space before the `!`
    /// makes it no command, measured).
    BangCommand,
    /// An alias: a shell line after a `!` right at its start, and otherwise a git command line,
    /// which can carry `-c` settings and options that run programs.
    Alias,
    /// `credential.helper`, gitcredentials(7) "Custom helpers": a `!` starts a shell line, an
    /// absolute path is run with its arguments by the shell, and any other name becomes
    /// `git credential-<name>`, from git's own programs.
    Credential,
    /// A command unless it is a boolean (`core.fsmonitor`, `pager.<cmd>`).
    CommandOrBool,
    /// `sendemail.smtpServer`: a host, or a sendmail-like program's absolute path, with no
    /// arguments (git-send-email(1), `--smtp-server`; git-send-email tests
    /// `file_name_is_absolute`).
    SmtpServer,
    /// A remote's URL: `ext::` runs a command of its own (git-remote-ext(1)).
    Url,
    /// `url.<base>.insteadOf`: a URL rewritten to `<base>`, which may be `ext::`.
    UrlBase,
    /// Names a tool, which runs from its own settings.
    Tool,
}

/// Which subsections a row matches.
#[derive(Clone, Copy, Debug)]
enum Sub {
    /// No subsection.
    No,
    /// Any subsection.
    Any,
    /// A subsection, or none.
    Either,
    /// A subsection that starts with this text.
    Prefix(&'static str),
}

/// One setting: section, subsection, variable (`*` for any), what its value is, and the
/// variables a command gets as data. Each row's comment names the page that describes it.
struct Key(
    &'static str,
    Sub,
    &'static str,
    Kind,
    &'static [&'static str],
);

const DIFF_DATA: &[&str] = &["LOCAL", "REMOTE", "MERGED", "BASE"];

const KEYS: &[Key] = &[
    Key("include", Sub::No, "path", Kind::Include, &[]), // git-config(1)
    Key("includeif", Sub::Any, "path", Kind::Include, &[]), // git-config(1)
    Key("core", Sub::No, "hookspath", Kind::Hooks, &[]), // git-config(1), githooks(5)
    Key("core", Sub::No, "attributesfile", Kind::Path, &[]), // git-config(1), gitattributes(5)
    Key("core", Sub::No, "excludesfile", Kind::Path, &[]), // git-config(1)
    Key("init", Sub::No, "templatedir", Kind::Path, &[]), // git-config(1)
    Key("instaweb", Sub::No, "modulepath", Kind::Path, &[]), // git-config(1), git-instaweb(1)
    Key("core", Sub::No, "fsmonitor", Kind::CommandOrBool, &[]), // git-config(1)
    Key("core", Sub::No, "editor", Kind::Command, &[]),  // git-config(1)
    Key("core", Sub::No, "pager", Kind::Command, &[]),   // git-config(1)
    Key("core", Sub::No, "askpass", Kind::Command, &[]), // git-config(1)
    Key("core", Sub::No, "sshcommand", Kind::Command, &[]), // git-config(1)
    Key("core", Sub::No, "gitproxy", Kind::Command, &[]), // git-config(1)
    Key("core", Sub::No, "alternaterefscommand", Kind::Command, &[]), // git-config(1)
    Key("sequence", Sub::No, "editor", Kind::Command, &[]), // git-config(1)
    Key("pager", Sub::No, "*", Kind::CommandOrBool, &[]), // git-config(1)
    Key("alias", Sub::No, "*", Kind::Alias, &[]),        // git-config(1)
    Key("alias", Sub::Any, "command", Kind::Alias, &[]), // git-config(1)
    Key("credential", Sub::Either, "helper", Kind::Credential, &[]), // gitcredentials(7)
    Key("diff", Sub::No, "external", Kind::Command, &[]), // git-config(1)
    Key("diff", Sub::Any, "command", Kind::Command, &[]), // gitattributes(5)
    Key("diff", Sub::Any, "textconv", Kind::Command, &[]), // gitattributes(5)
    Key("difftool", Sub::Any, "cmd", Kind::Command, DIFF_DATA), // git-difftool(1)
    Key("difftool", Sub::Any, "path", Kind::Program, &[]), // git-difftool(1)
    Key("mergetool", Sub::Any, "cmd", Kind::Command, DIFF_DATA), // git-mergetool(1)
    Key("mergetool", Sub::Any, "path", Kind::Program, &[]), // git-mergetool(1)
    Key("merge", Sub::Any, "driver", Kind::Command, &[]), // gitattributes(5)
    Key("filter", Sub::Any, "clean", Kind::Command, &[]), // gitattributes(5)
    Key("filter", Sub::Any, "smudge", Kind::Command, &[]), // gitattributes(5)
    Key("filter", Sub::Any, "process", Kind::Command, &[]), // gitattributes(5)
    Key("gpg", Sub::Either, "program", Kind::Program, &[]), // git-config(1)
    Key("gpg", Sub::Any, "defaultkeycommand", Kind::Command, &[]), // git-config(1)
    Key("gc", Sub::No, "recentobjectshook", Kind::Command, &[]), // git-config(1)
    Key("uploadpack", Sub::No, "packobjectshook", Kind::Command, &[]), // git-config(1)
    Key("remote", Sub::Any, "receivepack", Kind::Command, &[]), // git-config(1)
    Key("remote", Sub::Any, "uploadpack", Kind::Command, &[]), // git-config(1)
    Key("remote", Sub::Any, "url", Kind::Url, &[]),      // git-remote-ext(1)
    Key("remote", Sub::Any, "pushurl", Kind::Url, &[]),  // git-remote-ext(1)
    Key("submodule", Sub::Any, "url", Kind::Url, &[]),   // git-config(1), gitmodules(5)
    Key("url", Sub::Any, "insteadof", Kind::UrlBase, &[]), // git-config(1)
    Key("url", Sub::Any, "pushinsteadof", Kind::UrlBase, &[]), // git-config(1)
    Key("browser", Sub::Any, "cmd", Kind::Command, &[]), // git-web--browse(1)
    Key("browser", Sub::Any, "path", Kind::Program, &[]), // git-web--browse(1)
    Key("man", Sub::Any, "cmd", Kind::Command, &[]),     // git-help(1)
    Key("man", Sub::Any, "path", Kind::Program, &[]),    // git-help(1)
    Key("man", Sub::No, "viewer", Kind::Tool, &[]),      // git-help(1)
    Key("web", Sub::No, "browser", Kind::Tool, &[]),     // git-web--browse(1)
    Key("help", Sub::No, "browser", Kind::Tool, &[]),    // git-help(1)
    Key("instaweb", Sub::No, "browser", Kind::Tool, &[]), // git-instaweb(1)
    Key("diff", Sub::No, "tool", Kind::Tool, &[]),       // git-difftool(1)
    Key("diff", Sub::No, "guitool", Kind::Tool, &[]),    // git-difftool(1)
    Key("merge", Sub::No, "tool", Kind::Tool, &[]),      // git-mergetool(1)
    Key("merge", Sub::No, "guitool", Kind::Tool, &[]),   // git-mergetool(1)
    Key("guitool", Sub::Any, "cmd", Kind::Command, &[]), // git-config(1)
    Key("instaweb", Sub::No, "httpd", Kind::Command, &[]), // git-instaweb(1)
    Key("interactive", Sub::No, "difffilter", Kind::Command, &[]), // git-config(1)
    Key("imap", Sub::No, "tunnel", Kind::Command, &[]),  // git-imap-send(1)
    Key("trailer", Sub::Any, "cmd", Kind::Command, &[]), // git-config(1)
    Key("trailer", Sub::Any, "command", Kind::Command, &[]), // git-config(1)
    Key("hook", Sub::Any, "command", Kind::Command, &[]), // git-config(1), git-hook(1)
    Key("tar", Sub::Any, "command", Kind::Command, &[]), // git-archive(1)
    Key(
        "sendemail",
        Sub::Either,
        "smtpserver",
        Kind::SmtpServer,
        &[],
    ), // git-send-email(1)
    Key("sendemail", Sub::Either, "sendmailcmd", Kind::Command, &[]), // git-send-email(1)
    Key("sendemail", Sub::Either, "tocmd", Kind::Command, &[]), // git-send-email(1)
    Key("sendemail", Sub::Either, "cccmd", Kind::Command, &[]), // git-send-email(1)
    Key("sendemail", Sub::Either, "headercmd", Kind::Command, &[]), // git-send-email(1)
    Key("submodule", Sub::Any, "update", Kind::BangCommand, &[]), // git-config(1)
    Key("svn", Sub::No, "authorsprog", Kind::Program, &[]), // git-svn(1)
    Key(
        "lfs",
        Sub::Prefix("customtransfer."),
        "path",
        Kind::Program,
        &[],
    ), // git-lfs-config(5), upstream
    Key(
        "lfs",
        Sub::Prefix("extension."),
        "clean",
        Kind::Command,
        &[],
    ), // git-lfs-config(5), upstream
    Key(
        "lfs",
        Sub::Prefix("extension."),
        "smudge",
        Kind::Command,
        &[],
    ), // git-lfs-config(5), upstream
];

/// What a key's value is, and the variables its command gets as data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub kind: Kind,
    pub data: &'static [&'static str],
}

/// A key's parts: section and variable in lower case, the subsection as written.
pub struct Parts<'a> {
    pub section: String,
    pub subsection: Option<&'a str>,
    pub variable: String,
}

pub fn parts(key: &str) -> Option<Parts<'_>> {
    let (section, rest) = key.split_once('.')?;
    let (subsection, variable) = match rest.rsplit_once('.') {
        Some((sub, var)) => (Some(sub), var),
        None => (None, rest),
    };
    Some(Parts {
        section: section.to_ascii_lowercase(),
        subsection,
        variable: variable.to_ascii_lowercase(),
    })
}

/// What a config key's value leads to, if anything. `key` is as `git config --list` prints it:
/// the section and variable in lower case, the subsection as written.
pub fn kind(key: &str) -> Option<Found> {
    let parts = parts(key)?;
    KEYS.iter()
        .find(|Key(section, sub, variable, ..)| {
            *section == parts.section
                && (*variable == "*" || *variable == parts.variable)
                && match (sub, parts.subsection) {
                    (Sub::No, sub) => sub.is_none(),
                    (Sub::Any, sub) => sub.is_some(),
                    (Sub::Either, _) => true,
                    (Sub::Prefix(prefix), Some(sub)) => sub
                        .get(..prefix.len())
                        .is_some_and(|start| start.eq_ignore_ascii_case(prefix)),
                    (Sub::Prefix(_), None) => false,
                }
        })
        .map(|Key(_, _, _, kind, data)| Found { kind: *kind, data })
}

#[cfg(test)]
mod tests {
    use super::{Kind, kind};

    fn of(key: &str) -> Option<Kind> {
        kind(key).map(|found| found.kind)
    }

    #[test]
    fn keys_are_matched_by_section_subsection_and_variable() {
        assert_eq!(of("core.hookspath"), Some(Kind::Hooks));
        assert_eq!(of("core.hooksPath"), Some(Kind::Hooks));
        assert_eq!(of("include.path"), Some(Kind::Include));
        assert_eq!(of("includeif.gitdir:~/w/.path"), Some(Kind::Include));
        assert_eq!(of("includeif.path"), None, "includeIf needs a condition");
        assert_eq!(of("filter.lfs.clean"), Some(Kind::Command));
        assert_eq!(of("filter.clean"), None);
        assert_eq!(of("alias.lint"), Some(Kind::Alias));
        assert_eq!(of("alias.lint.command"), Some(Kind::Alias));
        assert_eq!(of("credential.helper"), Some(Kind::Credential));
        assert_eq!(
            of("credential.https://x.example.helper"),
            Some(Kind::Credential)
        );
        assert_eq!(of("hook.lint.command"), Some(Kind::Command));
        assert_eq!(of("pager.log"), Some(Kind::CommandOrBool));
        assert_eq!(of("user.name"), None);
        assert_eq!(of("commit.template"), None);
        assert_eq!(of("core"), None);
    }

    #[test]
    fn the_surveyed_keys_are_read() {
        assert_eq!(of("tar.tgz.command"), Some(Kind::Command));
        assert_eq!(of("sendemail.sendmailcmd"), Some(Kind::Command));
        assert_eq!(of("sendemail.work.sendmailcmd"), Some(Kind::Command));
        assert_eq!(of("sendemail.smtpserver"), Some(Kind::SmtpServer));
        assert_eq!(of("web.browser"), Some(Kind::Tool));
        assert_eq!(of("browser.ff.cmd"), Some(Kind::Command));
        assert_eq!(of("browser.ff.path"), Some(Kind::Program));
        assert_eq!(of("man.viewer"), Some(Kind::Tool));
        assert_eq!(of("man.k.cmd"), Some(Kind::Command));
        assert_eq!(of("man.k.path"), Some(Kind::Program));
        assert_eq!(of("help.browser"), Some(Kind::Tool));
        assert_eq!(of("gpg.program"), Some(Kind::Program));
        assert_eq!(of("gpg.ssh.program"), Some(Kind::Program));
        assert_eq!(of("svn.authorsprog"), Some(Kind::Program));
        assert_eq!(of("instaweb.modulepath"), Some(Kind::Path));
        assert_eq!(of("lfs.customtransfer.x.path"), Some(Kind::Program));
        assert_eq!(of("lfs.CustomTransfer.x.path"), Some(Kind::Program));
        assert_eq!(of("lfs.extension.x.clean"), Some(Kind::Command));
        assert_eq!(of("lfs.extension.x.smudge"), Some(Kind::Command));
        assert_eq!(of("lfs.x.path"), None);
        assert_eq!(of("remote.origin.url"), Some(Kind::Url));
        assert_eq!(of("remote.origin.pushurl"), Some(Kind::Url));
        assert_eq!(of("submodule.s.url"), Some(Kind::Url));
        assert_eq!(of("url.ext::x.insteadof"), Some(Kind::UrlBase));
        assert_eq!(
            kind("difftool.x.cmd").map(|f| f.data),
            Some(&["LOCAL", "REMOTE", "MERGED", "BASE"][..])
        );
    }
}
