//! The git settings whose value runs a program or names a file git reads, from the git-config(1)
//! manual of git 2.56.1. Settings that only name data, such as `commit.template` or
//! `blame.ignoreRevsFile`, are left out: a bot that changes such a file changes no program.

/// How a setting's value leads to a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A path, relative to the root of the work tree when relative.
    Path,
    /// An included config file, relative to the folder of the file that includes it.
    Include,
    /// A command line run by a shell, or a program's path. Every word of it that names a file
    /// in the work tree counts.
    Command,
    /// A command only when it starts with `!` (an alias, a submodule's update).
    BangCommand,
    /// A command unless it is a boolean (`core.fsmonitor`, `pager.<cmd>`).
    CommandOrBool,
}

/// `section`, whether a subsection must be absent (`None`), present (`Some(true)`) or either
/// (`Some(false)`), and the variable (`*` for any). Names are compared without regard to case,
/// as git compares section and variable names.
const KEYS: &[(&str, Option<bool>, &str, Kind)] = &[
    ("include", None, "path", Kind::Include),
    ("includeif", Some(true), "path", Kind::Include),
    ("core", None, "hookspath", Kind::Path),
    ("core", None, "attributesfile", Kind::Path),
    ("core", None, "excludesfile", Kind::Path),
    ("init", None, "templatedir", Kind::Path),
    ("core", None, "fsmonitor", Kind::CommandOrBool),
    ("core", None, "editor", Kind::Command),
    ("core", None, "pager", Kind::Command),
    ("core", None, "askpass", Kind::Command),
    ("core", None, "sshcommand", Kind::Command),
    ("core", None, "gitproxy", Kind::Command),
    ("core", None, "alternaterefscommand", Kind::Command),
    ("sequence", None, "editor", Kind::Command),
    ("pager", None, "*", Kind::CommandOrBool),
    ("alias", None, "*", Kind::BangCommand),
    ("alias", Some(true), "command", Kind::BangCommand),
    ("credential", Some(false), "helper", Kind::Command),
    ("diff", None, "external", Kind::Command),
    ("diff", Some(true), "command", Kind::Command),
    ("diff", Some(true), "textconv", Kind::Command),
    ("difftool", Some(true), "cmd", Kind::Command),
    ("difftool", Some(true), "path", Kind::Command),
    ("mergetool", Some(true), "cmd", Kind::Command),
    ("mergetool", Some(true), "path", Kind::Command),
    ("merge", Some(true), "driver", Kind::Command),
    ("filter", Some(true), "clean", Kind::Command),
    ("filter", Some(true), "smudge", Kind::Command),
    ("filter", Some(true), "process", Kind::Command),
    ("gpg", Some(false), "program", Kind::Command),
    ("gpg", Some(true), "defaultkeycommand", Kind::Command),
    ("gc", None, "recentobjectshook", Kind::Command),
    ("uploadpack", None, "packobjectshook", Kind::Command),
    ("remote", Some(true), "receivepack", Kind::Command),
    ("remote", Some(true), "uploadpack", Kind::Command),
    ("browser", Some(true), "cmd", Kind::Command),
    ("browser", Some(true), "path", Kind::Command),
    ("man", Some(true), "cmd", Kind::Command),
    ("man", Some(true), "path", Kind::Command),
    ("guitool", Some(true), "cmd", Kind::Command),
    ("instaweb", None, "httpd", Kind::Command),
    ("instaweb", None, "browser", Kind::Command),
    ("interactive", None, "difffilter", Kind::Command),
    ("imap", None, "tunnel", Kind::Command),
    ("trailer", Some(true), "cmd", Kind::Command),
    ("trailer", Some(true), "command", Kind::Command),
    ("hook", Some(true), "command", Kind::Command),
    ("sendemail", Some(false), "smtpserver", Kind::Command),
    ("sendemail", Some(false), "tocmd", Kind::Command),
    ("sendemail", Some(false), "cccmd", Kind::Command),
    ("sendemail", Some(false), "headercmd", Kind::Command),
    ("submodule", Some(true), "update", Kind::BangCommand),
];

/// What a config key's value leads to, if anything. `key` is as `git config --list` prints it:
/// the section and variable in lower case, the subsection as written.
pub fn kind(key: &str) -> Option<Kind> {
    let (section, rest) = key.split_once('.')?;
    let (subsection, variable) = match rest.rsplit_once('.') {
        Some((sub, var)) => (Some(sub), var),
        None => (None, rest),
    };
    let (section, variable) = (section.to_ascii_lowercase(), variable.to_ascii_lowercase());
    KEYS.iter()
        .find(|(s, sub, v, _)| {
            *s == section
                && (*v == "*" || *v == variable)
                && match sub {
                    None => subsection.is_none(),
                    Some(true) => subsection.is_some(),
                    Some(false) => true,
                }
        })
        .map(|(_, _, _, kind)| *kind)
}

#[cfg(test)]
mod tests {
    use super::{Kind, kind};

    #[test]
    fn keys_are_matched_by_section_subsection_and_variable() {
        assert_eq!(kind("core.hookspath"), Some(Kind::Path));
        assert_eq!(kind("core.hooksPath"), Some(Kind::Path));
        assert_eq!(kind("include.path"), Some(Kind::Include));
        assert_eq!(kind("includeif.gitdir:~/w/.path"), Some(Kind::Include));
        assert_eq!(kind("includeif.path"), None, "includeIf needs a condition");
        assert_eq!(kind("filter.lfs.clean"), Some(Kind::Command));
        assert_eq!(kind("filter.clean"), None);
        assert_eq!(kind("alias.lint"), Some(Kind::BangCommand));
        assert_eq!(kind("alias.lint.command"), Some(Kind::BangCommand));
        assert_eq!(kind("credential.helper"), Some(Kind::Command));
        assert_eq!(
            kind("credential.https://x.example.helper"),
            Some(Kind::Command)
        );
        assert_eq!(kind("hook.lint.command"), Some(Kind::Command));
        assert_eq!(kind("pager.log"), Some(Kind::CommandOrBool));
        assert_eq!(kind("user.name"), None);
        assert_eq!(kind("commit.template"), None);
        assert_eq!(kind("core"), None);
    }
}
