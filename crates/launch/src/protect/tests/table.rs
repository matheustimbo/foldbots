//! The second review's cases, each with its exact outcome: what is protected, and whether the
//! value is unresolved. Each line ran end to end on the earlier code with nothing unresolved
//! while the owner's git then ran a file the bot could write (`landing` shows five of them).

use super::{Owner, protected_paths, unresolved_keys};

/// A config key, its value, the paths protected and whether the value is unresolved.
struct Case(&'static str, &'static str, &'static [&'static str], bool);

const CASES: &[Case] = &[
    Case("core.pager", r#"/bin/sh -c "./tool --x""#, &["tool"], false),
    Case(
        "core.pager",
        r#"env sh -c "./tool --x""#,
        &["env", "sh", "tool"],
        false,
    ),
    Case(
        "alias.x",
        "!exec sh -c './evil arg'",
        &["arg", "evil", "sh"],
        false,
    ),
    Case("alias.x", "!command eval './evil arg'", &[], true),
    Case(
        "alias.x",
        "!command cd .. && ./project/evil",
        &["project"],
        true,
    ),
    // What follows a command the reader does not model is still protected, the value
    // unresolved: husky's `h` sources a file it computes, then puts `node_modules/.bin` first
    // in PATH.
    Case(
        "alias.x",
        "!i=\"${X:-$HOME}/init.sh\"\n[ -f \"$i\" ] && . \"$i\"\nexport PATH=\"node_modules/.bin:$PATH\"\nsh -e \"$i\"",
        &["node_modules", "sh"],
        true,
    ),
    Case(
        "alias.x",
        "!/usr/bin/git -c 'core.fsmonitor=./evil arg' status",
        &["arg", "evil"],
        false,
    ),
    Case("alias.x", r"!$'\x2e/tool'", &[], true),
    Case("alias.x", "!./to{ol,}", &[], true),
    Case("alias.x", "!trap './evil' EXIT", &[], true),
    Case(
        "alias.x",
        "!env PATH=./bin:/usr/bin evil",
        &["bin", "env", "evil"],
        false,
    ),
    Case(
        "alias.x",
        "!export 'PATH=./bin:/usr/bin'; evil",
        &["bin", "evil"],
        false,
    ),
    Case("alias.x", "!. ./a*.sh", &[], true),
    Case(
        "alias.x",
        "!make -fbuild/Makefile",
        &["GNUmakefile", "Makefile", "make", "makefile"],
        true,
    ),
    Case("alias.x", "!awk -f./evil.awk", &["awk"], true),
    Case("alias.x", "!python3 -c'import evil'", &["python3"], true),
    Case("alias.x", "!python3 -m tools.run", &["python3"], true),
    Case("alias.x", "!node -r ./x -e 1", &["node"], true),
    Case(
        "alias.x",
        "!make lint",
        &["GNUmakefile", "Makefile", "make", "makefile"],
        true,
    ),
    // Measured here (`round5/exp/shell-facts.out`): with `PATH` unset, or an empty entry in it,
    // bash looks in the current folder.
    Case("alias.x", "!unset PATH; evil", &["evil"], true),
    Case("alias.x", "!PATH=:/usr/bin evil", &["evil"], true),
    Case("alias.x", "!cd; ./x", &["x"], true),
    Case("alias.x", "!cd && ./x", &["x"], true),
    Case("alias.x", "!hash -p ./tool ls; ls", &["ls"], true),
    Case("alias.x", "!echo x | xargs ./tool", &["xargs"], true),
    Case(
        "alias.x",
        "!find . -name x -exec ./tool {} +",
        &["find"],
        true,
    ),
    Case("alias.x", "!git -C sub status", &["git"], true),
    Case(
        "alias.x",
        "!git -c alias.y='!./evil' y",
        &["evil", "git"],
        false,
    ),
    Case("alias.x", "!nice -n 5 ./x", &["nice"], true),
    Case("alias.x", "!cat x | sh", &["cat", "sh", "x"], true),
    // The forms that resolve: a script file and its plain arguments, a wrapper with no option.
    Case(
        "alias.x",
        "!python3 tools/run.py --fix src",
        &["python3", "src", "tools"],
        false,
    ),
    Case(
        "alias.x",
        "!timeout 5 nohup ./x 2>/dev/null",
        &["nohup", "timeout", "x"],
        false,
    ),
    Case(
        "alias.x",
        r#"!f() { sh ./ci/run.sh "$PWD/out"; }; f"#,
        &["ci", "f", "out", "sh"],
        false,
    ),
];

#[test]
fn each_case_ends_as_the_review_requires() {
    let mut wrong = Vec::new();
    for Case(key, value, protected, unresolved) in CASES {
        let owner = Owner::new();
        owner.git(&["config", key, value]);
        let report = owner.find();
        let got = (protected_paths(&report), !report.unresolved.is_empty());
        let keys = unresolved_keys(&report);
        let want: Vec<String> = protected.iter().map(|p| (*p).to_owned()).collect();
        if got != (want.clone(), *unresolved) || keys.iter().any(|k| k != key) {
            wrong.push(format!(
                "{key} = {value}\n    got {got:?} {keys:?}\n    want {:?}",
                (want, *unresolved)
            ));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
