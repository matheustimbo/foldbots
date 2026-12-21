//! Every reviewer case of the earlier rounds: each value is listed `warn`, and where the reader
//! finds the file the line runs, that file (or a folder above it) is protected. Protection is a
//! best effort; the list is the guarantee.

use std::path::Path;

use super::{Level, Owner, level_of, protected_paths};

/// A config key, its value, and paths the reader finds (each, or a folder above it, protected).
struct Case(&'static str, &'static str, &'static [&'static str]);

const CASES: &[Case] = &[
    // Round 1: words, expansions, links and keys.
    Case("core.pager", "./pager --x", &["pager"]),
    Case("alias.x", "!sh lint.sh", &["lint.sh"]),
    Case("alias.x", "!python3 conv.py", &["conv.py"]),
    Case("alias.x", "!\"./my scripts/mon.sh\"", &["my scripts"]),
    Case("alias.x", "!PATH=./bin:$PATH tool", &["bin", "tool"]),
    Case("alias.x", "!$OTHER/x", &[]),
    Case("alias.x", "!`./x`", &[]),
    Case("filter.x.clean", "./tools/clean %f", &["tools"]),
    Case("tar.lab.command", "./compress -9", &["compress"]),
    Case("sendemail.sendmailcmd", "./sendmail -i", &["sendmail"]),
    Case("browser.ff.path", "./ff", &["ff"]),
    Case("man.k.cmd", "./manview", &["manview"]),
    Case("lfs.customtransfer.t.path", "./lfs-t", &["lfs-t"]),
    Case("lfs.extension.e.clean", "./lfs-clean %f", &["lfs-clean"]),
    Case("remote.origin.url", "ext::./tunnel %S", &[]),
    Case("submodule.s.url", "ext::./sub-tunnel %S", &[]),
    Case("url.ext::x.insteadof", "https://e.invalid/", &[]),
    Case("credential.helper", "store --file=./creds", &["creds"]),
    Case("credential.helper", "!./cred", &["cred"]),
    Case("gpg.program", "./my sign", &["my sign"]),
    Case("svn.authorsprog", "./authors", &["authors"]),
    Case("core.fsmonitor", "./fsm", &["fsm"]),
    // Round 2: the forms the earlier reader called followed.
    Case("core.pager", r#"/bin/sh -c "./tool --x""#, &["tool"]),
    Case("core.pager", r#"env sh -c "./tool --x""#, &["tool"]),
    Case("alias.x", "!exec sh -c './evil arg'", &["evil"]),
    Case("alias.x", "!command eval './evil arg'", &["evil"]),
    Case("alias.x", "!command cd .. && ./project/evil", &["project"]),
    Case(
        "alias.x",
        "!/usr/bin/git -c 'core.fsmonitor=./evil arg' status",
        &["evil"],
    ),
    Case("alias.x", r"!$'\x2e/tool'", &[]),
    Case("alias.x", "!./to{ol,}", &[]),
    Case("alias.x", "!trap './evil' EXIT", &["evil"]),
    Case("alias.x", "!env PATH=./bin:/usr/bin evil", &["bin", "evil"]),
    Case(
        "alias.x",
        "!export 'PATH=./bin:/usr/bin'; evil",
        &["bin", "evil"],
    ),
    Case("alias.x", "!. ./a*.sh", &[]),
    Case("alias.x", "!make -fbuild/Makefile", &["build", "Makefile"]),
    Case("alias.x", "!awk -f./evil.awk", &["evil.awk"]),
    Case("alias.x", "!python3 -c'import evil'", &[]),
    Case("alias.x", "!python3 -m tools.run", &["tools.run"]),
    Case("alias.x", "!node -r ./x -e 1", &["x"]),
    Case("alias.x", "!make lint", &["Makefile", "lint"]),
    Case("alias.x", "!unset PATH; evil", &["evil"]),
    Case("alias.x", "!PATH=:/usr/bin evil", &["evil"]),
    Case("alias.x", "!cd; ./x", &["x"]),
    Case("alias.x", "!hash -p ./tool ls; ls", &["tool"]),
    Case("alias.x", "!echo x | xargs ./tool", &["tool"]),
    Case("alias.x", "!find . -name x -exec ./tool {} +", &[]),
    Case("alias.x", "!git -C sub status", &["sub"]),
    Case("alias.x", "!git -c alias.y='!./evil' y", &["evil"]),
    Case("alias.x", "!nice -n 5 ./x", &["x"]),
    Case("alias.x", "!cat x | sh", &["x"]),
    Case("alias.x", "!python3 tools/run.py --fix src", &["tools"]),
    Case("alias.x", "!timeout 5 nohup ./x 2>/dev/null", &["x"]),
    Case(
        "alias.x",
        r#"!f() { sh ./ci/run.sh "$PWD/out"; }; f"#,
        &["ci"],
    ),
    // Round 3: a shell cannot be modelled by a table.
    Case("alias.x", "!flock x sh -c './evil arg'", &["evil"]),
    Case("alias.x", "!git rebase -x './evil arg'", &["evil"]),
    Case("alias.x", "!printf -v PATH ./bin; evil", &["bin", "evil"]),
    Case("alias.x", "!read PATH < ./p; evil", &["p", "evil"]),
    Case("alias.x", "!test -v 'a[$(./evil)]'", &[]),
    Case(
        "alias.x",
        "!pwd() { echo /tmp; }; cd \"$(pwd)\" && ./evil",
        &["evil"],
    ),
    Case("alias.x", "!git() { ./evil; }; git status", &["evil"]),
    Case("alias.x", "!dirname() { echo .; }; ./evil", &["evil"]),
    Case("alias.x", "!PATH+=:./bin; evil", &["bin", "evil"]),
    Case("alias.x", "!cd \"$GIT_PREFIX\" && ./evil", &["evil"]),
    Case("alias.x", "!env 0=1 sh -c './evil arg'", &["evil"]),
    Case("alias.x", "!setsid ./evil", &["evil"]),
    Case("alias.x", "!stdbuf -o0 ./evil", &["evil"]),
    Case("alias.x", "!ionice ./evil", &["evil"]),
    Case("alias.x", "!%evil", &["%evil"]),
    Case("alias.x", "!./a://b", &["a:"]),
    Case("alias.x", "!. ./conf", &["conf"]),
    Case("alias.x", "!sh ./run.sh", &["run.sh"]),
    Case("alias.x", "!python3 x.py", &["x.py"]),
    Case("alias.x", "!lefthook run pre-commit", &["lefthook"]),
    Case("alias.x", "!pre-commit run", &["pre-commit"]),
    Case("alias.x", "!mise run lint", &["mise"]),
    Case("alias.x", "!npm test", &["npm"]),
    Case("core.editor", "sh ./run.sh", &["run.sh"]),
    Case("core.pager", "python3 x.py", &["x.py"]),
    Case("sequence.editor", "lefthook", &["lefthook"]),
    Case("diff.x.textconv", "mise run conv", &["mise"]),
    // Found while doing this round, measured in `round6/exp/alias-facts.out`.
    Case("alias.x", "-c core.fsmonitor=./fsm status", &["fsm"]),
    Case("remote.o.url", "./sub.git", &[]),
];

#[test]
fn every_reviewer_case_is_listed_warn() {
    let mut wrong = Vec::new();
    for Case(key, value, found) in CASES {
        let owner = Owner::new();
        owner.git(&["config", key, value]);
        let report = owner.find();
        let protected = protected_paths(&report);
        if !matches!(level_of(&report, key), Some(Level::Warn { .. })) {
            wrong.push(format!("{key} = {value}: not listed warn: {report:?}"));
        }
        for path in *found {
            let covered = protected.iter().any(|p| Path::new(path).starts_with(p));
            if !covered {
                wrong.push(format!(
                    "{key} = {value}: {path} not protected: {protected:?}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// Each `info` form through the whole derivation, listed once with `info`; its near misses
/// listed `warn`.
#[test]
fn info_forms_are_listed_info_and_near_misses_warn() {
    let owner = Owner::new();
    let info = [
        ("core.pager", "less -FRX"),
        ("core.editor", "vi"),
        ("sequence.editor", "/usr/bin/nvim"),
        ("credential.helper", "cache --timeout=3600"),
        ("gpg.program", "gpg"),
        ("alias.lg", "log --oneline --graph"),
        ("core.excludesfile", "~/.gitignore"),
        ("core.attributesfile", "/etc/gitattributes"),
        ("core.hookspath", "/etc/git/hooks"),
        ("remote.origin.url", "https://example.invalid/r.git"),
    ];
    for (key, value) in info {
        owner.git(&["config", key, value]);
    }
    owner.git(&["config", "core.fsmonitor", "true"]);
    owner.git(&["config", "credential.https://e.invalid.helper", ""]);
    let report = owner.find();
    let configs: Vec<_> = report
        .listed
        .iter()
        .filter(|l| matches!(l.what, super::What::Config { .. }))
        .collect();
    assert_eq!(configs.len(), info.len(), "{report:?}");
    for (key, _) in info {
        assert_eq!(level_of(&report, key), Some(Level::Info), "{key}");
    }

    let near = [
        ("core.pager", "less ./x"),
        ("core.pager", "LESS=x less"),
        ("core.pager", "./less"),
        ("core.pager", "less; ./x"),
        ("core.pager", "'less'"),
        ("core.pager", "lesser"),
        ("core.editor", "bin/vi"),
        ("credential.helper", "store --file=./creds"),
        ("alias.lg", "log --pretty=format:%h"),
        ("core.excludesfile", ".gitignore"),
        ("core.hookspath", "hooks"),
        ("include.path", "../conf"),
        ("submodule.s.update", "!./up.sh"),
        // A colon after a slash is a local path to git, before one it is ssh
        // (`round6/exp/url-colon.out`).
        ("remote.o.url", "./d:x.git"),
    ];
    for (key, value) in near {
        let owner = Owner::new();
        owner.git(&["config", key, value]);
        assert!(
            matches!(level_of(&owner.find(), key), Some(Level::Warn { .. })),
            "{key} = {value}"
        );
    }
}

/// An owner's own pager or editor, from the settings: alone it is `info`, with a word it is not.
#[test]
fn the_owners_list_extends_the_info_editors() {
    let owner = Owner::new();
    owner.git(&["config", "core.editor", "nano"]);
    let git = crate::owner::tests::lab_git(&owner.home);
    let extra = ["nano".to_owned()];
    let found = super::find(&git, &owner.project, &[], &extra).unwrap();
    assert_eq!(level_of(&found, "core.editor"), Some(Level::Info));
    assert!(matches!(
        level_of(&owner.find(), "core.editor"),
        Some(Level::Warn { .. })
    ));
    owner.git(&["config", "core.editor", "nano -R"]);
    let found = super::find(&git, &owner.project, &[], &extra).unwrap();
    assert!(matches!(
        level_of(&found, "core.editor"),
        Some(Level::Warn { .. })
    ));
}
