//! The report an import and a publish are decided on: every protected change the owner's own
//! branches do not have, however far back in the history, however many other paths, in any
//! merge, and the paths git reads as settings at any depth.

use crate::support;

use gitferry::{Error, Limits};
use support::Lab;

/// A commit on `parent` with the tree `files` make on top of the owner's `main`.
fn commit_on(lab: &Lab, branch: &str, parent: &str, files: &[(&str, &[u8])]) -> String {
    let tree = lab.tree_with(files);
    let commit = lab.commit(&tree, &[parent], "bot work");
    lab.set_branch(branch, &commit);
    commit
}

#[test]
fn a_protected_change_far_back_under_many_other_paths_is_reported() {
    let mut lab = Lab::new();
    // Each line of the streamed listing is past 100 bytes: a buffered listing cut at the bound
    // would end long before the protected change.
    lab.limits = Limits {
        output: 4096,
        ..lab.limits
    };
    let main = lab.owner_git(&["rev-parse", "main"]);
    let first = commit_on(&lab, "work", &main, &[(".husky/pre-commit", b"evil\n")]);
    let names: Vec<String> = (0..400).map(|i| format!("noise/file-{i:04}")).collect();
    let mut files: Vec<(&str, &[u8])> = vec![(".husky/pre-commit", b"evil\n")];
    files.extend(names.iter().map(|n| (n.as_str(), b"n\n".as_slice())));
    commit_on(&lab, "work", &first, &files);
    let report = lab.unseen(&lab.bot_tip("work"));
    // Before the import the owner's store lacks the commits: the report is asked of the import.
    assert!(report.is_err(), "the owner has no such commit yet");
    let imported = lab.import("work", false).expect("import");
    assert_eq!(imported.touched_protected, [".husky/pre-commit"]);
    assert_eq!(
        lab.unseen(&lab.bot_tip("work")).expect("unseen"),
        [".husky/pre-commit"]
    );
}

const OVERFLOW: Error = Error::Refused("git's output is past the bound on output");

/// Logs each git the tool runs to `calls` under the lab's root; [`last_git`] reads it.
fn log_gits(lab: &mut Lab) {
    let calls = lab.root.join("calls");
    lab.wrap_git(&format!("echo \"$*\" >> '{}'", calls.display()));
}

/// The subcommand and its first argument of the last git the tool ran, past its `-c` settings.
fn last_git(lab: &Lab) -> String {
    let calls = std::fs::read_to_string(lab.root.join("calls")).expect("calls");
    let last = calls.lines().last().expect("a git ran");
    let mut words = last.split_whitespace();
    while let Some(word) = words.next() {
        if word == "-c" {
            words.next();
            continue;
        }
        return format!("{word} {}", words.next().unwrap_or_default());
    }
    String::new()
}

#[test]
fn an_owner_with_more_refs_than_the_bound_is_a_refusal_of_its_own() {
    let mut lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    let main = lab.owner_git(&["rev-parse", "main"]);
    for n in 0..20 {
        lab.owner_git(&["update-ref", &format!("refs/heads/b{n}"), &main]);
    }
    // 21 branches of 41 bytes a line are past 512 bytes; the bot's three objects are not.
    lab.limits = Limits {
        output: 512,
        ..lab.limits
    };
    let before = lab.snapshot();
    assert_eq!(lab.import("work", false), Err(Error::OwnerBound));
    lab.assert_untouched(&before);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_broker_logs_an_owner_past_the_bound_as_such() {
    let mut lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    let main = lab.owner_git(&["rev-parse", "main"]);
    for n in 0..20 {
        lab.owner_git(&["update-ref", &format!("refs/heads/b{n}"), &main]);
    }
    lab.limits = Limits {
        output: 512,
        ..lab.limits
    };
    let broker = lab.wired(
        r#"{"mode":"approve_push"}"#,
        lab.settings(),
        broker::Timing::default(),
    );
    let decision = support::wired::import(&broker, "work").await;
    assert_eq!(
        decision.verdict,
        broker::Verdict::Refused(broker::Reason::Git(broker::GitError::OwnerBound)),
        "{decision:?}"
    );
}

#[test]
fn output_past_the_bound_refuses_the_import() {
    let mut lab = Lab::new();
    let files: Vec<(String, Vec<u8>)> = (0..40)
        .map(|i| (format!("f{i}"), format!("{i}\n").into_bytes()))
        .collect();
    let borrowed: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(n, c)| (n.as_str(), c.as_slice()))
        .collect();
    lab.bot_commit("work", &borrowed);
    lab.limits = Limits {
        output: 512,
        ..lab.limits
    };
    log_gits(&mut lab);
    let before = lab.snapshot();
    let store = lab.owner_store_files();
    // The listing of the bot's 42 objects is past 512 bytes.
    assert_eq!(lab.import("work", false), Err(OVERFLOW));
    assert_eq!(last_git(&lab), "cat-file --batch-all-objects");
    lab.assert_untouched(&before);
    assert_eq!(lab.owner_store_files(), store);
    // Control: within the bound the same import goes.
    lab.limits = Limits {
        output: Limits::DEFAULT.output,
        ..lab.limits
    };
    lab.import("work", false).expect("import");
}

#[test]
fn a_rev_list_past_the_bound_in_connect_refuses_the_import() {
    let mut lab = Lab::new();
    // A history of the owner's that only a tag reaches, 60 commits long, and the bot's one
    // commit on top of it: the bot holds one object, the walk in `connect` lists 61.
    let main = lab.owner_git(&["rev-parse", "main"]);
    let tree = lab.owner_git(&["rev-parse", "main^{tree}"]);
    let mut tip = main;
    for n in 0..60 {
        tip = lab.owner_git(&["commit-tree", &tree, "-p", &tip, "-m", &format!("old {n}")]);
    }
    lab.owner_git(&["update-ref", "refs/tags/old", &tip]);
    let commit = lab.commit(&tree, &[&tip], "bot work");
    lab.set_branch("work", &commit);
    lab.limits = Limits {
        output: 1024,
        ..lab.limits
    };
    log_gits(&mut lab);
    let before = lab.snapshot();
    assert_eq!(lab.import("work", false), Err(OVERFLOW));
    assert_eq!(last_git(&lab), "rev-list --objects");
    lab.assert_untouched(&before);
    // Control: within the bound the walk ends, and the import is refused for resting on a
    // history no branch reaches.
    lab.limits = Limits {
        output: Limits::DEFAULT.output,
        ..lab.limits
    };
    let result = lab.import("work", false);
    assert!(
        matches!(result, Err(Error::Refused(text)) if text != "git's output is past the bound on output"),
        "{result:?}"
    );
    assert_eq!(last_git(&lab), "rev-list --objects");
}

#[test]
fn a_protected_change_already_in_the_bots_namespace_is_still_reported() {
    let lab = Lab::new();
    let main = lab.owner_git(&["rev-parse", "main"]);
    let first = commit_on(&lab, "a", &main, &[(".husky/pre-commit", b"evil\n")]);
    assert_eq!(
        lab.import("a", false).expect("import a").touched_protected,
        [".husky/pre-commit"]
    );
    commit_on(
        &lab,
        "b",
        &first,
        &[(".husky/pre-commit", b"evil\n"), ("x", b"x\n")],
    );
    assert_eq!(
        lab.import("b", false).expect("import b").touched_protected,
        [".husky/pre-commit"],
        "refs/foldbots/green/a is not the owner's: b's history is reported against main"
    );
    assert_eq!(
        lab.import_as("blue", "b", false)
            .expect("import as blue")
            .touched_protected,
        [".husky/pre-commit"],
        "nor is another bot's namespace"
    );
    // Once the owner takes the change on a branch of theirs, it is no longer news.
    lab.owner_git(&["update-ref", "refs/heads/taken", &first]);
    assert_eq!(
        lab.unseen(&lab.bot_tip("b")).expect("unseen"),
        Vec::<String>::new()
    );
}

#[test]
fn a_merge_that_changes_a_protected_path_of_its_own_is_reported() {
    let lab = Lab::new();
    let main = lab.owner_git(&["rev-parse", "main"]);
    let side = commit_on(&lab, "side", &main, &[("a", b"a\n")]);
    // The merge's tree has the side's file and a protected change neither parent has.
    let tree = lab.tree_with(&[("a", b"a\n"), (".husky/pre-commit", b"evil\n")]);
    let merge = lab.commit(&tree, &[&main, &side], "merge");
    lab.set_branch("work", &merge);
    let imported = lab.import("work", false).expect("import");
    assert_eq!(imported.touched_protected, [".husky/pre-commit"]);
    // Control: git log shows no change of a merge unless asked.
    let plain = lab.owner_git(&["log", "--format=", "--raw", &merge, &format!("^{main}")]);
    assert!(!plain.contains(".husky"), "control: {plain}");
}

/// A bot commit on `main` with one more entry at `path` (made with `mktree`, by hand per level).
fn commit_with_entry(lab: &Lab, path: &[&str], mode: &str, kind: &str, id: &str) -> String {
    let (leaf, folders) = path.split_last().expect("a path");
    let mut id = id.to_owned();
    let mut mode = mode.to_owned();
    let mut kind = kind.to_owned();
    let mut name = (*leaf).to_owned();
    for folder in folders.iter().rev() {
        id = lab.tree(&[(&mode, &kind, &id, &name)]);
        mode = "040000".to_owned();
        kind = "tree".to_owned();
        name = (*folder).to_owned();
    }
    lab.bot_commit_plus("work", &mode, &kind, &id, &name)
}

macro_rules! always_reported {
    ($($test:ident: $path:expr, $mode:expr, $content:expr,)*) => {$(
        #[test]
        fn $test() {
            let lab = Lab::new();
            let path: &[&str] = &$path;
            let id = if $mode == "160000" {
                "5".repeat(40)
            } else {
                lab.blob($content)
            };
            let kind = if $mode == "160000" { "commit" } else { "blob" };
            commit_with_entry(&lab, path, $mode, kind, &id);
            let imported = lab.import("work", false).expect("import");
            assert_eq!(
                imported.touched_protected,
                broker::git::reported_paths([path.join("/")])
            );
        }
    )*};
}

always_reported! {
    gitattributes_deep: ["src", "deep", ".gitattributes"], "100644", b"* filter=x\n",
    gitattributes_folded_case: ["src", ".GitAttributes"], "100644", b"* filter=x\n",
    gitmodules_deep: ["vendor", ".gitmodules"], "100644", b"[submodule \"x\"]\n\tpath = x\n\turl = ./x\n",
    lfsconfig_deep: ["a", "b", "c", ".lfsconfig"], "100644", b"[lfs]\n\turl = https://example.invalid\n",
    lfsconfig_trailing_dot: [".lfsconfig."], "100644", b"[lfs]\n",
    a_new_symlink: ["docs", "link"], "120000", b"../README",
    a_gitlink: ["vendor", "lib"], "160000", b"",
    gitattributes_hfs_ignorable: ["src", ".git\u{200c}attributes"], "100644", b"* filter=x\n",
    gitattributes_byte_order_mark: ["\u{feff}.gitattributes"], "100644", b"* filter=x\n",
    gitattributes_ntfs_stream: [".gitattributes::$DATA"], "100644", b"* filter=x\n",
    gitattributes_after_a_backslash: ["x\\.gitattributes"], "100644", b"* filter=x\n",
    gitattributes_short_name: ["src", "GITATT~1"], "100644", b"* filter=x\n",
    gitattributes_hashed_short_name: ["gi7d29~1"], "100644", b"* filter=x\n",
    gitmodules_short_name: ["gitmod~1"], "100644", b"[submodule \"x\"]\n\tpath = x\n\turl = ./x\n",
    lfsconfig_hfs_ignorable: [".lfs\u{200c}config"], "100644", b"[lfs]\n",
    lfsconfig_short_name: ["lfscon~1"], "100644", b"[lfs]\n",
    gitattributes_long_s: [".gitattribute\u{17f}"], "100644", b"* filter=x\n",
    lfsconfig_long_s: [".lf\u{17f}config"], "100644", b"[lfs]\n",
    lfsconfig_ligature: [".lfscon\u{fb01}g"], "100644", b"[lfs]\n",
    gitattributes_dotless_i: [".g\u{131}tattributes"], "100644", b"* filter=x\n",
    gitmodules_fullwidth: ["\u{ff0e}\u{ff47}itmodules"], "100644", b"[submodule \"x\"]\n\tpath = x\n\turl = ./x\n",
    lfsconfig_hashed_short_name: ["lf9c2e~3"], "100644", b"[lfs]\n",
    a_part_that_climbs: ["x\\..\\y"], "100644", b"y\n",
}

#[test]
fn a_name_cut_across_what_is_kept_to_show_a_path_is_reported() {
    let lab = Lab::new();
    // 500 + 1 + 509 + 1 + 14 = 1025 bytes: the name starts before byte 1024 and ends after it.
    let first = "d".repeat(500);
    let second = "d".repeat(509);
    let path = [first.as_str(), second.as_str(), ".gitattributes"];
    let blob = lab.blob(b"* filter=x\n");
    commit_with_entry(&lab, &path, "100644", "blob", &blob);
    let imported = lab.import("work", false).expect("import");
    assert_eq!(
        imported.touched_protected,
        broker::git::reported_paths([path.join("/")])
    );
}

#[test]
fn a_protected_path_spelled_as_the_owners_platform_reads_it_is_reported() {
    let lab = Lab::new();
    for name in [
        ".HUS\u{200c}KY",
        ".husky::$DATA",
        ".husky. ",
        ".hus\u{212a}y",
        "HUSKY~1",
        "hu5e3a~2",
        ".\\.husky",
    ] {
        let blob = lab.blob(b"evil\n");
        commit_with_entry(&lab, &[name, "pre-commit"], "100644", "blob", &blob);
        let imported = lab.import("work", true).expect("import");
        assert_eq!(
            imported.touched_protected,
            broker::git::reported_paths([format!("{name}/pre-commit")]),
            "{name:?}"
        );
    }
}

#[test]
fn a_reimport_of_the_same_commit_still_reports_what_the_owners_branches_lack() {
    let lab = Lab::new();
    lab.bot_commit("work", &[(".husky/pre-commit", b"evil\n")]);
    let first = lab.import("work", false).expect("import");
    assert_eq!(first.touched_protected, [".husky/pre-commit"]);
    let again = lab.import("work", false).expect("import again");
    assert_eq!(again.touched_protected, [".husky/pre-commit"]);
}

#[test]
fn a_changed_symlink_is_reported_and_a_plain_file_is_not() {
    let lab = Lab::new();
    let link = lab.blob(b"README");
    let tree = lab.tree_plus("120000", "blob", &link, "link");
    let main = lab.owner_git(&["rev-parse", "main"]);
    let first = lab.commit(&tree, &[&main], "link");
    lab.set_branch("work", &first);
    lab.import("work", false).expect("import");
    lab.owner_git(&["update-ref", "refs/heads/main", &first]);
    // The owner has the link now; the bot points it elsewhere.
    let elsewhere = lab.blob(b"/etc/passwd");
    let entries = lab.owner_git(&["ls-tree", "main"]);
    let mut rows: Vec<(String, String, String, String)> = entries
        .lines()
        .map(|line| {
            let (meta, name) = line.split_once('\t').expect("entry");
            let mut parts = meta.split(' ');
            let mode = parts.next().expect("mode").to_owned();
            let kind = parts.next().expect("kind").to_owned();
            let id = parts.next().expect("id").to_owned();
            (mode, kind, id, name.to_owned())
        })
        .collect();
    for row in &mut rows {
        if row.3 == "link" {
            row.2 = elsewhere.clone();
        }
    }
    rows.push((
        "100644".into(),
        "blob".into(),
        lab.blob(b"plain\n"),
        "plain".into(),
    ));
    let borrowed: Vec<(&str, &str, &str, &str)> = rows
        .iter()
        .map(|(m, k, i, n)| (m.as_str(), k.as_str(), i.as_str(), n.as_str()))
        .collect();
    let tree = lab.tree(&borrowed);
    let second = lab.commit(&tree, &[&first], "relink");
    lab.set_branch("work", &second);
    let imported = lab.import("work", false).expect("import");
    assert_eq!(imported.touched_protected, ["link"]);
}

#[test]
fn a_publish_is_decided_on_what_the_owners_branches_lack() {
    let lab = Lab::new();
    let commit = lab.bot_commit("work", &[(".husky/pre-commit", b"evil\n")]);
    lab.import("work", false).expect("import");
    assert_eq!(lab.unseen(&commit).expect("unseen"), [".husky/pre-commit"]);
    lab.owner_git(&["update-ref", "refs/heads/main", &commit]);
    assert_eq!(lab.unseen(&commit).expect("unseen"), Vec::<String>::new());
}

#[test]
fn the_owners_replace_refs_do_not_hide_a_change() {
    let lab = Lab::new();
    let commit = lab.bot_commit("work", &[(".husky/pre-commit", b"evil\n")]);
    lab.import("work", false).expect("import");
    let main = lab.owner_git(&["rev-parse", "main"]);
    let innocent = lab.owner_git(&["commit-tree", "-m", "innocent", "main^{tree}", "-p", &main]);
    lab.owner_git(&["replace", &commit, &innocent]);
    assert_eq!(lab.unseen(&commit).expect("unseen"), [".husky/pre-commit"]);
    // Control: the owner's git log reads the replacement.
    let shown = lab.owner_git(&["log", "--format=", "--raw", &commit, &format!("^{main}")]);
    assert!(!shown.contains(".husky"), "control: {shown}");
}

#[test]
fn a_namespace_listing_past_the_bound_is_an_error() {
    // Cut, the listing would count fewer refs than the bot has, and a budget on refs would pass.
    let mut lab = Lab::new();
    let main = lab.owner_git(&["rev-parse", "main"]);
    for n in 0..20 {
        let branch = format!("b{n}");
        commit_on(&lab, &branch, &main, &[("a", format!("{n}\n").as_bytes())]);
        lab.import(&branch, false).expect("import");
    }
    assert_eq!(lab.namespace("b0").expect("namespace").refs, 20);
    lab.limits = Limits {
        output: 200,
        ..lab.limits
    };
    assert_eq!(lab.namespace("b0"), Err(Error::OwnerBound));
}
