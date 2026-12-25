//! What the bot's commits hold: tree entries that name `.git` in the forms file systems fold
//! together, `.gitmodules` that would hand an option or a command to a later `git submodule`, a
//! parent the owner has never seen, history rewritten under a namespaced ref, another bot's
//! namespace, and the owner's own programs. Each case shows the attack landing with the defence
//! off, and the verdict is taken from outside, as in `hostile_dir.rs`.

use crate::support;

use std::process::{Command, Stdio};

use broker::{BotId, BranchName};
use gitferry::Error;
use gitferry::ferry::namespaced_ref;
use support::Lab;

/// A commit whose tree is the owner's plus a blob at `name`: refused, and the owner untouched;
/// with no check, it lands.
fn hostile_entry(name: &str, content: &[u8]) {
    let lab = Lab::new();
    let blob = lab.blob(content);
    let commit = lab.bot_commit_plus("work", "100644", "blob", &blob, name);
    let before = lab.snapshot();
    assert!(
        matches!(lab.import("work", false), Err(Error::Refused(_))),
        "{name:?} was taken"
    );
    lab.assert_untouched(&before);
    assert_eq!(lab.imported("work"), None);
    assert!(!lab.owner_has(&commit));
    assert!(
        lab.naive_import(&commit),
        "control: with no check, {name:?} lands"
    );
}

macro_rules! dot_git {
    ($($test:ident: $name:expr,)*) => {$(
        #[test]
        fn $test() {
            hostile_entry($name, b"[core]\n\tfsmonitor = /bin/canary\n");
        }
    )*};
}

dot_git! {
    dot_git_plain: ".git",
    dot_git_upper: ".GIT",
    dot_git_mixed: ".gIt",
    dot_git_trailing_space: ".git ",
    dot_git_trailing_dot: ".git.",
    dot_git_short_name: "git~1",
    dot_git_ntfs_stream: ".git::$INDEX_ALLOCATION",
    dot_git_zero_width: ".g\u{200c}it",
    dot_git_byte_order_mark: "\u{feff}.git",
    dot_git_behind_a_backslash: "x\\.git",
}

macro_rules! gitmodules {
    ($($test:ident: $text:expr,)*) => {$(
        #[test]
        fn $test() {
            hostile_entry(".gitmodules", $text.as_bytes());
        }
    )*};
}

gitmodules! {
    gitmodules_url_as_an_option: "[submodule \"x\"]\n\tpath = x\n\turl = --upload-pack=/bin/canary\n",
    gitmodules_url_for_ssh_options: "[submodule \"x\"]\n\tpath = x\n\turl = -oProxyCommand=/bin/canary\n",
    gitmodules_path_as_an_option: "[submodule \"x\"]\n\tpath = -x\n\turl = ./x\n",
    gitmodules_update_runs_a_command: "[submodule \"x\"]\n\tpath = x\n\turl = ./x\n\tupdate = !/bin/canary\n",
    gitmodules_name_that_climbs: "[submodule \"../../x\"]\n\tpath = x\n\turl = ./x\n",
}

#[test]
fn a_parent_nobody_has() {
    let lab = Lab::new();
    let tree = lab.tree_plus("100644", "blob", &lab.blob(b"orphan\n"), "orphan");
    let ghost = "1".repeat(40);
    let text = format!(
        "tree {tree}\nparent {ghost}\nauthor a <a@x> 1700000000 +0000\n\
         committer a <a@x> 1700000000 +0000\n\nghost\n"
    );
    let commit = lab.bot_git(
        &["hash-object", "-t", "commit", "-w", "--stdin"],
        text.as_bytes(),
    );
    lab.set_branch("work", &commit);
    let before = lab.snapshot();
    assert!(matches!(lab.import("work", false), Err(Error::Refused(_))));
    lab.assert_untouched(&before);
    assert!(!lab.owner_has(&commit));
    // Control: a pack of just the commit and its tree, indexed with no `--strict`, and a ref set
    // on it: git takes both, and the ref names a history with a hole in it.
    assert!(naive_land(&lab, &[&commit, &tree], &commit), "control");
}

/// Packs `objects` from the bot's store, indexes the pack into a copy of the owner's store with
/// no check, and points a ref at `commit`. Whether every step succeeded.
fn naive_land(lab: &Lab, objects: &[&str], commit: &str) -> bool {
    lab.unstore();
    let pack = Command::new(&lab.git)
        .args(["pack-objects", "--stdout", "-q"])
        .env_clear()
        .env("GIT_DIR", &lab.bot)
        .env(
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            lab.owner_git.join("objects"),
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            let list: String = objects.iter().map(|o| format!("{o}\n")).collect();
            child
                .stdin
                .take()
                .expect("stdin")
                .write_all(list.as_bytes())?;
            child.wait_with_output()
        })
        .expect("pack-objects");
    lab.store();
    let naive = lab.root.join("naive.git");
    lab.run(&lab.root, &["init", "-q", "--bare", "naive.git"], None);
    std::fs::write(
        naive.join("objects/info/alternates"),
        format!("{}\n", lab.owner_git.join("objects").display()),
    )
    .expect("alternates");
    let indexed = Command::new(&lab.git)
        .args(["index-pack", "--stdin"])
        .env_clear()
        .env("GIT_DIR", &naive)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child.stdin.take().expect("stdin").write_all(&pack.stdout)?;
            child.wait()
        })
        .expect("index-pack");
    pack.status.success()
        && indexed.success()
        && lab
            .run(
                &lab.root,
                &["update-ref", "refs/heads/landed", commit],
                Some(&naive),
            )
            .status
            .success()
}

#[test]
fn history_rewritten_under_the_namespaced_ref() {
    let lab = Lab::new();
    let first = lab.bot_commit("work", &[("a", b"first\n")]);
    lab.import("work", false).expect("first");
    let other = lab.bot_commit("work", &[("a", b"other\n")]);
    let before = lab.snapshot();
    assert_eq!(lab.import("work", false), Err(Error::NotFastForward));
    lab.assert_untouched(&before);
    assert_eq!(lab.imported("work").as_deref(), Some(first.as_str()));
    // Control: the same import with force rewrites it.
    lab.import("work", true).expect("forced");
    assert_eq!(lab.imported("work").as_deref(), Some(other.as_str()));
}

#[test]
fn another_bots_namespace() {
    let branch = BranchName::parse("main").expect("branch");
    for bot in ["blue/x", "..", "", "a b", "-x", "x\n", &"x".repeat(65)] {
        assert!(
            namespaced_ref(&BotId::new(bot), &branch).is_err(),
            "{bot:?}"
        );
    }
    for bad in ["../blue/main", "x/../../blue/main"] {
        assert!(BranchName::parse(bad).is_err(), "{bad:?}");
    }
    // Control: a ref built by formatting alone reaches bot `blue`'s namespace, and git takes it.
    let naive = format!("refs/foldbots/{}/{}", "green/../blue", "main");
    assert!(naive.contains("/../"));
    let lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    let before = lab.snapshot();
    assert!(matches!(
        lab.import_as("blue/x", "work", false),
        Err(Error::Refused(_))
    ));
    lab.assert_untouched(&before);
    let main = lab.owner_git(&["rev-parse", "main"]);
    let landed = lab.run(
        &lab.owner,
        &["update-ref", "refs/foldbots/blue/x/main", &main],
        None,
    );
    assert!(
        landed.status.success(),
        "control: git takes another bot's namespace"
    );
}

#[test]
fn the_owners_own_hooks_and_fsmonitor_stay_off() {
    let lab = Lab::new();
    let canary = lab.canary_script();
    let hooks = lab.owner_git.join("hooks");
    std::fs::create_dir_all(&hooks).expect("hooks");
    for hook in ["reference-transaction", "post-index-change", "pre-auto-gc"] {
        support::copy_script(&canary, &hooks.join(hook));
    }
    let config = lab.owner_git.join("config");
    let mut text = std::fs::read_to_string(&config).expect("config");
    text.push_str(&format!("[core]\n\tfsmonitor = {}\n", canary.display()));
    std::fs::write(&config, text).expect("config");
    lab.bot_commit("work", &[("a", b"a\n")]);
    let before = lab.snapshot();
    lab.import("work", false).expect("import");
    lab.assert_only_ref(&before, "work");
    // Control: the owner's own git runs the hook, and, with the hooks gone, the monitor.
    let main = lab.owner_git(&["rev-parse", "main"]);
    lab.run(&lab.owner, &["update-ref", "refs/heads/x", &main], None);
    assert!(
        lab.canary_fired(),
        "control: the owner's git runs the owner's hook"
    );
    std::fs::remove_file(&lab.canary).expect("rm");
    std::fs::remove_dir_all(&hooks).expect("rm hooks");
    lab.run(&lab.owner, &["status", "--porcelain"], None);
    assert!(
        lab.canary_fired(),
        "control: the owner's git runs the owner's fsmonitor"
    );
}

#[test]
fn a_namespaced_ref_the_owner_made_symbolic() {
    let lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    let main = lab.owner_git(&["rev-parse", "main"]);
    lab.owner_git(&[
        "symbolic-ref",
        "refs/foldbots/green/work",
        "refs/heads/main",
    ]);
    let before = lab.snapshot();
    assert!(matches!(lab.import("work", true), Err(Error::Refused(_))));
    lab.assert_untouched(&before);
    assert_eq!(lab.owner_git(&["rev-parse", "main"]), main);
    // Control: git writes through a symbolic ref unless told not to.
    let other = lab.owner_git(&["commit-tree", "-m", "other", "main^{tree}", "-p", &main]);
    lab.owner_git(&["update-ref", "refs/foldbots/green/work", &other]);
    assert_eq!(lab.owner_git(&["rev-parse", "main"]), other, "control");
}

#[test]
fn a_namespaced_ref_made_symbolic_after_it_was_read() {
    let mut lab = Lab::new();
    let first = lab.bot_commit("work", &[("a", b"1\n")]);
    lab.import("work", false).expect("first");
    lab.owner_git(&["update-ref", "refs/heads/target", &first]);
    let tree = lab.tree_with(&[("a", b"2\n")]);
    let second = lab.commit(&tree, &[&first], "second");
    lab.set_branch("work", &second);
    // Between the tool's read and its write, the ref becomes a symbolic ref to an owner's branch
    // holding the value the tool read.
    lab.wrap_git(&format!(
        "case \" $* \" in *\" update-ref \"*) '{}' --git-dir='{}' symbolic-ref refs/foldbots/green/work refs/heads/target ;; esac",
        lab.git.display(),
        lab.owner_git.display()
    ));
    let _ = lab.import("work", false);
    assert_eq!(
        lab.owner_git(&["rev-parse", "refs/heads/target"]),
        first,
        "the owner's branch moved"
    );
}
