//! Every form the reader does not model leaves the line unresolved, wherever it stands: lines
//! made from a small grammar of such forms, in every position the grammar names.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use super::{Context, named};

/// Words the reader does not model, as an argument or a command's name.
const WORDS: &[&str] = &[
    r"$'\x2e/x'",
    r#"$"./x""#,
    "./{a,b}",
    "./x{a}",
    "{a}",
    "./a*",
    "./a?",
    "./[ab]",
    "./a/*/b",
    "[[",
    "`./x`",
    "$X",
    "./$X",
    "${X:-./a}",
    "$(./x)",
    "$((1))",
    "$1",
    r#""$@""#,
    "$",
    "./a\\",
    "'./a",
    "\"./a",
];

/// Commands the reader does not model, or operators around a command.
const COMMANDS: &[&str] = &[
    "eval ./x",
    "trap ./x EXIT",
    "alias a=./x",
    "./x | xargs ./y",
    "find . -exec ./x ;",
    "find . -okdir ./x ;",
    ". ./x arg",
    "source",
    "hash -p ./x ls",
    "unset PATH",
    "pushd sub",
    "popd",
    "declare -x PATH=./b",
    "typeset a",
    "let a=1",
    "mapfile -C ./x a",
    "enable -f ./x.so b",
    "builtin ./x",
    "shopt -s extglob",
    "exec -a n ./x",
    "command -p ./x",
    "env -i ./x",
    "env -u A ./x",
    "nice -n 1 ./x",
    "nohup -x ./y",
    "timeout -s 9 1 ./x",
    "timeout soon ./x",
    "time -p ./x",
    "export -n A",
    "cd sub",
    "cd",
    "cd -",
    "cd ..",
    "sh",
    "sh -e ./x",
    "bash -c",
    "zsh -c ./x",
    "python3 -m x",
    "python3 -c x",
    "python3",
    "node -e x",
    "perl -e x",
    "ruby -e x",
    "awk 1 x",
    "sed p x",
    "make",
    "npx x",
    "npm test",
    "git -C x status",
    "git --exec-path=./x status",
    "git --config-env=a.b=C status",
    "cc -I./x y",
    "cc -o./x y",
    "PATH=: ./x",
    "PATH=./b: ./x",
    "./x &",
    "./x |& ./y",
    "./x &>./y",
    "./x <>./y",
    "./x >|./y",
    "./x >&./y",
    "./x <<EOF",
    "./x <<<y",
    "./x <(./y)",
    "./x >(./y)",
    "a=(./x)",
    "((1))",
    "case x in x) ./y;; esac",
    "for a in x; do ./y; done",
    "select a in x; do ./y; done",
    "function f { ./x; }",
    "coproc ./x",
    "[[ -f ./x ]]",
    "./x(y)",
];

/// Where a word goes in a line.
const WORD_PLACES: &[&str] = &["{}", "./ok {}", "./ok --opt {}", "./ok; {}", "./ok && {}"];

/// Where a command goes in a line.
const COMMAND_PLACES: &[&str] = &[
    "{}",
    "./ok; {}",
    "./ok && {}",
    "./ok || {}",
    "./ok | {}",
    "( {} )",
    "{ {}; }",
    "if ./ok; then {}; fi",
    "while ./ok; do {}; done",
    "exec {}",
    "command {}",
    "env {}",
    "nohup {}",
    "timeout 5 {}",
    "A=./a {}",
    "{}\n./ok",
];

#[test]
fn every_form_the_reader_does_not_model_is_unresolved() {
    let cx = Context {
        root: Path::new("/w/p"),
        home: Path::new("/h"),
        data: &[],
        script_dir: None,
        program_is_named: true,
        depth: 0,
    };
    let lines = WORDS
        .iter()
        .flat_map(|word| {
            WORD_PLACES
                .iter()
                .map(move |place| place.replace("{}", word))
        })
        .chain(COMMANDS.iter().flat_map(|command| {
            let nested = (!command.contains('\''))
                .then(|| format!("sh -c '{command}'"))
                .into_iter();
            COMMAND_PLACES
                .iter()
                .map(move |place| place.replacen("{}", command, 1))
                .chain(nested)
        }));
    let mut read = 0;
    let mut missed = Vec::new();
    for line in lines {
        read += 1;
        if named(&line, &cx).unresolved.is_none() {
            missed.push(line);
        }
    }
    assert!(read > 1000, "{read} lines");
    assert!(missed.is_empty(), "resolved: {missed:#?}");
}
