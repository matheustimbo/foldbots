//! The crates that judge a bot's reach know no engine by name. The broker speaks to its engine
//! through the port in `engine.rs`; naming one engine in its text or code is the first step to
//! depending on it.

use std::path::{Path, PathBuf};

/// The crates held to the rule. A crate that does not exist on this branch is skipped.
const NEUTRAL: [&str; 3] = ["broker", "jail", "gitfilter"];

/// Files of another branch's crate that named the engine when the rule came. They are that
/// branch's to change; each must still name it, so the list only shrinks.
const NAMED_BEFORE_THE_RULE: [&str; 9] = [
    "gitfilter/src/lib.rs",
    "gitfilter/src/ops/tests.rs",
    "gitfilter/src/policy.rs",
    "gitfilter/src/policy/tests.rs",
    "gitfilter/tests/mount/completing.rs",
    "gitfilter/tests/mount/mechanics.rs",
    "gitfilter/tests/mount/policy.rs",
    "gitfilter/tests/mount/routes.rs",
    "gitfilter/tests/support/mod.rs",
];

/// Whether `line` holds `t3` as a word, in any case: `T3 Code`, `t3-adapter` and `` `t3` `` do,
/// `ut3` and `t30` do not.
fn names_the_engine(line: &str) -> bool {
    let bytes = line.as_bytes();
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    (0..bytes.len().saturating_sub(1)).any(|i| {
        bytes[i].eq_ignore_ascii_case(&b't')
            && bytes[i + 1] == b'3'
            && (i == 0 || !word(bytes[i - 1]))
            && bytes.get(i + 2).is_none_or(|b| !word(*b))
    })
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
fn the_word_test_finds_the_engine_and_nothing_else() {
    for named in ["T3 Code", "t3", "`t3`", "t3-adapter", "a T3, b", "(t3)"] {
        assert!(names_the_engine(named), "{named}");
    }
    for plain in ["ut3", "t30", "t_3", "t3x", "at3b", "3", "t"] {
        assert!(!names_the_engine(plain), "{plain}");
    }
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
