#![allow(clippy::unwrap_used, clippy::expect_used)]

mod not_run;

use super::{Kind, kind};
use not_run::NOT_RUN;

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

#[test]
fn the_keys_reviewers_found_missing_are_read() {
    assert_eq!(of("remote.origin.vcs"), Some(Kind::Helper));
    assert_eq!(of("pull.twohead"), Some(Kind::Helper));
    assert_eq!(of("pull.octopus"), Some(Kind::Helper));
    assert_eq!(of("sendemail.smtpserveroption"), Some(Kind::Arguments));
    assert_eq!(of("sendemail.work.smtpserveroption"), Some(Kind::Arguments));
    assert_eq!(of("sendemail.work.sendmailcmd"), Some(Kind::Command));
    assert_eq!(of("sendemail.work.smtpsslcertpath"), Some(Kind::Path));
    assert_eq!(of("sendemail.mailmap.file"), Some(Kind::Path));
    assert_eq!(of("help.htmlpath"), Some(Kind::Path));
    assert_eq!(of("gpg.ssh.allowedsignersfile"), Some(Kind::Path));
    assert_eq!(of("gpg.ssh.revocationfile"), Some(Kind::Path));
    for key in [
        "http.sslcainfo",
        "http.sslcapath",
        "http.sslcert",
        "http.sslkey",
        "http.proxysslcainfo",
        "http.proxysslcert",
        "http.proxysslkey",
        "http.cookiefile",
        "http.pinnedpubkey",
        "http.https://e.invalid/.sslcainfo",
    ] {
        assert_eq!(of(key), Some(Kind::Path), "{key}");
    }
    assert_eq!(of("alias.foo.bar"), Some(Kind::Alias));
    assert_eq!(of("alias.foo.command"), Some(Kind::Alias));
    assert_eq!(of("bundle.b.uri"), Some(Kind::Url));
    assert_eq!(of("submodule.s.gitdir"), Some(Kind::Path));
}

/// A documented key as the table reads it: each placeholder (`<name>`, `*`) a plain word.
fn instance(documented: &str) -> String {
    let mut out = String::new();
    let mut in_angle = false;
    for c in documented.chars() {
        match c {
            '<' => in_angle = true,
            '>' => {
                in_angle = false;
                out.push('x');
            }
            '*' if !in_angle => out.push('x'),
            _ if in_angle => {}
            _ => out.push(c),
        }
    }
    out
}

fn not_run(key: &str) -> Option<&'static str> {
    NOT_RUN.iter().find_map(|(reason, keys)| {
        keys.iter()
            .any(|k| *k == key || (k.ends_with('.') && key.starts_with(k)))
            .then_some(*reason)
    })
}

/// Every key the installed git documents (`git help --config`, run by the launcher's own
/// cleared-environment git) is in the table or in [`NOT_RUN`], with a reason; and no entry of
/// [`NOT_RUN`] names a key the table reads or one git no longer documents.
#[test]
fn every_documented_key_is_in_the_table_or_not_run() {
    let home = tempfile::tempdir().unwrap();
    let git = crate::owner::tests::lab_git(home.path());
    let text = git.text(home.path(), &["help", "--config"]).unwrap();
    let documented: Vec<&str> = text
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('\''))
        .collect();
    assert!(documented.len() > 900, "{} keys", documented.len());
    let mut wrong = Vec::new();
    for key in &documented {
        match (kind(&instance(key)), not_run(key)) {
            (None, None) => wrong.push(format!("{key}: neither in the table nor in NOT_RUN")),
            (Some(found), Some(reason)) if exact_not_run(key) => wrong.push(format!(
                "{key}: in the table as {:?} and in NOT_RUN ({reason})",
                found.kind
            )),
            _ => {}
        }
    }
    for (reason, keys) in NOT_RUN {
        for k in *keys {
            let used = documented
                .iter()
                .any(|key| key == k || (k.ends_with('.') && key.starts_with(k)));
            if !used {
                wrong.push(format!(
                    "NOT_RUN names {k} ({reason}), which git does not document"
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} keys:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

fn exact_not_run(key: &str) -> bool {
    NOT_RUN.iter().any(|(_, keys)| keys.contains(&key))
}
