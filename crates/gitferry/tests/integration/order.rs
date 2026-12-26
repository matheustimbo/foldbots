//! Every check of an import that needs no pack runs before one is built: a branch that cannot
//! move, or an owner's store whose modes cannot be read, costs no pack, however often a bot asks.

use crate::support;

use gitferry::Error;
use support::Lab;

/// Logs each git the tool runs to `calls` under the lab's root, then runs `then`.
fn log_gits(lab: &mut Lab, then: &str) {
    let calls = lab.root.join("calls");
    lab.wrap_git(&format!("echo \"$*\" >> '{}'\n{then}", calls.display()));
}

/// Whether a git the tool ran built or indexed a pack.
fn built_a_pack(lab: &Lab) -> bool {
    let calls = std::fs::read_to_string(lab.root.join("calls")).unwrap_or_default();
    calls
        .lines()
        .any(|line| line.contains(" pack-objects ") || line.contains("index-pack"))
}

/// Imports `work` three times, each answered `expected`, with no pack built and nothing charged
/// or left in the owner's store.
fn costs_no_pack(lab: &Lab, expected: &Error) {
    let store = lab.owner_store_files();
    for _ in 0..3 {
        assert_eq!(&lab.import("work", false), &Err(expected.clone()));
    }
    assert!(!built_a_pack(lab), "a pack was built");
    assert_eq!(lab.charged(), 0);
    assert_eq!(lab.owner_store_files(), store);
}

#[test]
fn a_branch_wedged_by_an_old_lock_costs_no_pack() {
    let mut lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    let lock = lab.owner_git.join("refs/foldbots/green/work.lock");
    std::fs::create_dir_all(lock.parent().expect("parent")).expect("mkdir");
    std::fs::write(&lock, "").expect("lock");
    log_gits(&mut lab, "");
    costs_no_pack(&lab, &Error::Locked);
    assert!(lock.exists(), "never removed");
}

#[test]
fn a_shared_setting_this_tool_does_not_read_costs_no_pack() {
    let mut lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    lab.owner_git(&["config", "core.sharedRepository", "0x1b4"]);
    log_gits(&mut lab, "");
    let store = lab.owner_store_files();
    let result = lab.import("work", false);
    assert!(
        matches!(&result, Err(Error::Failed(text)) if text.contains("core.sharedRepository")),
        "{result:?}"
    );
    assert!(!built_a_pack(&lab), "a pack was built");
    assert_eq!(lab.owner_store_files(), store);
}

#[test]
fn a_race_lost_during_the_checks_costs_no_pack() {
    let mut lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    let main = lab.owner_git(&["rev-parse", "main"]);
    // Another import of the bot's sets the ref while this one lists the bot's namespace, after
    // it read the ref.
    let then = format!(
        "case \"$*\" in *'--format=%(refname) refs/foldbots/green/'*)
           GIT_DIR='{}' '{}' update-ref refs/foldbots/green/work {main} ;; esac",
        lab.owner_git.display(),
        lab.git.display()
    );
    log_gits(&mut lab, &then);
    let store = lab.owner_store_files();
    assert_eq!(lab.import("work", false), Err(Error::Moved));
    assert!(!built_a_pack(&lab), "a pack was built");
    assert_eq!(lab.charged(), 0);
    assert_eq!(lab.owner_store_files(), store);
}
