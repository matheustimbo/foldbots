#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use super::{Context, Found, Named, Role, named};

const ROOT: &str = "/w/p";
const HOME: &str = "/h";

fn cx<'a>(data: &'a [&'a str], script_dir: Option<&'a Path>) -> Context<'a> {
    Context {
        root: Path::new(ROOT),
        home: Path::new(HOME),
        data,
        script_dir,
        program_is_named: true,
    }
}

fn found(line: &str) -> Found {
    named(line, &cx(&[], None))
}

/// The paths a line names, which must leave nothing unresolved.
fn paths(line: &str) -> Vec<String> {
    let found = found(line);
    assert_eq!(found.unresolved, None, "{line}");
    found
        .named
        .iter()
        .map(|n| {
            assert_eq!(n.role, Role::Plain, "{line}");
            n.path.display().to_string()
        })
        .collect()
}

fn at(rel: &str) -> String {
    format!("{ROOT}/{rel}")
}

#[test]
fn words_split_as_the_shell_splits_them() {
    assert_eq!(
        paths(r#"'./a b' "./c d" ./e\ f"#),
        [at("./a b"), at("./c d"), at("./e f")]
    );
    assert_eq!(paths(r#""./a\"b" "./a\x""#), [at("./a\"b"), at("./a\\x")]);
    assert_eq!(paths("./a\\\nb"), [at("./ab")], "a line continuation");
    assert_eq!(paths("./x'y'\"z\""), [at("./xyz")], "quotes inside a word");
    assert_eq!(
        paths("''"),
        Vec::<String>::new(),
        "an empty word names nothing"
    );
}

#[test]
fn operators_end_words_and_redirections_name_files() {
    assert_eq!(
        paths("./a;./b|./c&&./d||./e&\n./f"),
        [
            at("./a"),
            at("./b"),
            at("./c"),
            at("./d"),
            at("./e"),
            at("./f")
        ]
    );
    assert_eq!(
        paths("./run 2>&1 >out.log <in 2>err"),
        [at("./run"), at("out.log"), at("in"), at("err")],
        "a descriptor's number is no file"
    );
    assert_eq!(paths("./a # ./b"), [at("./a")], "a comment");
    assert_eq!(paths("./a#b"), [at("./a#b")], "# inside a word");
}

#[test]
fn the_project_root_spelled_by_the_shell_maps_to_the_root() {
    assert_eq!(
        paths(
            r#"$PWD/x ${PWD}/y "$(pwd)/z" "$(git rev-parse --show-toplevel)/w" $GIT_WORK_TREE/v ./${GIT_PREFIX}u ./"$GIT_PREFIX"t"#
        ),
        [
            "/w/p/x".to_owned(),
            "/w/p/y".into(),
            "/w/p/z".into(),
            "/w/p/w".into(),
            "/w/p/v".into(),
            at("./u"),
            at("./t"),
        ]
    );
}

#[test]
fn a_tilde_expands_as_the_shell_expands_it() {
    assert_eq!(
        paths("~/t ~ a/~/b $HOME/h ${HOME}"),
        [
            "/h/t".to_owned(),
            "/h".into(),
            at("a/~/b"),
            "/h/h".into(),
            "/h".into()
        ]
    );
    assert_eq!(
        paths("~root/t"),
        ["/root/t"],
        "a user's home, as the system names it"
    );
    let unknown = found("~nosuch-lab-user/t");
    assert!(unknown.unresolved.is_some(), "{unknown:?}");
}

#[test]
fn any_other_expansion_leaves_the_line_unresolved() {
    for line in [
        "$OTHER/x",
        "${X:-y}",
        "`cmd`",
        "\"`cmd`\"",
        "$(other)",
        "$((1+1))",
        "./a $1",
        "./a \"$@\"",
        "./a $0",
        "echo $PATH",
        "./*.sh",
        "./a?",
        "./[ab]",
        "cat <<EOF",
        "sh -c 'x'",
        "bash -ec x",
        "eval ./x",
        "git -c core.pager=./x log",
        "'a",
        "\"a",
        "cd",
        "./a \\",
    ] {
        let found = found(line);
        assert!(found.unresolved.is_some(), "{line}: {found:?}");
    }
}

#[test]
fn what_comes_before_an_unresolved_word_is_still_found() {
    let found = found("./a $X ./b");
    assert!(found.unresolved.is_some());
    let named: Vec<String> = found
        .named
        .iter()
        .map(|n| n.path.display().to_string())
        .collect();
    assert_eq!(named, [at("./a"), at("./b")]);
}

#[test]
fn a_difftool_variable_is_data() {
    let data = ["LOCAL", "REMOTE"];
    let found = named("meld \"$LOCAL\" $REMOTE", &cx(&data, None));
    assert_eq!(found.unresolved, None);
    assert_eq!(
        found.named,
        [Named {
            path: PathBuf::from(at("meld")),
            role: Role::Plain
        }]
    );
    assert!(
        named("meld $LOCAL/x", &cx(&data, None))
            .unresolved
            .is_some()
    );
    assert!(
        found_line_unresolved("meld $LOCAL"),
        "data only where the key says so"
    );
}

fn found_line_unresolved(line: &str) -> bool {
    found(line).unresolved.is_some()
}

#[test]
fn an_assignment_names_each_folder_of_its_list() {
    assert_eq!(paths("PATH=./bin:$PATH tool"), [at("./bin"), at("tool")]);
    assert_eq!(
        paths("export PATH=\"node_modules/.bin:$PATH\""),
        [at("node_modules/.bin")]
    );
    assert_eq!(
        paths("A=~/x:~/y ./run"),
        ["/h/x".to_owned(), "/h/y".into(), at("./run")]
    );
    assert!(found_line_unresolved("PATH=$OTHER:./bin tool"));
}

#[test]
fn options_placeholders_urls_reserved_words_and_builtins_name_nothing() {
    assert_eq!(
        paths(
            "./lint --fix -x --config=tools/c.json --url=https://e.example/x %f https://e.example/y key=v/w"
        ),
        [at("./lint"), at("tools/c.json"), at("key=v/w"), at("v/w")]
    );
    assert_eq!(
        paths("if [ -f ./x ]; then ./y; else echo no; fi; while true; do ./z; done"),
        [at("./y"), at("./z")]
    );
    assert_eq!(
        paths("f() { ./a; }; f"),
        [at("f"), at("./a"), at("f")],
        "a function's name is protected like any bare word"
    );
}

#[test]
fn what_a_builtin_prints_is_no_file_but_where_it_writes_is() {
    assert_eq!(
        paths("echo \"a/b c\" >./log; printf '%s' x/y 2>./err; exit 1"),
        [at("./log"), at("./err")]
    );
}

#[test]
fn a_nested_substitution_leaves_its_word_unresolved_and_the_rest_read() {
    let found =
        found("s=$(dirname \"$(dirname \"$0\")\")/x\nexport PATH=\"node_modules/.bin:$PATH\"");
    assert!(found.unresolved.is_some());
    let named: Vec<String> = found
        .named
        .iter()
        .map(|n| n.path.display().to_string())
        .collect();
    assert_eq!(named, [at("node_modules/.bin")]);
}

#[test]
fn a_credential_helpers_name_is_no_file() {
    let mut cx = cx(&[], None);
    cx.program_is_named = false;
    let found = named("store --file=./creds", &cx);
    assert_eq!(found.unresolved, None);
    assert_eq!(
        found.named,
        [Named {
            path: PathBuf::from(at("./creds")),
            role: Role::Plain
        }]
    );
}

#[test]
fn a_cd_and_a_sourced_file_are_named_as_such() {
    let found = found("cd \"$PWD\" && . ./env.sh && source lib.sh && ./run");
    assert_eq!(found.unresolved, None);
    assert_eq!(
        found.named,
        [
            Named {
                path: PathBuf::from(ROOT),
                role: Role::Cd
            },
            Named {
                path: PathBuf::from(at("./env.sh")),
                role: Role::Sourced
            },
            Named {
                path: PathBuf::from(at("lib.sh")),
                role: Role::Sourced
            },
            Named {
                path: PathBuf::from(at("./run")),
                role: Role::Plain
            },
        ]
    );
    let dir = Path::new("/w/p/.husky/_");
    let stub = named(". \"$(dirname \"$0\")/h\"", &cx(&[], Some(dir)));
    assert_eq!(stub.unresolved, None);
    assert_eq!(
        stub.named,
        [Named {
            path: PathBuf::from("/w/p/.husky/_/h"),
            role: Role::Sourced
        }]
    );
    assert!(
        found_line_unresolved(". \"$(dirname \"$0\")/h\""),
        "$0 only in a hook file"
    );
}
