#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::PathBuf;

use super::{Reason, Verdict, alias, command, credential, path, program, url};

const NONE: &[String] = &[];

fn quiet(verdict: &Verdict) -> bool {
    !matches!(verdict, Verdict::Reported(_))
}

/// Each allow-listed form, quiet.
#[test]
fn the_allow_listed_forms_are_quiet() {
    for value in [
        "",
        "less",
        "less -S",
        "less -+F",
        "less -FRX",
        "cat",
        "vi",
        "/usr/bin/vim",
        "ssh",
        "true",
    ] {
        assert!(quiet(&command(value, NONE)), "{value:?}");
    }
    assert_eq!(
        command("/usr/bin/less -R", NONE),
        Verdict::Outside(PathBuf::from("/usr/bin/less"))
    );
    assert_eq!(program("gpg", NONE), Verdict::Quiet);
    assert_eq!(
        program("/usr/bin/ssh-keygen", NONE),
        Verdict::Outside(PathBuf::from("/usr/bin/ssh-keygen"))
    );
    for value in ["", "cache", "cache --timeout=3600", "store", "libsecret"] {
        assert_eq!(credential(value, NONE), Verdict::Quiet, "{value:?}");
    }
    assert_eq!(
        credential("/usr/lib/git-core/git-credential-libsecret", NONE),
        Verdict::Outside(PathBuf::from("/usr/lib/git-core/git-credential-libsecret"))
    );
    for value in ["log --oneline --graph", "status", "commit -v", "st"] {
        assert_eq!(alias(value, NONE), Verdict::Quiet, "{value:?}");
    }
    assert_eq!(alias("!less", NONE), Verdict::Quiet);
    assert_eq!(
        command("nano", &["nano".to_owned()]),
        Verdict::Quiet,
        "the owner's own list"
    );
    for value in ["/etc/gitattributes", "~/.gitignore", ":(optional)~/.x"] {
        assert!(path(value), "{value}");
    }
    for value in [
        "https://example.invalid/r.git",
        "git@example.invalid:r.git",
        "ssh://example.invalid/r",
        "gcrypt::rsync://x",
    ] {
        assert_eq!(url(value), Verdict::Quiet, "{value}");
    }
    assert_eq!(
        url("/srv/r.git"),
        Verdict::Outside(PathBuf::from("/srv/r.git"))
    );
    assert_eq!(
        url("file:///srv/r.git"),
        Verdict::Outside(PathBuf::from("/srv/r.git"))
    );
}

/// The same programs one step off: each is reported, with its reason.
#[test]
fn near_misses_are_reported() {
    use Reason::*;
    let cases: &[(&str, Reason)] = &[
        ("less ./x", NotInert),
        ("less x", NotInert),
        ("less -k./lk", NotInert),
        ("less -klk", NotInert),
        ("less --lesskey-file=lk", NotInert),
        ("less -S ", ShellLine),
        (" less", ShellLine),
        ("less  -S", ShellLine),
        ("'less'", ShellLine),
        ("less;./x", ShellLine),
        ("less; ./x", ShellLine),
        ("less && ./x", ShellLine),
        ("less | ./x", ShellLine),
        ("less\n./x", ShellLine),
        ("less\t-S", ShellLine),
        ("less $X", ShellLine),
        ("less ~/x", ShellLine),
        ("less -S#", ShellLine),
        ("LESSOPEN=x less", ShellLine),
        ("PATH=. less", ShellLine),
        ("./less", ProjectFile),
        ("bin/less", ProjectFile),
        ("../less", ProjectFile),
        ("lesser", NotInert),
        ("vim -u x", NotInert),
        ("vim -uvimrc", NotInert),
        ("ssh -oProxyCommand=x", NotInert),
        ("sh", NotInert),
        ("sh -c x", NotInert),
        ("python3 x.py", NotInert),
        ("npm", NotInert),
        ("lefthook", NotInert),
        ("pre-commit", NotInert),
        ("mise", NotInert),
        ("setsid less", NotInert),
        ("env less", NotInert),
        ("-less", NotInert),
        ("git", NotInert),
        ("emacs", NotInert),
        ("code --wait", NotInert),
        ("%less", ShellLine),
        ("less://x", ShellLine),
    ];
    let mut wrong = Vec::new();
    for (value, reason) in cases {
        let got = command(value, NONE);
        if got != Verdict::Reported(*reason) {
            wrong.push(format!("{value:?}: {got:?}, want {reason:?}"));
        }
    }
    let others: &[(Verdict, Reason)] = &[
        (program("./gpg", NONE), ProjectFile),
        (program("/usr/bin/my gpg", NONE), NotInert),
        (program("my gpg", NONE), ProjectFile),
        (program("mygpg", NONE), NotInert),
        (credential("store --file=./creds", NONE), NotInert),
        (credential("store --file ~/.creds", NONE), ShellLine),
        (credential("cache --timeout=x", NONE), NotInert),
        (credential("!./cred", NONE), ProjectFile),
        (credential("!f() { cat x; }; f", NONE), ShellLine),
        (credential("../../x", NONE), ProjectFile),
        (credential("manager", NONE), NotInert),
        (alias("-c core.fsmonitor=./fsm status", NONE), NotInert),
        (alias("rebase -x ./evil", NONE), NotInert),
        (alias("rebase -xmake", NONE), NotInert),
        (alias("difftool --extcmd=./x", NONE), NotInert),
        (alias("fetch --upload-pack=./x", NONE), NotInert),
        (alias("log --pretty=format:%h", NONE), NotInert),
        (alias("!./x", NONE), ProjectFile),
        (alias("!sh -c './x'", NONE), ShellLine),
        (url("ext::sh -c x"), NotInert),
        (url("EXT::x"), NotInert),
        (url("./sub.git"), ProjectFile),
        (url("sub.git"), ProjectFile),
        (url("../up.git"), ProjectFile),
        (url("file://sub.git"), ProjectFile),
    ];
    for (n, (got, reason)) in others.iter().enumerate() {
        if *got != Verdict::Reported(*reason) {
            wrong.push(format!("case {n}: {got:?}, want {reason:?}"));
        }
    }
    for value in [
        "./x",
        "x",
        "~user/x",
        "/a b",
        "/a;b",
        "%(prefix)/x",
        "$HOME/x",
        "",
    ] {
        if path(value) && value.starts_with('/') {
            wrong.push(format!("path {value:?} is strict"));
        }
    }
    for value in ["~user/x", "/a b", "/a;b", "%(prefix)/x", "$HOME/x", ""] {
        if path(value) {
            wrong.push(format!("path {value:?} is strict"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The strict form, parsed back with nothing of the module: words split on single spaces, each
/// of plain characters; the program a bare name or an absolute path, on this test's own copy
/// of the list; each further word an option that program takes.
fn strict(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    let allowed = |c: char| {
        c.is_ascii_lowercase()
            || c.is_ascii_uppercase()
            || c.is_ascii_digit()
            || matches!(c, '_' | '.' | '/' | '+' | '@' | ',' | '=' | '-')
    };
    let words: Vec<&str> = value.split(' ').collect();
    if words
        .iter()
        .any(|w| w.is_empty() || !w.chars().all(allowed))
    {
        return false;
    }
    let program = words[0];
    if program.contains('=') || (program.contains('/') && !program.starts_with('/')) {
        return false;
    }
    let name = program.rsplit('/').next().unwrap();
    let less_flag = |w: &str| {
        let w = w.strip_prefix("-").unwrap_or("");
        let w = w.strip_prefix("+").unwrap_or(w);
        !w.is_empty() && w.bytes().all(|b| b"FRSX".contains(&b))
    };
    let timeout = |w: &str| {
        w.strip_prefix("--timeout=")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    let args = &words[1..];
    match name {
        "less" => args.iter().all(|w| less_flag(w)),
        "git-credential-cache" => args.iter().all(|w| timeout(w)),
        "more"
        | "cat"
        | "vi"
        | "vim"
        | "gvim"
        | "nvim"
        | "vimdiff"
        | "gvimdiff"
        | "nvimdiff"
        | "meld"
        | "kdiff3"
        | "kompare"
        | "tkdiff"
        | "xxdiff"
        | "opendiff"
        | "git-credential-store"
        | "git-credential-libsecret"
        | "git-credential-osxkeychain"
        | "gpg"
        | "gpg2"
        | "gpgsm"
        | "ssh-keygen"
        | "ssh"
        | "sendmail"
        | "true" => args.is_empty(),
        _ => false,
    }
}

/// A small generator with a fixed seed, so a failure reruns the same way.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

/// Values from a grammar that mixes the listed programs with any printable byte, folders and
/// option words: quiet implies the strict form.
#[test]
fn quiet_implies_the_strict_form() {
    const PROGRAMS: &[&str] = &[
        "less",
        "cat",
        "vi",
        "ssh",
        "true",
        "git-credential-cache",
        "gpg",
        "sh",
        "python3",
        "lesser",
        "les",
    ];
    const FOLDERS: &[&str] = &["", "/usr/bin/", "./", "bin/", "/", "../", "~/", "$X/"];
    const WORDS: &[&str] = &[
        "-S",
        "-+F",
        "-FRX",
        "-k",
        "./x",
        "x",
        "--timeout=5",
        "--timeout=",
        "-c",
        "=",
        "--x=./y",
        "-R",
        "-",
        "--",
        ";",
        "&&",
        "|",
        "'",
        "\"",
    ];
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut quiet_seen = 0;
    for _ in 0..50_000 {
        let mut value = String::new();
        if rng.below(8) == 0 {
            value.push_str(rng.pick(&["A=1 ", "PATH=. ", " ", "!"]));
        }
        value.push_str(rng.pick(FOLDERS));
        value.push_str(rng.pick(PROGRAMS));
        for _ in 0..rng.below(4) {
            value.push_str(rng.pick(&[" ", " ", "  ", "\t", ";"]));
            if rng.below(3) == 0 {
                let byte = 0x20 + rng.below(0x5f) as u8;
                value.push(byte as char);
            } else {
                value.push_str(rng.pick(WORDS));
            }
        }
        let credential_line = match value.strip_prefix('!') {
            Some(line) => line.to_owned(),
            None if value.is_empty() || value.starts_with('/') => value.clone(),
            None => format!("git-credential-{value}"),
        };
        let checks = [
            (command(&value, NONE), value.clone()),
            (program(&value, NONE), value.clone()),
            (credential(&value, NONE), credential_line),
        ];
        for (verdict, as_run) in checks {
            if quiet(&verdict) {
                quiet_seen += 1;
                assert!(strict(&as_run), "quiet but not strict: {value:?}");
            }
        }
    }
    assert!(
        quiet_seen > 1000,
        "the grammar reaches the quiet forms: {quiet_seen}"
    );
}
