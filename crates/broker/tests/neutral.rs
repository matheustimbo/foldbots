//! The crates that judge a bot's reach know no engine by name. The broker speaks to its engine
//! through the port in `engine.rs`, and the node's exit judges model calls by the model API's
//! own terms; naming one engine in its text or code is the first step to depending on it.

use std::path::{Path, PathBuf};

/// The crates held to the rule. A crate that does not exist on this branch is skipped.
const NEUTRAL: [&str; 5] = ["broker", "jail", "gitfilter", "gitferry", "node"];

/// Files of another branch's crate that named the engine when the rule came. They are that
/// branch's to change; each must still name it, so the list only shrinks.
///
/// The four of `jail` name no engine in code. They name a place on disk, `~/.t3/userdata`, in
/// the list of the home's credential folders the jail refuses, beside those of other tools. The
/// two of `node` name a path the engine serves, in the list of requests the exit refuses.
const NAMED_BEFORE_THE_RULE: [&str; 15] = [
    "gitfilter/src/lib.rs",
    "gitfilter/src/ops/tests.rs",
    "gitfilter/src/policy.rs",
    "gitfilter/src/policy/tests.rs",
    "gitfilter/tests/mount/completing.rs",
    "gitfilter/tests/mount/mechanics.rs",
    "gitfilter/tests/mount/policy.rs",
    "gitfilter/tests/mount/routes.rs",
    "gitfilter/tests/support/mod.rs",
    "jail/src/lib.rs",
    "jail/src/paths.rs",
    "jail/src/spec.rs",
    "jail/src/spec/tests.rs",
    "node/src/route.rs",
    "node/tests/exit.rs",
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
    let missing = missing(crates, &NAMED_BEFORE_THE_RULE);
    assert!(
        missing.is_empty(),
        "on the list but missing, drop them: {missing:?}"
    );
    // This file names what it looks for.
    let this = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/neutral.rs");
    let mut naming = Vec::new();
    for file in files.into_iter().filter(|file| *file != this) {
        let relative = file.strip_prefix(crates).expect("under crates");
        let known = NAMED_BEFORE_THE_RULE.contains(&relative.to_str().unwrap_or_default());
        let text = std::fs::read_to_string(&file).expect("read");
        let lines: Vec<usize> = (1..)
            .zip(text.lines())
            .filter(|(_, line)| names_the_engine(line))
            .map(|(number, _)| number)
            .collect();
        match (known, lines.is_empty()) {
            (false, false) => {
                naming.extend(lines.iter().map(|n| format!("{}:{n}", file.display())))
            }
            (true, true) => naming.push(format!(
                "{}: no longer names it, drop it from the list",
                file.display()
            )),
            _ => {}
        }
    }
    assert!(
        naming.is_empty(),
        "names the engine:\n{}",
        naming.join("\n")
    );
}
