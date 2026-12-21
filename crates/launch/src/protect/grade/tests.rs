#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use super::{Grader, Level, Reason};
use crate::protect::keys::{self, Kind};

/// A lab: a project, a home, a state folder the bot writes, and a folder apart from them.
struct Lab {
    _dir: tempfile::TempDir,
    base: PathBuf,
    project: PathBuf,
    home: PathBuf,
    state: PathBuf,
    builtins: BTreeSet<String>,
}

impl Lab {
    fn new() -> Lab {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let [project, home, state, apart] =
            ["p", "home", "state", "apart"].map(|name| base.join(name));
        for folder in [&project, &home, &state, &apart] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let builtins = ["log", "status", "commit", "diff"]
            .map(str::to_owned)
            .into();
        Lab {
            _dir: dir,
            base,
            project,
            home,
            state,
            builtins,
        }
    }

    fn grade_with(&self, key: &str, value: &str, inert: &[String]) -> Level {
        let bot = [self.state.clone()];
        let grader = Grader {
            root: &self.project,
            real: &self.project,
            home: &self.home,
            bot: &bot,
            inert,
            builtins: &self.builtins,
        };
        let kind = keys::kind(key).map(|f| f.kind).unwrap_or(Kind::Command);
        grader.grade(key, kind, value, &self.project)
    }

    fn grade(&self, key: &str, value: &str) -> Level {
        self.grade_with(key, value, &[])
    }
}

const PAGER: &[&str] = &["core.pager", "pager.log"];
const EDITOR: &[&str] = &["core.editor", "sequence.editor"];
const CREDENTIAL: &[&str] = &["credential.helper", "credential.https://e.invalid.helper"];
const SIGNING: &[&str] = &["gpg.program", "gpg.ssh.program", "gpg.x509.program"];
const SSH: &[&str] = &["core.sshcommand"];
const URL: &[&str] = &[
    "remote.o.url",
    "remote.o.pushurl",
    "submodule.s.url",
    "bundle.b.uri",
];
const PATH: &[&str] = &[
    "core.hookspath",
    "include.path",
    "core.excludesfile",
    "http.sslcainfo",
];

/// Each class, each program or form it names: `info`.
#[test]
fn each_class_grades_its_own_programs_info() {
    let lab = Lab::new();
    let classes: &[(&[&str], &[&str])] = &[
        (
            PAGER,
            &["less", "less -S", "less -+F", "less -FRX", "more", "cat"],
        ),
        (EDITOR, &["vi", "vim", "nvim", "gvim", "/usr/bin/nvim"]),
        (
            CREDENTIAL,
            &[
                "cache",
                "cache --timeout=3600",
                "store",
                "libsecret",
                "osxkeychain",
            ],
        ),
        (
            SIGNING,
            &["gpg", "gpg2", "gpgsm", "ssh-keygen", "/usr/bin/gpg"],
        ),
        (SSH, &["ssh", "/usr/bin/ssh"]),
        (&["alias.l"], &["log", "log --oneline --graph", "status -s"]),
        (
            URL,
            &[
                "https://example.invalid/r.git",
                "http://example.invalid/r",
                "ssh://git@example.invalid/r",
                "git://example.invalid/r",
                "git@example.invalid:r.git",
                "example.invalid:r.git",
            ],
        ),
        (
            PATH,
            &["/etc/gitconfig.d/x", "~/.gitignore", ":(optional)~/x"],
        ),
    ];
    let mut wrong = Vec::new();
    for (keys, values) in classes {
        for key in *keys {
            for value in *values {
                let level = lab.grade(key, value);
                if level != Level::Info {
                    wrong.push(format!("{key} = {value}: {level:?}"));
                }
            }
        }
    }
    let base = lab.base.join("apart/hooks");
    if lab.grade("core.hookspath", &base.display().to_string()) != Level::Info {
        wrong.push(format!("core.hookspath = {}: not info", base.display()));
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The same programs one step off: under another class, with an option, with a path argument,
/// as a path in a place the bot writes. Each `warn`, with its reason.
#[test]
fn near_misses_are_warn() {
    use Reason::*;
    let lab = Lab::new();
    let state = lab.state.display().to_string();
    let project = lab.project.display().to_string();
    std::fs::create_dir_all(lab.project.join("sub")).unwrap();
    std::fs::create_dir_all(lab.base.join("outside_hooks")).unwrap();
    let cases: Vec<(&str, String, Reason)> = vec![
        // The same program under another class.
        ("core.editor", "less".into(), NotInert),
        ("core.pager", "vi".into(), NotInert),
        ("diff.external", "nvim".into(), NotInert),
        ("diff.x.textconv", "nvim".into(), NotInert),
        ("difftool.x.cmd", "nvim".into(), NotInert),
        ("core.sshcommand", "gpg".into(), NotInert),
        ("gpg.program", "ssh".into(), NotInert),
        ("credential.helper", "cat".into(), Helper),
        ("interactive.difffilter", "cat".into(), NotInert),
        ("core.askpass", "cat".into(), NotInert),
        // With an option or a path argument.
        ("core.pager", "less -k./lk".into(), NotInert),
        ("core.pager", "less ./x".into(), NotInert),
        ("core.pager", "cat x".into(), NotInert),
        ("core.editor", "vi -S x".into(), NotInert),
        ("core.editor", "nvim +x".into(), NotInert),
        ("core.sshcommand", "ssh -F x".into(), NotInert),
        ("gpg.program", "gpg --homedir x".into(), NotInert),
        ("credential.helper", "store --file=./creds".into(), NotInert),
        ("credential.helper", "cache --timeout=x".into(), NotInert),
        ("alias.x", "log --output=x".into(), NotInert),
        ("alias.x", "log -p x".into(), NotInert),
        ("alias.x", "log -Sx".into(), NotInert),
        ("alias.x", "commit -Fx".into(), NotInert),
        ("credential.helper", "!x".into(), ShellLine),
        // Forms that are not plain words, or paths.
        ("core.pager", "LESS=x less".into(), ShellLine),
        ("core.pager", "less; ./x".into(), ShellLine),
        ("core.pager", "'less'".into(), ShellLine),
        ("core.pager", "less  -S".into(), ShellLine),
        ("core.pager", "./less".into(), ProjectFile),
        ("core.pager", "bin/less".into(), ProjectFile),
        ("core.pager", "lesser".into(), NotInert),
        ("core.pager", format!("{state}/less"), BotPlace),
        (
            "core.pager",
            format!("{project}/sub/../../less"),
            ProjectFile,
        ),
        ("core.pager", "/proc/self/cwd/less".into(), PathNotPlain),
        ("core.pager", "/usr/bin/../bin/less".into(), PathNotPlain),
        ("alias.x", "!less".into(), ShellLine),
        ("alias.check", "lint".into(), NotInert),
        ("alias.foo.bar", "lint".into(), NotInert),
        // Keys no class names, and tools.
        ("diff.tool", "nvimdiff".into(), Tool),
        ("diff.tool", "../x".into(), Tool),
        ("merge.tool", "vimdiff".into(), Tool),
        ("web.browser", "firefox".into(), Tool),
        ("remote.origin.vcs", "ext".into(), Helper),
        ("pull.twohead", "ort".into(), Helper),
        ("pull.octopus", "octopus".into(), Helper),
        ("sendemail.smtpserveroption", "-v".into(), NotInert),
        (
            "sendemail.smtpserver",
            "smtp.example.invalid".into(),
            NotInert,
        ),
        ("submodule.s.update", "checkout".into(), NotInert),
        ("submodule.s.update", "!./up.sh".into(), ProjectFile),
        ("filter.x.clean", "cat".into(), NotInert),
        ("gpg.ssh.defaultkeycommand", "ssh-add -L".into(), NotInert),
        ("difftool.x.path", "./tool".into(), ProjectFile),
        ("difftool.x.path", "/usr/bin/meld".into(), NotInert),
        // URLs.
        ("remote.o.url", "ext::sh -c x".into(), ShellLine),
        ("remote.o.url", "EXT::x".into(), ShellLine),
        ("remote.o.url", "myhelper::x".into(), Helper),
        ("remote.o.url", "gcrypt::rsync://x".into(), Helper),
        ("remote.o.url", "foo://x".into(), Helper),
        ("remote.o.url", "./a://b.git".into(), ProjectFile),
        ("remote.o.url", "./sub.git".into(), ProjectFile),
        ("remote.o.url", "./d:x.git".into(), ProjectFile),
        ("remote.o.url", "/srv/r.git".into(), Hook),
        ("remote.o.url", "file:///srv/r.git".into(), Hook),
        ("remote.o.url", "https://-x/r".into(), NotInert),
        ("remote.o.url", "-oProxyCommand=x:r".into(), NotInert),
        ("remote.o.url", "-x:r".into(), NotInert),
        ("remote.o.url", "https://e.invalid/a b".into(), NotInert),
        (
            "url.ext::x.insteadof",
            "https://e.invalid/".into(),
            ShellLine,
        ),
        // Paths.
        ("core.hookspath", "hooks".into(), ProjectFile),
        (
            "core.hookspath",
            "sub/../../outside_hooks".into(),
            ProjectFile,
        ),
        ("core.hookspath", format!("{project}/sub"), ProjectFile),
        (
            "core.hookspath",
            format!("{project}/.git/hooks"),
            ProjectFile,
        ),
        ("core.hookspath", format!("{state}/hooks"), BotPlace),
        ("core.hookspath", "/dev/shm/hooks".into(), PathNotPlain),
        ("core.hookspath", "~nosuch-lab-user/x".into(), Unreadable),
        ("include.path", "%(prefix)/x".into(), Unreadable),
        ("core.excludesfile", "../x".into(), ProjectFile),
        ("core.excludesfile", "~/../x".into(), PathNotPlain),
    ];
    let mut wrong = Vec::new();
    for (key, value, reason) in &cases {
        let level = lab.grade(key, value);
        if level != (Level::Warn { reason: *reason }) {
            wrong.push(format!("{key} = {value}: {level:?}, want {reason:?}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// A link in the way: one in a place the bot writes, or one into the project, makes a path that
/// reads as apart `warn`.
#[test]
fn a_link_through_a_place_the_bot_writes_is_warn() {
    let lab = Lab::new();
    symlink(&lab.state, lab.base.join("apart/to-state")).unwrap();
    symlink(&lab.project, lab.base.join("apart/to-project")).unwrap();
    let at = |rel: &str| lab.base.join(rel).display().to_string();
    assert_eq!(
        lab.grade("core.pager", &format!("{}/less", at("apart/to-state"))),
        Level::Warn {
            reason: Reason::BotPlace
        }
    );
    assert_eq!(
        lab.grade("core.hookspath", &at("apart/to-project/hooks")),
        Level::Warn {
            reason: Reason::ProjectFile
        }
    );
}

/// A path is read at every step: through a link apart from the project into `/proc`, through a
/// link in the project on the way to a system folder, and by the project's real path when the
/// settings name it through a link.
#[test]
fn every_step_and_spelling_of_a_path_is_read() {
    let lab = Lab::new();
    let warn = |reason| Level::Warn { reason };
    symlink("/proc/self", lab.base.join("apart/to-proc")).unwrap();
    let to_proc = lab.base.join("apart/to-proc/cwd/vi");
    assert_eq!(
        lab.grade("core.editor", &to_proc.display().to_string()),
        warn(Reason::PathNotPlain)
    );
    symlink("/usr/bin", lab.project.join("bin")).unwrap();
    symlink(lab.project.join("bin"), lab.base.join("apart/via")).unwrap();
    let via = lab.base.join("apart/via/less");
    assert_eq!(
        lab.grade("core.pager", &via.display().to_string()),
        warn(Reason::ProjectFile),
        "the link in the project is the bot's to change"
    );
    let named = lab.base.join("named");
    symlink(&lab.project, &named).unwrap();
    let bot = [lab.state.clone()];
    let grader = Grader {
        root: &named,
        real: &lab.project,
        home: &lab.home,
        bot: &bot,
        inert: &[],
        builtins: &lab.builtins,
    };
    let real = lab.project.join("less").display().to_string();
    assert_eq!(
        grader.grade("core.pager", Kind::Command, &real, &named),
        warn(Reason::ProjectFile)
    );
}

/// A relative path is never `info`, read from the folder it is relative to: an include's from
/// the including file's, here the home.
#[test]
fn a_relative_path_apart_from_the_project_is_warn() {
    let lab = Lab::new();
    let bot = [lab.state.clone()];
    let grader = Grader {
        root: &lab.project,
        real: &lab.project,
        home: &lab.home,
        bot: &bot,
        inert: &[],
        builtins: &lab.builtins,
    };
    assert_eq!(
        grader.grade("include.path", Kind::Include, "x.conf", &lab.home),
        Level::Warn {
            reason: Reason::PathNotPlain
        }
    );
}

/// The owner's list extends the pager and editor classes only, by name alone.
#[test]
fn the_owners_list_extends_pagers_and_editors_only() {
    let lab = Lab::new();
    let nano = ["nano".to_owned()];
    assert_eq!(lab.grade_with("core.editor", "nano", &nano), Level::Info);
    assert_eq!(lab.grade_with("pager.log", "nano", &nano), Level::Info);
    let warn = |reason| Level::Warn { reason };
    assert_eq!(lab.grade("core.editor", "nano"), warn(Reason::NotInert));
    assert_eq!(
        lab.grade_with("core.editor", "nano -R", &nano),
        warn(Reason::NotInert)
    );
    for key in ["gpg.program", "core.sshcommand", "diff.external"] {
        assert_eq!(
            lab.grade_with(key, "nano", &nano),
            warn(Reason::NotInert),
            "{key}"
        );
    }
    assert_eq!(
        lab.grade_with("credential.helper", "nano", &nano),
        warn(Reason::Helper)
    );
}

/// The installed git's builtins, read by the launcher's own git, hold what an alias needs.
#[test]
fn the_builtins_come_from_the_installed_git() {
    let home = tempfile::tempdir().unwrap();
    let git = crate::owner::tests::lab_git(home.path());
    let builtins = super::super::builtins(&git, home.path()).unwrap();
    for name in ["log", "status", "commit", "rebase"] {
        assert!(builtins.contains(name), "{name}");
    }
    assert!(!builtins.contains("lint"));
    assert!(Path::new("/usr/bin/git").exists());
}
