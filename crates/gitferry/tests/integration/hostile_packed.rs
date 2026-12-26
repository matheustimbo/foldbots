//! The hostile tree entries of `hostile_content.rs` again with the bot's objects packed, which
//! git checks in another layer (`index-pack`, not `fsck` of loose objects); the settings files
//! git reads through a symlink or cannot parse; objects the bot names and does not hold; a
//! history with a root of its own; and a branch that clashes with another of the bot's.

use crate::support;

use gitferry::Error;
use support::Lab;

/// A commit whose tree is the owner's plus `name` as `mode`, with `content`, in the bot's store
/// packed or loose: refused, and the owner untouched; with no check, it lands.
fn hostile(name: &str, mode: &str, content: &[u8], packed: bool) {
    let lab = Lab::new();
    let blob = lab.blob(content);
    let commit = lab.bot_commit_plus("work", mode, "blob", &blob, name);
    if packed {
        lab.pack_bot();
        assert!(
            std::fs::read_dir(lab.bot.join("objects"))
                .expect("objects")
                .flatten()
                .all(|e| matches!(e.file_name().to_str(), Some("pack" | "info"))),
            "every object is packed"
        );
    }
    let before = lab.snapshot();
    let store = lab.owner_store_files();
    let result = lab.import("work", false);
    assert!(
        matches!(result, Err(Error::Refused(_))),
        "{name:?} was taken: {result:?}"
    );
    lab.assert_untouched(&before);
    assert_eq!(lab.owner_store_files(), store);
    assert!(!lab.owner_has(&commit));
    assert!(
        lab.naive_import(&commit),
        "control: with no check, {name:?} lands"
    );
}

macro_rules! cases {
    ($($test:ident: $name:expr, $mode:expr, $content:expr, $packed:expr,)*) => {$(
        #[test]
        fn $test() {
            hostile($name, $mode, $content.as_bytes(), $packed);
        }
    )*};
}

const FSMONITOR: &str = "[core]\n\tfsmonitor = /bin/canary\n";

cases! {
    packed_dot_git_plain: ".git", "100644", FSMONITOR, true,
    packed_dot_git_upper: ".GIT", "100644", FSMONITOR, true,
    packed_dot_git_mixed: ".gIt", "100644", FSMONITOR, true,
    packed_dot_git_trailing_space: ".git ", "100644", FSMONITOR, true,
    packed_dot_git_trailing_dot: ".git.", "100644", FSMONITOR, true,
    packed_dot_git_short_name: "git~1", "100644", FSMONITOR, true,
    packed_dot_git_ntfs_stream: ".git::$INDEX_ALLOCATION", "100644", FSMONITOR, true,
    packed_dot_git_zero_width: ".g\u{200c}it", "100644", FSMONITOR, true,
    packed_dot_git_byte_order_mark: "\u{feff}.git", "100644", FSMONITOR, true,
    packed_dot_git_behind_a_backslash: "x\\.git", "100644", FSMONITOR, true,
    packed_gitmodules_url_as_an_option: ".gitmodules", "100644", "[submodule \"x\"]\n\tpath = x\n\turl = --upload-pack=/bin/canary\n", true,
    packed_gitmodules_url_for_ssh_options: ".gitmodules", "100644", "[submodule \"x\"]\n\tpath = x\n\turl = -oProxyCommand=/bin/canary\n", true,
    packed_gitmodules_path_as_an_option: ".gitmodules", "100644", "[submodule \"x\"]\n\tpath = -x\n\turl = ./x\n", true,
    packed_gitmodules_update_runs_a_command: ".gitmodules", "100644", "[submodule \"x\"]\n\tpath = x\n\turl = ./x\n\tupdate = !/bin/canary\n", true,
    packed_gitmodules_name_that_climbs: ".gitmodules", "100644", "[submodule \"../../x\"]\n\tpath = x\n\turl = ./x\n", true,
    gitattributes_through_a_symlink: ".gitattributes", "120000", "/etc/passwd", false,
    packed_gitattributes_through_a_symlink: ".gitattributes", "120000", "/etc/passwd", true,
    gitignore_through_a_symlink: ".gitignore", "120000", "/etc/passwd", false,
    packed_gitignore_through_a_symlink: ".gitignore", "120000", "/etc/passwd", true,
    mailmap_through_a_symlink: ".mailmap", "120000", "/etc/passwd", false,
    packed_mailmap_through_a_symlink: ".mailmap", "120000", "/etc/passwd", true,
    gitmodules_through_a_symlink: ".gitmodules", "120000", "/etc/passwd", false,
    packed_gitmodules_through_a_symlink: ".gitmodules", "120000", "/etc/passwd", true,
    gitmodules_git_cannot_parse: ".gitmodules", "100644", "[submodule \"x\"\n\tpath = x\n", false,
    packed_gitmodules_git_cannot_parse: ".gitmodules", "100644", "[submodule \"x\"\n\tpath = x\n", true,
}

#[test]
fn a_blob_the_owner_holds_unreachable_that_the_bot_names_and_lacks() {
    let lab = Lab::new();
    // Something the owner wrote and never committed: a blob no ref reaches.
    let id = {
        let file = lab.root.join("secret");
        std::fs::write(&file, b"owner's unreachable secret\n").expect("write");
        lab.owner_git(&["hash-object", "-w", file.to_str().expect("utf-8")])
    };
    let commit = lab.bot_commit_plus("work", "100644", "blob", &id, "stolen");
    let before = lab.snapshot();
    let store = lab.owner_store_files();
    let result = lab.import("work", false);
    assert!(matches!(result, Err(Error::Refused(_))), "{result:?}");
    lab.assert_untouched(&before);
    assert_eq!(lab.owner_store_files(), store);
    assert!(!lab.owner_has(&commit));
    // Control: with no check, the commit lands and names the owner's blob.
    assert!(lab.naive_import(&commit), "control");
}

#[test]
fn a_blob_the_bot_holds_itself_goes_though_the_owner_has_it_unreachable() {
    let lab = Lab::new();
    let content = b"written by both\n";
    let id = lab.blob(content);
    let file = lab.root.join("same");
    std::fs::write(&file, content).expect("write");
    assert_eq!(
        lab.owner_git(&["hash-object", "-w", file.to_str().expect("utf-8")]),
        id
    );
    lab.bot_commit_plus("work", "100644", "blob", &id, "same");
    lab.import("work", false).expect("import");
}

#[test]
fn a_history_with_a_root_of_its_own() {
    let lab = Lab::new();
    // Every object is the bot's own, so only the rule on roots can refuse it.
    let blob = lab.blob(b"a\n");
    let tree = lab.tree(&[("100644", "blob", &blob, "a")]);
    let root = lab.commit(&tree, &[], "unrelated");
    lab.set_branch("work", &root);
    let before = lab.snapshot();
    let result = lab.import("work", false);
    assert!(matches!(result, Err(Error::Refused(_))), "{result:?}");
    lab.assert_untouched(&before);
    // A merge that brings the new root in is refused too.
    let main = lab.owner_git(&["rev-parse", "main"]);
    let merge = lab.commit(&tree, &[&main, &root], "merge");
    lab.set_branch("work", &merge);
    let result = lab.import("work", false);
    assert!(matches!(result, Err(Error::Refused(_))), "{result:?}");
    lab.assert_untouched(&before);
    // Control: an owner with no branch takes it.
    lab.owner_git(&["update-ref", "-d", "refs/heads/main"]);
    lab.set_branch("work", &root);
    lab.import("work", false)
        .expect("import into an owner with no branch");
    // With no branch, nothing of the owner's is there for the bot: the merge names the owner's
    // commit, which the bot does not hold.
    lab.set_branch("work", &merge);
    let result = lab.import("work", true);
    assert!(matches!(result, Err(Error::Refused(_))), "{result:?}");
}

#[test]
fn a_branch_that_clashes_with_another_of_the_bots() {
    let lab = Lab::new();
    let commit = lab.bot_commit("a/b", &[("a", b"a\n")]);
    lab.import("a/b", false).expect("import a/b");
    std::fs::remove_dir_all(lab.bot.join("refs/heads/a")).expect("rm");
    lab.set_branch("a", &commit);
    let before = lab.snapshot();
    let result = lab.import("a", false);
    assert!(matches!(result, Err(Error::Refused(_))), "{result:?}");
    lab.assert_untouched(&before);
    // Control: git itself refuses the ref, as a failure.
    let landed = lab.run(
        &lab.owner,
        &["update-ref", "refs/foldbots/green/a", &commit],
        None,
    );
    assert!(!landed.status.success(), "control");
}
