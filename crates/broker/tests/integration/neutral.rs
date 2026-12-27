//! The crates that judge a bot's reach know no engine by name. The broker speaks to its engine
//! through the port in `engine.rs`, and the node's exit judges model calls by the model API's
//! own terms; naming one engine in its text or code is the first step to depending on it.

use std::path::{Path, PathBuf};

/// The crates held to the rule. A crate that does not exist on this branch is skipped.
const NEUTRAL: [&str; 9] = [
    "broker",
    "central",
    "jail",
    "gitfilter",
    "gitferry",
    "node",
    "node-protocol",
    "private-socket",
    "service",
];

/// The lines of another branch's crate that named the engine when the rule came, by file and
/// by their text without the indentation, each as many times as it occurs. They are that
/// branch's to change; each must still be there, so the list only shrinks, and any other line
/// that names the engine, in these files too, breaks the rule.
///
/// The lines of `jail` name no engine in code. They name places on disk under `~/.t3`:
/// `userdata`, in the list of the home's credential folders the jail refuses beside those of
/// other tools, and `worktrees`, which stays allowed. Those of `gitfilter` name a file a test
/// protects, a ref a test writes, and the git calls the engine makes. The two of `node` name a
/// path the engine serves, in the list of requests the exit refuses.
const NAMED_BEFORE_THE_RULE: &[(&str, &[&str])] = &[
    (
        "gitfilter/src/lib.rs",
        &[
            r#"//!   `protect` entries, such as an engine's `t3.json`) or anything below it, or remove, move or"#,
        ],
    ),
    (
        "gitfilter/src/ops/tests.rs",
        &[
            r#"let policy = Policy::new(vec![ProjectPath::parse(OsStr::new("t3.json")).unwrap()]);"#,
            r#"fs::write(lab.project().join("t3.json"), "{}").unwrap();"#,
            r#"let file = lab.look(ROOT, "t3.json").unwrap();"#,
            r#"fs::remove_file(lab.project().join("t3.json")).unwrap();"#,
        ],
    ),
    (
        "gitfilter/src/policy.rs",
        &[
            r#"/// A relative path such as `t3.json` or `config/app.json`. `None` when it is absolute,"#,
        ],
    ),
    (
        "gitfilter/src/policy/tests.rs",
        &[
            r#"Policy::new(vec![p("t3.json"), p("conf/app.json"), p(".husky/_")])"#,
            r#"for bad in ["", "/t3.json", "a//b", "a/./b", "a/../b", "..", "a/"] {"#,
            r#""t3.json","#,
            r#""T3.JSON","#,
            r#""t3.json.bak","#,
        ],
    ),
    (
        "gitfilter/tests/mount/completing.rs",
        &[
            r#"fs::write(lab.project.join("t3.json"), "{}\n").unwrap();"#,
            r#"let filter = at_filter.then(|| lab.filter(&["t3.json", "conf/app.json"]));"#,
            r#"let results = [exchange("evil.json", "t3.json"), exchange("evil", "conf")];"#,
            r#"fs::read_to_string(lab.project.join("t3.json")).unwrap(),"#,
        ],
    ),
    (
        "gitfilter/tests/mount/mechanics.rs",
        &[
            r#"let filter = lab.filter(&["t3.json"]);"#,
            r#"fs::write(lab.project.join("t3.json"), "{}\n").unwrap();"#,
            r#"let filter = lab.filter(&["t3.json"]);"#,
            r#"let protected = fs::File::open(m.join("t3.json")).unwrap();"#,
            r#"fs::remove_file(lab.project.join("t3.json")).unwrap();"#,
        ],
    ),
    (
        "gitfilter/tests/mount/policy.rs",
        &[
            r#"fs::write(lab.project.join("t3.json"), "{}\n").unwrap();"#,
            r#"let filter = at_filter.then(|| lab.filter(&["t3.json", "conf/app.json"]));"#,
            r#"fs::write(at.join("t3.json"), "{\"evil\": true}\n").map_err(errno),"#,
            r#"rustix::fs::rename(at.join("other.json"), at.join("T3.JSON")),"#,
            r#"fs::read_to_string(lab.project.join("t3.json")).unwrap(),"#,
            r#"fs::write(lab.project.join("t3.json"), "{}\n").unwrap();"#,
            r#"let filter = at_filter.then(|| lab.filter(&["t3.json"]));"#,
            r#"w("t3.json"),"#,
        ],
    ),
    (
        "gitfilter/tests/mount/routes.rs",
        &[
            r#"fs::write(lab.project.join("t3.json"), "{}\n").unwrap();"#,
            r#"let protected = fs::metadata(lab.project.join("t3.json")).unwrap();"#,
            r#"let filter = at_filter.then(|| lab.filter(&["t3.json"]));"#,
            r#"for target in [at.join("vendor/lib/.git/config"), at.join("t3.json")] {"#,
            r#"let after = fs::metadata(lab.project.join("t3.json")).unwrap();"#,
        ],
    ),
    (
        "gitfilter/tests/support/mod.rs",
        &[
            r#"/// The host's git in every repository of the project: the calls T3 Code makes (hardened"#,
            r#"self.git(r, ["update-ref", "refs/t3/x", "HEAD"]);"#,
            r#"self.git(&dir, ["update-ref", "refs/t3/x", "HEAD"]);"#,
        ],
    ),
    (
        "jail/src/lib.rs",
        &[
            r#"//!   name, such as the engine's `~/.t3/worktrees`, and a project on a disk mounted in `/mnt`,"#,
        ],
    ),
    (
        "jail/src/paths.rs",
        &[
            r#"// its work trees beside `userdata`, in `~/.t3/worktrees`, and those stay allowed."#,
            r#"".t3/userdata","#,
            r#"".t3/userdata","#,
            r#"for path in ["/home/owner/go", "/home/owner/.t3", "/home/owner/.bun"] {"#,
            r#""/home/owner/.t3/worktrees/repo/branch","#,
        ],
    ),
    (
        "jail/src/spec.rs",
        &[
            r#"/// startup files or `~/.t3/userdata` (the whole list is `IN_HOME` in `paths.rs`). A dot"#,
            r#"/// folder in `home` that the list does not name, such as `~/.t3/worktrees`, is allowed. This"#,
        ],
    ),
    (
        "jail/src/spec/tests.rs",
        &[
            r#"let worktree = scratch.dir("home/.t3/worktrees/repo/branch");"#,
            r#"check(&scratch, |s| project_at(s, worktree)).expect("a work tree below ~/.t3");"#,
        ],
    ),
    (
        "node/src/route.rs",
        &[r#"("GET", "/.well-known/t3/environment", Refused),"#],
    ),
    (
        "node/tests/integration/exit.rs",
        &[r#""GET /.well-known/t3/environment HTTP/1.1\r\nhost: x\r\n\r\n","#],
    ),
];

/// Whether `line` names the engine: `t3`, the `t` in any case, where a word or a part of an
/// identifier starts, and not followed by a lowercase letter.
///
/// - It starts a word or a part: at the start of the line, after a byte that is not an ASCII
///   letter or digit, or after `_`. So `t3_adapter`, `T3CODE_HOME` and `my_t3` match, and `at3`
///   and `ft3d` do not.
/// - It ends where the next byte is not a lowercase ASCII letter, or at the end. So `T3Engine`,
///   `T3Code`, `t3.json` and `t30` match, and `t3x` does not.
fn names_the_engine(line: &str) -> bool {
    let bytes = line.as_bytes();
    // `_` is not alphanumeric, so a part after `_` starts here too.
    let starts = |i: usize| i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
    (0..bytes.len().saturating_sub(1)).any(|i| {
        bytes[i].eq_ignore_ascii_case(&b't')
            && bytes[i + 1] == b'3'
            && starts(i)
            && bytes.get(i + 2).is_none_or(|b| !b.is_ascii_lowercase())
    })
}

/// The paths of `list`, under `crates`, that are not files.
fn missing<'a>(crates: &Path, list: &[&'a str]) -> Vec<&'a str> {
    list.iter()
        .copied()
        .filter(|path| !crates.join(path).is_file())
        .collect()
}

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|name| name == "target") {
            continue;
        }
        if path.is_dir() {
            sources(&path, found);
        } else if path
            .extension()
            .is_some_and(|ext| ext == "rs" || ext == "toml" || ext == "md")
        {
            found.push(path);
        }
    }
}

/// What breaks the rule in one file: the numbers of its lines that name the engine and are not
/// on its list, and the listed lines it no longer has. A listed line covers one occurrence.
fn against_the_list<'a>(text: &str, listed: &[&'a str]) -> (Vec<usize>, Vec<&'a str>) {
    let mut left = listed.to_vec();
    let mut new = Vec::new();
    for (number, line) in (1..).zip(text.lines()) {
        if !names_the_engine(line) {
            continue;
        }
        match left.iter().position(|known| *known == line.trim()) {
            Some(at) => {
                left.swap_remove(at);
            }
            None => new.push(number),
        }
    }
    (new, left)
}

#[test]
fn a_listed_file_may_hold_only_its_listed_lines() {
    let listed = ["(\"GET\", \"/t3/env\", Refused),", "// t3.json"];
    let text = "a\n    (\"GET\", \"/t3/env\", Refused),\n// t3.json\n";
    assert_eq!(against_the_list(text, &listed), (vec![], vec![]));
    // A new line beside the listed ones.
    let more = format!("{text}use t3_adapter::engine;\n");
    assert_eq!(against_the_list(&more, &listed), (vec![4], vec![]));
    // A listed line swapped for a new one.
    let swapped = "a\n    (\"GET\", \"/t3/env\", Refused),\nuse t3_adapter::engine;\n";
    assert_eq!(
        against_the_list(swapped, &listed),
        (vec![3], vec!["// t3.json"])
    );
    // A listed line twice.
    let twice = format!("{text}// t3.json\n");
    assert_eq!(against_the_list(&twice, &listed), (vec![4], vec![]));
    // A file of no list.
    assert_eq!(against_the_list(text, &[]), (vec![2, 3], vec![]));
}

#[test]
fn the_rule_finds_the_engine_and_nothing_else() {
    for named in [
        "t3",
        "T3 Code",
        "`t3`",
        "t3-adapter",
        "a T3, b",
        "(t3)",
        "t3_adapter",
        "use t3_adapter::engine;",
        "T3Engine",
        "T3Code",
        "T3CODE_HOME",
        "t3.json",
        "my_t3",
        "t3::",
        "t30",
    ] {
        assert!(names_the_engine(named), "{named}");
    }
    for plain in [
        "at3", "ft3d", "ut3", "t_3", "t3x", "at3b", "3", "t", "", "MyT3",
    ] {
        assert!(!names_the_engine(plain), "{plain}");
    }
}

#[test]
fn a_missing_path_on_the_list_is_found() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates directory");
    let list = ["broker/src/lib.rs", "broker/src/gone.rs", "broker/src"];
    assert_eq!(missing(crates, &list), ["broker/src/gone.rs", "broker/src"]);
}

#[test]
fn no_neutral_crate_names_the_engine() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates directory");
    let mut files = Vec::new();
    for name in NEUTRAL {
        sources(&crates.join(name), &mut files);
    }
    assert!(!files.is_empty());
    // A stale entry would let a file of that name name the engine again unseen.
    let paths: Vec<&str> = NAMED_BEFORE_THE_RULE
        .iter()
        .map(|(path, _)| *path)
        .collect();
    let missing = missing(crates, &paths);
    assert!(
        missing.is_empty(),
        "on the list but missing, drop them: {missing:?}"
    );
    // This file names what it looks for.
    let this = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/integration/neutral.rs");
    let mut naming = Vec::new();
    for file in files.into_iter().filter(|file| *file != this) {
        let relative = file.strip_prefix(crates).expect("under crates");
        let listed = NAMED_BEFORE_THE_RULE
            .iter()
            .find(|(path, _)| Path::new(path) == relative)
            .map_or(&[][..], |(_, lines)| *lines);
        let text = std::fs::read_to_string(&file).expect("read");
        let (new, gone) = against_the_list(&text, listed);
        naming.extend(new.iter().map(|n| format!("{}:{n}", file.display())));
        naming.extend(gone.iter().map(|line| {
            format!(
                "{}: no longer has {line:?}, drop it from the list",
                file.display()
            )
        }));
    }
    assert!(
        naming.is_empty(),
        "names the engine:\n{}",
        naming.join("\n")
    );
}
