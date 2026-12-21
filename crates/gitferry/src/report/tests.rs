use super::*;

fn change(new_mode: &str, path: &str) -> Vec<u8> {
    let zero = "0".repeat(40);
    let mut bytes = format!(":100644 {new_mode} {zero} {zero} M\0").into_bytes();
    bytes.extend_from_slice(path.as_bytes());
    bytes.push(0);
    bytes
}

fn report(protected: &[&str], changes: &[(&str, &str)], chunk: usize) -> Vec<String> {
    let protected: Vec<String> = protected.iter().map(|p| (*p).to_owned()).collect();
    let mut matcher = Matcher::new(&protected).expect("protected");
    let stream: Vec<u8> = changes.iter().flat_map(|(m, p)| change(m, p)).collect();
    for piece in stream.chunks(chunk) {
        matcher.feed(piece);
    }
    assert!(!matcher.broken);
    matcher.into_report()
}

#[test]
fn the_callers_paths_and_those_git_reads_as_configuration_are_reported() {
    let changes = [
        ("100644", ".husky/pre-commit"),
        ("100644", ".HUSKY/x"),
        ("100644", ".huskyrc"),
        ("100644", "src/a"),
        ("100644", "deep/dir/.GitAttributes"),
        ("100644", "x/.gitmodules. "),
        ("100644", ".lfsconfig"),
        ("100644", "not.gitattributes"),
        ("120000", "src/link"),
        ("160000", "vendor/lib"),
        ("100644", "tool.json"),
    ];
    let expected = [
        ".HUSKY/x",
        ".husky/pre-commit",
        ".lfsconfig",
        "deep/dir/.GitAttributes",
        "src/link",
        "tool.json",
        "vendor/lib",
        "x/.gitmodules. ",
    ];
    for chunk in [1, 7, 4096] {
        assert_eq!(
            report(&[".husky", "tool.json/"], &changes, chunk),
            expected,
            "{chunk}"
        );
    }
    assert_eq!(
        report(&[], &[("100644", "src/a"), ("100755", "b")], 3),
        Vec::<String>::new()
    );
}

#[test]
fn a_long_path_is_matched_by_its_start_and_its_end_and_many_matches_end_in_a_mark() {
    let deep = format!("{}/.gitattributes", "d/".repeat(20_000));
    let below = format!(".husky/{}", "x".repeat(40_000));
    for chunk in [100, 4096] {
        let shown = report(&[".husky"], &[("100644", &deep), ("100644", &below)], chunk);
        assert_eq!(shown.len(), 2, "{chunk}");
        assert!(shown[0].starts_with(".husky/x"));
        assert!(shown[1].starts_with("d/d/") && shown[1].contains('\u{2026}'));
    }
    let long_name = format!("{}.gitattributes", "x".repeat(5000));
    assert!(report(&[], &[("100644", &long_name)], 64).is_empty());
    let many: Vec<String> = (0..KEPT + 5).map(|i| format!("{i}/.gitmodules")).collect();
    let changes: Vec<(&str, &str)> = many.iter().map(|p| ("100644", p.as_str())).collect();
    let shown = report(&[], &changes, 4096);
    assert_eq!(shown.last().map(String::as_str), Some("\u{2026}"));
}

/// A path of exactly `len` bytes: filler folders, then `last`.
fn path_of(len: usize, last: &str) -> String {
    let filler = len - last.len() - 1;
    let folders: String = (0..filler)
        .map(|i| if i % 50 == 49 { '/' } else { 'd' })
        .collect();
    format!("{folders}/{last}")
}

#[test]
fn a_name_cut_across_the_bound_on_what_is_shown_is_still_matched() {
    for last in fold::ALWAYS {
        for len in 1000..=1100 {
            let path = path_of(len, last);
            for chunk in [1, 7, 4096] {
                let shown = report(&[], &[("100644", &path)], chunk);
                assert_eq!(shown.len(), 1, "{last} at {len} bytes, chunks of {chunk}");
            }
        }
    }
    for len in 1000..=1100 {
        let protected = path_of(len, "tool.json");
        for path in [protected.clone(), format!("{protected}/inner")] {
            for chunk in [1, 4096] {
                let shown = report(&[&protected], &[("100644", &path)], chunk);
                assert_eq!(shown.len(), 1, "protected, {len} bytes, chunks of {chunk}");
            }
        }
        let beside = format!("{protected}x");
        assert!(report(&[&protected], &[("100644", &beside)], 4096).is_empty());
    }
}

#[test]
fn names_the_owners_platform_folds_are_reported() {
    for path in [
        ".git\u{200c}attributes",
        "\u{feff}.gitattributes",
        ".gitattributes\u{200d}",
        ".gitattributes::$DATA",
        ".gitattributes :x",
        "x\\.gitattributes",
        ".gitattributes\\x",
        ".lfs\u{200c}config",
        ".LFSCONFIG. .",
        ".GitModules. ",
        "src/gitatt~1",
        "GITATT~4",
        "gi7d29~1",
        "gi7d2~12",
        "gitmod~1.",
        "gi7eba~1:x",
        "lfscon~1",
        "lf0a3f~1",
        "~1234567",
        ".gitmodules/inner",
    ] {
        let shown = broker::git::reported_paths([path]);
        assert_eq!(report(&[], &[("100644", path)], 3), shown, "{path:?}");
    }
    for path in [
        "not.gitattributes",
        ".gitattributesx",
        "gitattributes",
        " .gitattributes",
        "gitatt~1x",
        "gi7d29~0",
        "gi7d29~12",
        "xi7d29~1",
        "gi7d29~123",
        "lfz~1",
    ] {
        assert!(report(&[], &[("100644", path)], 3).is_empty(), "{path:?}");
    }
    for path in [
        ".HUS\u{200c}KY/pre-commit",
        ".husky:x/pre-commit",
        ".husky\\pre-commit",
        ".husky. /pre-commit",
        "Tool.JSON",
        "tool.json::$DATA",
    ] {
        assert_eq!(
            report(&[".husky", "tool.json/"], &[("100644", path)], 2),
            broker::git::reported_paths([path]),
            "{path:?}"
        );
    }
    let folded_by_the_caller = report(&[".Hus\u{200c}ky\\"], &[("100644", ".husky/x")], 5);
    assert_eq!(folded_by_the_caller, [".husky/x"]);
    assert!(report(&[".husky"], &[("100644", ".huskyx/a")], 5).is_empty());
}

#[test]
fn output_that_is_not_gits_is_noticed() {
    let mut matcher = Matcher::new(&[]).expect("protected");
    matcher.feed(b"not a header\0path\0");
    assert!(matcher.broken);
}

#[test]
fn names_unicode_folds_to_the_reported_ones_are_reported() {
    // The reviewers' names, opened as the ASCII ones by this machine's casefold tmpfs
    // (r4/exp/casefold-names.log), and other forms Unicode's mappings make ASCII of.
    for path in [
        ".gitattribute\u{17f}",
        ".lf\u{17f}config",
        ".lfscon\u{fb01}g",
        "src/.g\u{131}tattributes",
        ".G\u{130}TATTRIBUTES",
        "\u{ff0e}gitmodules",
        ".gitmodule\u{17f}\u{301}",
        ".\u{1d58c}itattributes",
        ".gitattributes\u{a0}",
    ] {
        assert_eq!(
            report(&[], &[("100644", path)], 3),
            broker::git::reported_paths([path]),
            "{path:?}"
        );
    }
    for path in [".hus\u{212a}y/pre-commit", "\u{ff34}OOL.json"] {
        assert_eq!(
            report(&[".husky", "tool.json"], &[("100644", path)], 2),
            broker::git::reported_paths([path]),
            "{path:?}"
        );
    }
    assert!(report(&[], &[("100644", ".gitattribute\u{3b1}")], 3).is_empty());
}

#[test]
fn short_names_of_the_callers_paths_are_reported() {
    let protected = [".husky", ".githooks", "scripts/fmt.sh", "tool.json"];
    for path in [
        "HUSKY~1/pre-commit",
        "HU12AB~1/pre-commit",
        "GITHOO~1/x",
        "SCRIPT~1/fmt.sh",
        "scripts/FMT~1.SH",
        "SCRIPT~2/FM0A1B~1",
        "TOOL~1.JSO",
        "~1234567/x",
    ] {
        assert_eq!(
            report(&protected, &[("100644", path)], 3),
            [path],
            "{path:?}"
        );
    }
    for path in [
        "HUSKYX~1/pre-commit",
        "src/HUSKY~1/x",
        "SCRIPT~1/other.sh",
        "TOOL~1.TXT",
        "HUSKY~0/x",
    ] {
        assert!(
            report(&protected, &[("100644", path)], 3).is_empty(),
            "{path:?}"
        );
    }
}

#[test]
fn dot_and_empty_parts_are_skipped_and_a_part_that_may_climb_is_reported() {
    let protected = ["./.husky", ".github//workflows/"];
    for path in [
        ".husky/pre-commit",
        ".github/workflows/ci.yml",
        ".\\.husky\\pre-commit",
        "x\\..\\.husky\\pre-commit",
        ".github/\\workflows",
        ".github\\.\\workflows\\ci.yml",
        "..\\anything",
        "a/\u{ff0e}\u{ff0e}\\b",
    ] {
        assert_eq!(
            report(&protected, &[("100644", path)], 2),
            [path],
            "{path:?}"
        );
    }
    for path in ["a/./b", "src/a..b", ".github/x/workflows"] {
        assert!(
            report(&protected, &[("100644", path)], 2).is_empty(),
            "{path:?}"
        );
    }
    for climbing in ["x/../y", "..", ".husky\\..\\x"] {
        assert!(
            matches!(Matcher::new(&[climbing.to_owned()]), Err(Error::Refused(_))),
            "{climbing:?}"
        );
    }
}

#[test]
fn a_part_that_folds_to_nothing_is_matched_by_its_bytes() {
    let protected = ["\u{6587}\u{6863}", "docs/\u{200c}"];
    for path in [
        "\u{6587}\u{6863}/a",
        "\u{6587}\u{6863}",
        "./\u{6587}\u{6863}\\a",
        "docs/\u{200c}/x",
    ] {
        assert_eq!(
            report(&protected, &[("100644", path)], 2),
            broker::git::reported_paths([path]),
            "{path:?}"
        );
    }
    for path in [
        "\u{6587}\u{6863}x/a",
        "\u{6587}/a",
        "a/\u{6587}\u{6863}/b",
        "docs/x",
        "docs/\u{200d}/x",
    ] {
        assert!(
            report(&protected, &[("100644", path)], 2).is_empty(),
            "{path:?}"
        );
    }
    for bad in ["/x", "\\x", ".", "", "./"] {
        assert!(
            matches!(Matcher::new(&[bad.to_owned()]), Err(Error::Refused(_))),
            "{bad:?}"
        );
    }
}

/// A measurement, run by hand: the paths of an ordinary tree that the report takes, one path a
/// line in the file `FOLDBOTS_ORDINARY_TREE` names, with five protected paths. The evidence
/// records what it printed for git's own source tree and this repository's.
#[test]
#[ignore = "a measurement: FOLDBOTS_ORDINARY_TREE names a list of paths"]
fn the_report_on_an_ordinary_tree() {
    let Some(list) = std::env::var_os("FOLDBOTS_ORDINARY_TREE") else {
        return;
    };
    let list = std::fs::read_to_string(list).expect("list");
    let changes: Vec<(&str, &str)> = list.lines().map(|path| ("100644", path)).collect();
    let protected = [
        ".husky",
        ".githooks",
        "scripts",
        ".github/workflows",
        "tool.json",
    ];
    let shown = report(&protected, &changes, 4096);
    eprintln!(
        "{} paths, {} reported: {shown:#?}",
        changes.len(),
        shown.len()
    );
}
