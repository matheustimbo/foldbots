//! The owner's git config read by `git push`: keys that would push more than the one ref, push
//! somewhere else, run a program, or make the push fail, each shown at work in the owner's own
//! push and off in a publish.

use crate::support;

use gitferry::Error;
use support::Lab;

const TARGET: &str = "foldbots/green/work";

fn imported(lab: &Lab, files: &[(&str, &[u8])]) -> String {
    let commit = lab.bot_commit("work", files);
    lab.import("work", false).expect("import");
    commit
}

fn has_ref(lab: &Lab, git_dir: &std::path::Path, name: &str) -> bool {
    lab.run(
        &lab.root,
        &["rev-parse", "--verify", "-q", name],
        Some(git_dir),
    )
    .status
    .success()
}

/// The owner's own push of `commit` to `remote`'s `refs/heads/control`.
fn owner_push(lab: &Lab, remote: &str, commit: &str) -> std::process::Output {
    lab.run(
        &lab.owner,
        &["push", remote, &format!("{commit}:refs/heads/control")],
        None,
    )
}

fn second_remote(lab: &Lab) -> std::path::PathBuf {
    lab.run(&lab.root, &["init", "-q", "--bare", "second.git"], None);
    lab.root.join("second.git")
}

#[test]
fn follow_tags_pushes_no_tag() {
    let lab = Lab::new();
    let commit = imported(&lab, &[("a", b"a\n")]);
    lab.owner_git(&["config", "push.followTags", "true"]);
    lab.owner_git(&["tag", "-a", "-m", "owner's tag", "v1", &commit]);
    let published = lab
        .publish("work", &commit, "origin", TARGET, false)
        .expect("publish");
    assert!(published.accepted, "{}", published.remote_said);
    assert!(!has_ref(&lab, &lab.remote, "refs/tags/v1"));
    // Control: the owner's own push takes the tag along.
    assert!(owner_push(&lab, "origin", &commit).status.success());
    assert!(has_ref(&lab, &lab.remote, "refs/tags/v1"), "control");
}

#[test]
fn a_remote_group_of_the_same_name_is_no_remote() {
    let lab = Lab::new();
    let commit = imported(&lab, &[("a", b"a\n")]);
    let second = second_remote(&lab);
    lab.owner_git(&["remote", "add", "second", second.to_str().expect("utf-8")]);
    lab.owner_git(&["config", "remotes.origin", "second"]);
    assert_eq!(
        lab.publish("work", &commit, "origin", TARGET, false),
        Err(Error::NoRemote)
    );
    let name = format!("refs/heads/{TARGET}");
    assert!(!has_ref(&lab, &lab.remote, &name));
    assert!(!has_ref(&lab, &second, &name));
    // Control: the owner's own push to "origin" goes to the group's member, with a git that
    // pushes to remote groups (2.56, git-push(1) "REMOTE GROUPS"); 2.43 and 2.44 have none and
    // push to origin's URL, where the refusal costs nothing.
    assert!(owner_push(&lab, "origin", &commit).status.success());
    let grouped = has_ref(&lab, &second, "refs/heads/control");
    assert!(
        grouped || has_ref(&lab, &lab.remote, "refs/heads/control"),
        "control"
    );
}

#[test]
fn a_remote_that_pushes_to_several_urls_is_no_remote() {
    let lab = Lab::new();
    let commit = imported(&lab, &[("a", b"a\n")]);
    let second = second_remote(&lab);
    let first = lab.remote.to_str().expect("utf-8").to_owned();
    lab.owner_git(&["config", "--add", "remote.origin.pushurl", &first]);
    lab.owner_git(&[
        "config",
        "--add",
        "remote.origin.pushurl",
        second.to_str().expect("utf-8"),
    ]);
    assert_eq!(
        lab.publish("work", &commit, "origin", TARGET, false),
        Err(Error::NoRemote)
    );
    // Control: the owner's own push goes to both.
    assert!(owner_push(&lab, "origin", &commit).status.success());
    assert!(has_ref(&lab, &lab.remote, "refs/heads/control"), "control");
    assert!(has_ref(&lab, &second, "refs/heads/control"), "control");
}

#[test]
fn a_remote_whose_url_is_empty_is_no_remote() {
    let lab = Lab::new();
    let commit = imported(&lab, &[("a", b"a\n")]);
    lab.owner_git(&["config", "remote.blank.url", ""]);
    lab.owner_git(&[
        "config",
        "remote.blank.fetch",
        "+refs/heads/*:refs/remotes/blank/*",
    ]);
    assert_eq!(
        lab.publish("work", &commit, "blank", TARGET, false),
        Err(Error::NoRemote)
    );
    // Control: git 2.56 takes the remote's own name as its URL, a path the bot may choose; 2.43
    // and 2.44 give an empty one.
    let url = lab.owner_git(&["remote", "get-url", "blank"]);
    assert!(url == "blank" || url.is_empty(), "control: {url}");
}

#[test]
fn the_owners_pre_push_hook_does_not_run() {
    let lab = Lab::new();
    let commit = imported(&lab, &[("a", b"a\n")]);
    let canary = lab.canary_script();
    let hooks = lab.owner_git.join("hooks");
    std::fs::create_dir_all(&hooks).expect("hooks");
    support::copy_script(&canary, &hooks.join("pre-push"));
    let published = lab
        .publish("work", &commit, "origin", TARGET, false)
        .expect("publish");
    assert!(published.accepted, "{}", published.remote_said);
    assert!(!lab.canary_fired());
    // Control: the owner's own push runs it.
    assert!(owner_push(&lab, "origin", &commit).status.success());
    assert!(lab.canary_fired(), "control");
}

/// A push setting under which the owner's own push fails and a publish goes.
fn a_setting_that_fails_the_owners_push(key: &str, value: &str, files: &[(&str, &[u8])]) {
    let lab = Lab::new();
    let commit = imported(&lab, files);
    lab.owner_git(&["config", key, value]);
    let published = lab
        .publish("work", &commit, "origin", TARGET, false)
        .expect("publish");
    assert!(published.accepted, "{key}: {}", published.remote_said);
    let control = owner_push(&lab, "origin", &commit);
    assert!(
        !control.status.success(),
        "control: the owner's push under {key}={value} went"
    );
    assert!(!has_ref(&lab, &lab.remote, "refs/heads/control"));
}

#[test]
fn a_signed_push_is_not_asked_for() {
    a_setting_that_fails_the_owners_push("push.gpgSign", "true", &[("a", b"a\n")]);
}

#[test]
fn push_options_are_not_sent() {
    a_setting_that_fails_the_owners_push("push.pushOption", "ci.skip", &[("a", b"a\n")]);
}

#[test]
fn submodules_are_not_recursed_into() {
    // `only` pushes the submodules and not the ref itself (measured with git 2.43.0 and 2.56.1).
    let lab = Lab::new();
    let commit = imported(&lab, &[("a", b"a\n")]);
    lab.owner_git(&["config", "push.recurseSubmodules", "only"]);
    let published = lab
        .publish("work", &commit, "origin", TARGET, false)
        .expect("publish");
    assert!(published.accepted, "{}", published.remote_said);
    assert!(has_ref(&lab, &lab.remote, &format!("refs/heads/{TARGET}")));
    // Control: the owner's own push succeeds and pushes no ref.
    assert!(owner_push(&lab, "origin", &commit).status.success());
    assert!(!has_ref(&lab, &lab.remote, "refs/heads/control"), "control");
}
