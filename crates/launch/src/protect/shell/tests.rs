#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::path::Path;

use super::{Context, Found, Role, named};

const ROOT: &str = "/w/p";
const HOME: &str = "/h";

fn cx<'a>(data: &'a [&'a str], script_dir: Option<&'a Path>) -> Context<'a> {
    Context {
        root: Path::new(ROOT),
        home: Path::new(HOME),
        data,
        script_dir,
        program_is_named: true,
        depth: 0,
    }
}

fn found(line: &str) -> Found {
    named(line, &cx(&[], None))
}

fn set(found: &Found, role: Role) -> BTreeSet<String> {
    found
        .named
        .iter()
        .filter(|n| n.role == role)
        .map(|n| n.path.display().to_string())
        .collect()
}

/// The paths a line may name, whatever their role.
fn paths(line: &str) -> BTreeSet<String> {
    found(line)
        .named
        .iter()
        .map(|n| n.path.display().to_string())
        .collect()
}

fn at(rels: &[&str]) -> BTreeSet<String> {
    rels.iter()
        .map(|rel| match rel.starts_with('/') {
            true => (*rel).to_owned(),
            false => format!("{ROOT}/{rel}"),
        })
        .collect()
}

#[test]
fn words_split_as_the_shell_splits_them() {
    assert_eq!(
        paths(r#"'./a b' "./c d" ./e\ f"#),
        at(&[
            "./a b", "./c d", "./e f", "./a", "b", "./c", "d", "./e", "f"
        ]),
        "a quoted or escaped word with a blank is also read as a line"
    );
    assert_eq!(paths(r#""./a\"b" "./a\x""#), at(&["./a\"b", "./a\\x"]));
    assert_eq!(paths("./a\\\nb"), at(&["./ab"]), "a line continuation");
    assert_eq!(paths("./x'y'\"z\""), at(&["./xyz"]), "quotes inside a word");
    assert!(paths("''").is_empty(), "an empty word names nothing");
}

#[test]
fn operators_end_words_and_redirections_name_files() {
    assert_eq!(
        paths("./a;./b|./c&&./d||./e\n./f"),
        at(&["./a", "./b", "./c", "./d", "./e", "./f"])
    );
    assert_eq!(
        paths("./run 2>&1 >out.log <in 2>err"),
        at(&["out.log", "in", "err", "./run", "1"]),
        "a descriptor's number is protected too, as a word"
    );
    assert_eq!(paths("./a # ./b"), at(&["./a"]), "a comment");
    assert_eq!(paths("./a#b"), at(&["./a#b"]), "# inside a word");
}

#[test]
fn the_project_root_spelled_by_the_shell_maps_to_the_root() {
    assert_eq!(
        paths(
            r#"$PWD/x ${PWD}/y "$(pwd)/z" "$(git rev-parse --show-toplevel)/w" $GIT_WORK_TREE/v ./${GIT_PREFIX}u ./"$GIT_PREFIX"t"#
        ),
        at(&["x", "y", "z", "w", "v", "./u", "./t"])
    );
}

#[test]
fn a_tilde_expands_as_the_shell_expands_it() {
    assert_eq!(
        paths("~/t ~ a/~/b $HOME/h ${HOME}"),
        at(&["/h/t", "/h", "a/~/b", "/h/h"])
    );
    assert_eq!(paths("~root/t"), at(&["/root/t"]));
}

/// A form the lexer does not model ends the reading there; what came before is still found,
/// and a word whose value is unknown is skipped.
#[test]
fn the_reading_stops_at_a_form_it_does_not_model() {
    for (line, before) in [
        ("./a `cmd` ./b", vec!["./a"]),
        ("./a $'\\x2e/tool' ./b", vec!["./a"]),
        ("./a ./*.sh ./b", vec!["./a"]),
        ("./a ./to{ol,} ./b", vec!["./a"]),
        ("./a $((1)) ./b", vec!["./a"]),
        ("./a <<EOF\n./b", vec!["./a"]),
        ("./a ~nosuch-lab-user/x ./b", vec!["./a"]),
    ] {
        assert_eq!(paths(line), at(&before), "{line}");
    }
    assert_eq!(paths("./a $X ./b"), at(&["./a", "./b"]));
    assert_eq!(paths("./a \"$@\" ./b"), at(&["./a", "./b"]));
}

#[test]
fn a_difftool_variable_is_data() {
    let data = ["LOCAL", "REMOTE"];
    let found = named("meld \"$LOCAL\" $REMOTE", &cx(&data, None));
    assert_eq!(set(&found, Role::Plain), at(&["meld"]));
}

#[test]
fn an_assignment_names_its_value_and_each_part() {
    assert_eq!(paths("PATH=./bin:$PATH tool"), at(&["./bin", "tool"]));
    assert_eq!(
        paths("export PATH=\"node_modules/.bin:$PATH\""),
        at(&["export", "node_modules/.bin"])
    );
    assert_eq!(
        paths("A=~/x:~/y ./run"),
        at(&["A=/h/x:/h/y", "/h/x:/h/y", "/h/x", "/h/y", "./run"])
    );
    assert_eq!(
        paths("env 'PATH=./bin:/usr/bin' evil"),
        at(&[
            "env",
            "PATH=./bin:/usr/bin",
            "./bin:/usr/bin",
            "./bin",
            "/usr/bin",
            "evil"
        ])
    );
    assert!(paths("PATH+=:./bin evil").contains(&at(&["./bin"]).pop_first().unwrap()));
}

#[test]
fn options_placeholders_and_urls_are_protected_too() {
    assert_eq!(
        paths("./lint --fix -x --config=tools/c.json %f https://e.example/y key=v/w"),
        at(&[
            "./lint",
            "tools/c.json",
            "%f",
            "https://e.example/y",
            "key=v/w",
            "v/w"
        ])
    );
    assert_eq!(
        paths("make -fbuild/Makefile; awk -f./evil.awk; node -r./x"),
        at(&[
            "make",
            "GNUmakefile",
            "makefile",
            "Makefile",
            "build/Makefile",
            "awk",
            "./evil.awk",
            "node",
            "./x"
        ])
    );
    assert_eq!(
        paths("if [ -f ./x ]; then ./y; fi"),
        at(&["[", "./x", "]", "./y"])
    );
}

/// The reviewers' lines that carry another line in a quoted word.
#[test]
fn a_line_inside_a_quoted_word_is_read() {
    for (line, inner) in [
        ("flock x sh -c './evil arg'", "./evil"),
        ("git rebase -x './evil arg'", "./evil"),
        ("env 0=1 sh -c './evil arg'", "./evil"),
        ("setsid sh -c './evil arg'", "./evil"),
        ("exec sh -c 'cd sub && ./evil x'", "sub"),
    ] {
        assert!(
            paths(line).contains(&at(&[inner]).pop_first().unwrap()),
            "{line}"
        );
    }
}

#[test]
fn a_git_c_anywhere_in_a_git_line_is_a_setting() {
    let found = found("git -C sub -c core.fsmonitor=./fsm status -c x");
    let nested: Vec<(&str, Option<&str>)> = found
        .nested
        .iter()
        .map(|n| (n.key.as_str(), n.value.as_deref()))
        .collect();
    assert_eq!(nested, [("core.fsmonitor", Some("./fsm")), ("x", None)]);
    let by_path = self::found("/usr/bin/git -c core.pager=./p log");
    assert_eq!(by_path.nested.len(), 1, "git named by its path");
}

#[test]
fn a_credential_helpers_name_is_no_file() {
    let mut cx = cx(&[], None);
    cx.program_is_named = false;
    let found = named("store --file=./creds", &cx);
    assert_eq!(set(&found, Role::Plain), at(&["./creds"]));
}

#[test]
fn a_sourced_file_is_marked_and_a_hooks_folder_is_known() {
    let found = found("cd \"$PWD\" && . ./env.sh && source lib.sh && ./run");
    assert_eq!(set(&found, Role::Sourced), at(&["./env.sh", "lib.sh"]));
    let dir = Path::new("/w/p/.husky/_");
    let stub = named(". \"$(dirname \"$0\")/h\"", &cx(&[], Some(dir)));
    assert_eq!(set(&stub, Role::Sourced), at(&[".husky/_/h"]));
    assert!(
        set(&found_in_no_hook(), Role::Sourced).is_empty(),
        "$0 only in a hook file"
    );
}

fn found_in_no_hook() -> Found {
    found(". \"$(dirname \"$0\")/h\"")
}
