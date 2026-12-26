//! Publishing an imported ref to a remote the owner already has: a bare repository in the lab,
//! whose own `pre-receive` hook plays a remote that accepts, refuses, talks too much, or hangs.

use crate::support;

use std::time::{Duration, Instant};

use gitferry::Error;
use gitferry::limits::GRACE;
use support::{HOLD, LATE, Lab, once_reached};

const TARGET: &str = "foldbots/green/work";

/// The remote's `pre-receive` hook, as a shell script body.
fn remote_hook(lab: &Lab, body: &str) {
    let hooks = lab.remote.join("hooks");
    std::fs::create_dir_all(&hooks).expect("hooks");
    let hook = hooks.join("pre-receive");
    support::write_script(&hook, &format!("#!/bin/sh\n{body}\n"));
}

fn remote_tip(lab: &Lab, target: &str) -> Option<String> {
    let output = lab.run(
        &lab.root,
        &[
            "rev-parse",
            "--verify",
            "-q",
            &format!("refs/heads/{target}"),
        ],
        Some(&lab.remote),
    );
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// An imported commit on `work`.
fn imported(lab: &Lab, content: &[u8]) -> String {
    let commit = lab.bot_commit("work", &[("a", content)]);
    lab.import("work", false).expect("import");
    commit
}

#[test]
fn a_remote_that_accepts() {
    let lab = Lab::new();
    let commit = imported(&lab, b"a\n");
    let before = lab.snapshot();
    let published = lab
        .publish("work", &commit, "origin", TARGET, false)
        .expect("publish");
    assert!(published.accepted, "{}", published.remote_said);
    assert_eq!(remote_tip(&lab, TARGET).as_deref(), Some(commit.as_str()));
    // Git records what it pushed under the remote's tracking ref and that ref's log, and
    // nothing else changes.
    let changed = support::changes(&before, &lab.snapshot());
    let tracking = [
        format!(".git/refs/remotes/origin/{TARGET}"),
        format!(".git/logs/refs/remotes/origin/{TARGET}"),
    ];
    assert!(
        changed
            .iter()
            .all(|c| tracking.iter().any(|t| t.starts_with(c.as_str()))),
        "{changed:?}"
    );
    assert!(!lab.canary_fired());
    assert!(lab.work_is_empty());
}

#[test]
fn a_remote_that_refuses() {
    let lab = Lab::new();
    let commit = imported(&lab, b"a\n");
    remote_hook(&lab, "echo 'REMOTE-SAYS-NO' >&2\nexit 1");
    let published = lab
        .publish("work", &commit, "origin", TARGET, false)
        .expect("publish");
    assert!(!published.accepted);
    assert!(
        published.remote_said.contains("REMOTE-SAYS-NO"),
        "{}",
        published.remote_said
    );
    assert_eq!(remote_tip(&lab, TARGET), None);
}

#[test]
fn what_the_remote_says_is_bounded_and_masked() {
    let lab = Lab::new();
    let commit = imported(&lab, b"a\n");
    remote_hook(
        &lab,
        "printf 'BELL\\007ESC\\033[31mRED\\n' >&2\ni=0\nwhile [ $i -lt 2000 ]; do echo 'noise noise noise' >&2; i=$((i+1)); done\nexit 1",
    );
    let published = lab
        .publish("work", &commit, "origin", TARGET, false)
        .expect("publish");
    let said = &published.remote_said;
    assert!(
        said.chars().count() <= broker::git::MAX_REMOTE_SAID,
        "{}",
        said.len()
    );
    // Git 2.56 shows the bell as `^G` itself (`sideband.allowControlCharacters`, git-config(1))
    // and lets the escape through for colour; 2.43 and 2.44 let both through. The port masks
    // what git lets through.
    assert!(
        said.contains("BELL^GESC?[31mRED") || said.contains("BELL?ESC?[31mRED"),
        "{said}"
    );
    assert!(!said.chars().any(|c| c.is_control() && c != '\n'));
}

#[test]
fn rewriting_the_remote_needs_force() {
    let lab = Lab::new();
    let first = imported(&lab, b"first\n");
    lab.publish("work", &first, "origin", TARGET, false)
        .expect("first");
    let other = lab.bot_commit("work", &[("a", b"other\n")]);
    lab.import("work", true).expect("forced import");
    let published = lab
        .publish("work", &other, "origin", TARGET, false)
        .expect("publish");
    assert!(!published.accepted, "a non-fast-forward without force");
    assert_eq!(remote_tip(&lab, TARGET).as_deref(), Some(first.as_str()));
    let forced = lab
        .publish("work", &other, "origin", TARGET, true)
        .expect("forced");
    assert!(
        forced.accepted,
        "control: with force: {}",
        forced.remote_said
    );
    assert_eq!(remote_tip(&lab, TARGET).as_deref(), Some(other.as_str()));
}

/// Whether process `pid` still runs: `/proc/<pid>/stat` exists and its state, the field after
/// the name in parentheses, is not `Z` (a zombie, dead and not yet reaped).
fn runs(pid: &str) -> bool {
    std::fs::read_to_string(std::path::Path::new("/proc").join(pid).join("stat"))
        .ok()
        .and_then(|stat| {
            stat.rsplit_once(')')
                .map(|(_, rest)| rest.trim_start().to_owned())
        })
        .is_some_and(|rest| !rest.starts_with('Z'))
}

#[test]
fn a_remote_that_hangs_meets_the_deadline() {
    once_reached(|push_time| {
        let mut lab = Lab::new();
        let commit = imported(&lab, b"a\n");
        let pid_file = lab.root.join("hook.pid");
        remote_hook(
            &lab,
            &format!("echo $$ > '{}'\nexec sleep {HOLD}", pid_file.display()),
        );
        lab.limits.push_time = push_time;
        let started = Instant::now();
        let stopped = lab.publish("work", &commit, "origin", TARGET, false);
        let took = started.elapsed();
        // Whatever it had reached, it had its time, and no more than that and the grace.
        assert!(took >= push_time, "it had time left: {took:?}, {stopped:?}");
        assert!(took < push_time + GRACE + LATE, "{took:?} of {push_time:?}");
        assert_eq!(remote_tip(&lab, TARGET), None);
        assert!(lab.work_is_empty());
        let Some(pid) = std::fs::read_to_string(&pid_file)
            .ok()
            .filter(|pid| pid.ends_with('\n'))
        else {
            assert!(
                matches!(stopped, Err(Error::Deadline | Error::Failed(_))),
                "{stopped:?}"
            );
            return None;
        };
        // A push stopped once it started may have landed: it is never reported as nothing changed.
        assert!(matches!(stopped, Err(Error::Failed(_))), "{stopped:?}");
        // SIGKILL lands, and the orphan is reaped, a moment after the call returns.
        let settled = Instant::now() + LATE;
        while runs(pid.trim()) && Instant::now() < settled {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!runs(pid.trim()), "the remote's hook outlived the deadline");
        Some(())
    });
}

#[test]
fn a_remote_name_the_bot_made_up() {
    let lab = Lab::new();
    let commit = imported(&lab, b"a\n");
    let before = lab.snapshot();
    for invented in ["elsewhere", "upstream"] {
        assert_eq!(
            lab.publish("work", &commit, invented, TARGET, false),
            Err(Error::NoRemote)
        );
    }
    assert_eq!(
        support::changes(&before, &lab.snapshot()),
        Vec::<String>::new()
    );
    // Control: git itself takes a path or a URL in place of a remote's name; the port's grammar
    // takes neither.
    for path in ["../remote.git", "/tmp/x", "ssh://example.invalid/x", "a:b"] {
        assert!(broker::RemoteName::parse(path).is_err(), "{path}");
    }
}

#[test]
fn only_the_commit_the_namespaced_ref_holds() {
    let lab = Lab::new();
    let commit = imported(&lab, b"a\n");
    let main = lab.owner_git(&["rev-parse", "main"]);
    assert_eq!(
        lab.publish("work", &main, "origin", TARGET, false),
        Err(Error::Moved)
    );
    assert_eq!(
        lab.publish("other", &commit, "origin", TARGET, false),
        Err(Error::NoBranch)
    );
    assert_eq!(remote_tip(&lab, TARGET), None);
}

#[test]
fn the_push_sees_only_what_the_owner_names() {
    let lab = Lab::new();
    let commit = imported(&lab, b"a\n");
    let seen = lab.root.join("seen");
    // The hook writes whether each variable is set, never a value.
    remote_hook(
        &lab,
        &format!(
            "{{ echo \"probe=${{FOLDBOTS_PROBE:-unset}}\"; \
             [ -n \"${{SSH_AUTH_SOCK+x}}\" ] && echo ssh-agent=set || echo ssh-agent=unset; \
             [ -n \"${{GIT_CONFIG_PARAMETERS+x}}\" ] && echo params=set || echo params=unset; \
             [ -n \"${{CARGO_MANIFEST_DIR+x}}\" ] && echo ours=set || echo ours=unset; \
             }} > '{}'",
            seen.display()
        ),
    );
    // A variable of this test's own process, which cargo sets: it must not reach the push.
    assert!(
        std::env::var_os("CARGO_MANIFEST_DIR").is_some(),
        "run this under cargo: the test looks for a variable cargo sets"
    );
    let published = lab
        .publish_env(
            "work",
            &commit,
            "origin",
            TARGET,
            false,
            &[("FOLDBOTS_PROBE", "named")],
        )
        .expect("publish");
    assert!(published.accepted, "{}", published.remote_said);
    let seen = std::fs::read_to_string(&seen).expect("the hook ran");
    assert_eq!(
        seen,
        "probe=named\nssh-agent=unset\nparams=unset\nours=unset\n"
    );
}
