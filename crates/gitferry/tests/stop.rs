//! When an import stops: a caller that leaves or a deadline met in the checks leaves the owner's
//! repository as it was, and stays so once the call has returned; the time the owner's side
//! needs is kept for it; a git that writes to the owner's repository is asked to end before it is
//! killed; and the owner's store receives nothing it does not need.

mod support;

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use broker::Imported;
use gitferry::limits::GRACE;
use gitferry::{Caller, Error, Limits};
use support::Lab;

/// How long, in seconds, a wrapped git holds when nothing stops it. Far past every deadline here,
/// so a call that returns sooner stopped it.
const HOLD: u64 = 120;

/// How late a stop may be noticed, or a call return, on a loaded machine. Counted from the moment
/// the stop was due, so how long the lab took to get there is not in it.
const LATE: Duration = Duration::from_secs(10);

/// The owner's time in the tests that meet a deadline inside it.
const OWNER_TIME: Duration = Duration::from_secs(3);

/// Makes `attempt` with more and more time for the checks until it reaches the step under test.
/// The checks run many gits, and how long those take is the machine's business: an attempt whose
/// deadline came before the step shows nothing about it, and returns `None`. Only that may: once
/// the step is reached, what the import does is judged.
fn once_reached<T>(attempt: impl Fn(Duration) -> Option<T>) -> T {
    (1..=6)
        .find_map(|doubled| attempt(Duration::from_secs(1 << doubled)))
        .expect("no attempt reached the step under test")
}

/// Imports `work` with `checks` before the owner's time, and says how long after its deadline the
/// call returned. `None` when its time was over before a wrapped git made `mark`; it must have
/// failed then, with the ref unset.
fn import_past(
    lab: &mut Lab,
    checks: Duration,
    mark: &Path,
) -> Option<(Result<Imported, Error>, Duration)> {
    lab.limits = Limits {
        owner_time: OWNER_TIME,
        import_time: Duration::from_secs(600),
        ..lab.limits
    };
    let checks_end = Instant::now() + checks;
    let deadline = checks_end + OWNER_TIME;
    let result = lab.import_with("green", "work", false, &Caller::until(deadline));
    let ended = Instant::now();
    if mark.exists() {
        return Some((result, ended.saturating_duration_since(deadline)));
    }
    assert!(ended >= checks_end, "it had time left: {result:?}");
    assert!(
        matches!(result, Err(Error::Deadline | Error::Failed(_))),
        "{result:?}"
    );
    assert_eq!(lab.imported("work"), None);
    None
}

/// Makes `caller` leave once a wrapped git made `mark`, or after [`HOLD`] without it. Returns when
/// it left.
fn leave_at(caller: &Caller, mark: PathBuf) -> std::thread::JoinHandle<Instant> {
    let flag = caller.cancel.clone();
    let give_up = Instant::now() + Duration::from_secs(HOLD);
    std::thread::spawn(move || {
        while !mark.exists() && Instant::now() < give_up {
            std::thread::sleep(Duration::from_millis(20));
        }
        flag.store(true, Ordering::SeqCst);
        Instant::now()
    })
}

/// A wrapped git that sleeps `seconds` first when its arguments hold `word`.
fn slow_at(lab: &mut Lab, word: &str, seconds: u32) {
    lab.wrap_git(&format!(
        "case \" $* \" in *\" {word} \"*) sleep {seconds} ;; esac"
    ));
}

/// Asserts the owner's folder and store are as `before` and `store` were, now and a while later.
fn stays_untouched(
    lab: &Lab,
    before: &std::collections::BTreeMap<String, Vec<u8>>,
    store: &[String],
) {
    lab.assert_untouched(before);
    assert_eq!(lab.owner_store_files(), store);
    std::thread::sleep(Duration::from_secs(3));
    lab.assert_untouched(before);
    assert_eq!(lab.owner_store_files(), store, "something landed later");
    assert_eq!(lab.imported("work"), None);
}

#[test]
fn a_caller_that_leaves_during_the_checks_gets_nothing_landed() {
    let mut lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    // Only the caller's leaving can stop the check: no deadline comes while it holds.
    lab.limits.import_time = Duration::from_secs(600);
    let mark = lab.root.join("checking");
    lab.wrap_git(&format!(
        "case \" $* \" in *\" fsck \"*) : > '{}'; sleep {} ;; esac",
        mark.display(),
        3 * LATE.as_secs()
    ));
    let before = lab.snapshot();
    let store = lab.owner_store_files();
    let caller = lab.caller();
    let leaving = leave_at(&caller, mark);
    let result = lab.import_with("green", "work", false, &caller);
    let ended = Instant::now();
    let left = leaving.join().expect("thread");
    assert!(
        ended.saturating_duration_since(left) < LATE,
        "the check was not stopped"
    );
    assert!(matches!(result, Err(Error::Deadline)), "{result:?}");
    stays_untouched(&lab, &before, &store);
}

#[test]
fn a_deadline_met_during_the_checks_gets_nothing_landed() {
    let mut lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    slow_at(&mut lab, "fsck", 8);
    lab.limits = Limits {
        owner_time: Duration::from_secs(1),
        ..lab.limits
    };
    let before = lab.snapshot();
    let store = lab.owner_store_files();
    let caller = Caller::until(Instant::now() + Duration::from_secs(3));
    let result = lab.import_with("green", "work", false, &caller);
    assert!(matches!(result, Err(Error::Deadline)), "{result:?}");
    stays_untouched(&lab, &before, &store);
}

#[test]
fn too_little_time_for_the_owners_side_stops_before_it() {
    let lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    let before = lab.snapshot();
    let store = lab.owner_store_files();
    // The default keeps 30 s for the owner's side: a call with 10 s never reaches it.
    let caller = Caller::until(Instant::now() + Duration::from_secs(10));
    let result = lab.import_with("green", "work", false, &caller);
    assert!(matches!(result, Err(Error::Deadline)), "{result:?}");
    lab.assert_untouched(&before);
    assert_eq!(lab.owner_store_files(), store);
    // Control: with time for both, it lands.
    lab.import("work", false).expect("import");
}

#[test]
fn the_owners_store_refusing_the_objects_is_a_refusal_that_leaves_nothing() {
    let mut lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    lab.wrap_git("case \" $* \" in *\" index-pack \"*) exit 1 ;; esac");
    let before = lab.snapshot();
    let store = lab.owner_store_files();
    let result = lab.import("work", false);
    assert!(matches!(result, Err(Error::Refused(_))), "{result:?}");
    lab.assert_untouched(&before);
    assert_eq!(lab.owner_store_files(), store);
}

#[test]
fn a_receive_past_the_deadline_leaves_nothing_in_the_store() {
    once_reached(|checks| {
        let mut lab = Lab::new();
        lab.bot_commit("work", &[("a", b"a\n")]);
        // The receive is stopped at the deadline: asked to end, then killed.
        let mark = stalled_at(&mut lab, "index-pack");
        let before = lab.snapshot();
        let store = lab.owner_store_files();
        let (result, late) = import_past(&mut lab, checks, &mark)?;
        assert!(matches!(result, Err(Error::Deadline)), "{result:?}");
        assert!(
            late >= GRACE && late < GRACE + LATE,
            "asked to end at the deadline, killed after the grace: {late:?}"
        );
        assert!(lab.owner_locks().is_empty(), "{:?}", lab.owner_locks());
        stays_untouched(&lab, &before, &store);
        Some(())
    });
}

/// A wrapped git whose `command` ignores the ask to end and is killed before it starts. Returns
/// the file it makes once it ignores it.
fn stalled_at(lab: &mut Lab, command: &str) -> PathBuf {
    let mark = lab.root.join("stalled");
    lab.wrap_git(&format!(
        "case \" $* \" in *\" {command} \"*) trap '' TERM; : > '{}'; sleep {HOLD} ;; esac",
        mark.display()
    ));
    mark
}

#[test]
fn an_update_past_the_deadline_after_the_store_received_is_not_nothing_changed() {
    once_reached(|checks| {
        let mut lab = Lab::new();
        lab.bot_commit("work", &[("a", b"a\n")]);
        let mark = stalled_at(&mut lab, "update-ref");
        let store = lab.owner_store_files();
        let (result, _) = import_past(&mut lab, checks, &mark)?;
        assert!(matches!(result, Err(Error::Failed(_))), "{result:?}");
        assert_ne!(lab.owner_store_files(), store, "the pack is in the store");
        assert!(lab.charged() > 0);
        assert!(lab.owner_locks().is_empty(), "{:?}", lab.owner_locks());
        assert_eq!(lab.imported("work"), None);
        Some(())
    });
}

/// A wrapped git whose `update-ref` is made by a real git that takes the ref's lock and is then
/// stopped (`SIGSTOP`), like a git in a call the kernel does not return from: the ask to end
/// waits, the kill does not, and the lock stays (exp3/lock-files-2.56.1.log). Returns the file it
/// makes once the lock is held.
fn update_killed_holding_the_lock(lab: &mut Lab) -> PathBuf {
    let mark = lab.root.join("holding");
    let fifo = lab.root.join("update-in");
    lab.wrap_git(&format!(
        "case \" $* \" in *\" update-ref \"*)
           trap '' TERM
           n=$#; eval \"old=\\${{$n}} new=\\${{$((n-1))}} name=\\${{$((n-2))}}\"
           [ \"$old\" = 0000000000000000000000000000000000000000 ] && old=
           mkfifo '{fifo}'
           '{git}' update-ref --stdin < '{fifo}' > /dev/null &
           held=$!
           exec 3> '{fifo}'
           printf 'start\\nupdate %s %s %s\\nprepare\\n' \"$name\" \"$new\" \"$old\" >&3
           while [ ! -e \"$GIT_DIR/$name.lock\" ]; do sleep 0.05; done
           kill -STOP $held
           : > '{mark}'
           wait $held
           exit 1 ;;
         esac",
        fifo = fifo.display(),
        git = lab.git.display(),
        mark = mark.display(),
    ));
    mark
}

#[test]
fn a_kill_during_the_update_leaves_the_branch_locked_until_the_owner_clears_it() {
    let (mut lab, result) = once_reached(|checks| {
        let mut lab = Lab::new();
        lab.bot_commit("work", &[("a", b"a\n")]);
        let mark = update_killed_holding_the_lock(&mut lab);
        let (result, _) = import_past(&mut lab, checks, &mark)?;
        Some((lab, result))
    });
    assert_eq!(result, Err(Error::Locked));
    assert_eq!(lab.owner_locks(), [".git/refs/foldbots/green/work.lock"]);
    assert_eq!(lab.imported("work"), None);
    assert!(lab.charged() > 0, "the pack had landed");
    // The next import meets the lock before it writes anything.
    lab.tool_git = lab.git.clone();
    let store = lab.owner_store_files();
    let charged = lab.charged();
    let next = lab.bot_commit("work", &[("b", b"b\n")]);
    assert_eq!(lab.import("work", false), Err(Error::Locked));
    assert_eq!(lab.owner_store_files(), store);
    assert_eq!(lab.charged(), charged);
    assert_eq!(
        lab.owner_locks(),
        [".git/refs/foldbots/green/work.lock"],
        "never removed"
    );
    // The owner removes the lock, as the docs say, once no git runs: the import goes through.
    std::fs::remove_file(lab.owner_git.join("refs/foldbots/green/work.lock")).expect("rm");
    lab.import("work", false).expect("import");
    assert_eq!(lab.imported("work").as_deref(), Some(next.as_str()));
}

#[test]
fn a_lock_taken_just_before_the_update_is_locked_and_stays() {
    let mut lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    // Another git takes the ref's lock after the import's last look and before its update.
    lab.wrap_git(
        "case \" $* \" in *\" update-ref \"*)
           n=$#; eval \"name=\\${$((n-2))}\"
           mkdir -p \"$(dirname \"$GIT_DIR/$name\")\" && : > \"$GIT_DIR/$name.lock\" ;;
         esac",
    );
    assert_eq!(lab.import("work", false), Err(Error::Locked));
    assert_eq!(lab.owner_locks(), [".git/refs/foldbots/green/work.lock"]);
    assert_eq!(lab.imported("work"), None);
}

#[test]
fn an_update_past_the_deadline_with_nothing_received_changed_nothing() {
    once_reached(|checks| {
        let mut lab = Lab::new();
        // The store holds every object, so nothing is received.
        owners_commit_as_branch(&lab);
        let mark = stalled_at(&mut lab, "update-ref");
        let store = lab.owner_store_files();
        let (result, _) = import_past(&mut lab, checks, &mark)?;
        assert!(matches!(result, Err(Error::Deadline)), "{result:?}");
        assert_eq!(lab.owner_store_files(), store);
        assert_eq!(lab.imported("work"), None);
        Some(())
    });
}

#[test]
fn a_ref_moved_before_the_receive_gets_no_pack_written() {
    let mut lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    let main = lab.owner_git(&["rev-parse", "main"]);
    // Another import of the bot's sets the ref while this one packs its objects.
    lab.wrap_git(&format!(
        "case \" $* \" in *\" pack-objects \"*) GIT_DIR='{}' '{}' update-ref refs/foldbots/green/work {main} ;; esac",
        lab.owner_git.display(),
        lab.git.display()
    ));
    let store = lab.owner_store_files();
    let result = lab.import("work", false);
    assert_eq!(result, Err(Error::Moved));
    assert_eq!(
        lab.owner_store_files(),
        store,
        "no pack for an update that cannot succeed"
    );
    assert_eq!(lab.charged(), 0);
}

#[test]
fn an_update_that_ends_when_asked_is_waited_for() {
    once_reached(|checks| {
        let mut lab = Lab::new();
        let commit = lab.bot_commit("work", &[("a", b"a\n")]);
        // Git asked to end finishes its update first: the answer is what it did. It waits in short
        // sleeps, between which the shell runs its trap.
        let [ready, asked, updated] = ["ready", "asked", "updated"].map(|f| lab.root.join(f));
        lab.wrap_git(&format!(
            "case \" $* \" in *\" update-ref \"*)
               trap ': > \"{asked}\"; \"$0.real\" \"$@\"; : > \"{updated}\"; exit 0' TERM
               : > '{ready}'
               n=0; while [ $n -lt {} ]; do n=$((n+1)); sleep 0.05; done
               exit 1 ;;
             esac",
            20 * HOLD,
            asked = asked.display(),
            updated = updated.display(),
            ready = ready.display(),
        ));
        std::os::unix::fs::symlink(&lab.git, lab.root.join("bin/wrapped-git.real")).expect("link");
        let (result, late) = import_past(&mut lab, checks, &ready)?;
        assert!(asked.exists(), "it was not asked to end: {result:?}");
        if !updated.exists() {
            // Asked, and given its whole grace: the machine was too slow for its update.
            assert!(late >= GRACE, "killed {late:?} after it was asked");
            return None;
        }
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(lab.imported("work").as_deref(), Some(commit.as_str()));
        Some(())
    });
}

#[test]
fn an_import_with_no_new_object_adds_nothing_to_the_store() {
    let lab = Lab::new();
    // The owner's own commit, which the bot names as its branch.
    let side = lab.owner_git(&["commit-tree", "-m", "side", "main^{tree}", "-p", "main"]);
    lab.owner_git(&["update-ref", "refs/heads/side", &side]);
    lab.set_branch("work", &side);
    let store = lab.owner_store_files();
    lab.import("work", false).expect("import");
    assert_eq!(lab.charged(), 0);
    assert_eq!(lab.owner_store_files(), store);
    assert_eq!(lab.imported("work").as_deref(), Some(side.as_str()));
}

#[test]
fn a_pack_whose_header_claims_too_many_objects_is_refused_before_git_reads_it() {
    let mut lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    lab.pack_bot();
    let pack = std::fs::read_dir(lab.bot.join("objects/pack"))
        .expect("packs")
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "pack"))
        .expect("a pack");
    let log = lab.root.join("git-calls");
    lab.wrap_git(&format!("echo \"$*\" >> '{}'", log.display()));
    // Control: the pack as git wrote it goes through git's reading of it.
    lab.import("work", false).expect("import");
    let calls = std::fs::read_to_string(&log).expect("log");
    assert!(calls.contains("unpack-objects"), "control: {calls}");
    std::fs::remove_file(&log).expect("rm");
    lab.owner_git(&["update-ref", "-d", "refs/foldbots/green/work"]);
    let mut bytes = std::fs::read(&pack).expect("pack");
    bytes[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
    let mut permissions = std::fs::metadata(&pack).expect("meta").permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o644);
    std::fs::set_permissions(&pack, permissions).expect("chmod");
    std::fs::write(&pack, bytes).expect("write");
    let result = lab.import("work", false);
    assert!(matches!(result, Err(Error::Refused(_))), "{result:?}");
    let calls = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(!calls.contains("unpack-objects"), "{calls}");
    assert!(!calls.contains("index-pack"), "{calls}");
}

#[test]
fn a_caller_that_leaves_while_the_ref_is_written_does_not_stop_it() {
    let mut lab = Lab::new();
    let commit = lab.bot_commit("work", &[("a", b"a\n")]);
    let mark = lab.root.join("updating");
    lab.wrap_git(&format!(
        "case \" $* \" in *\" update-ref \"*) touch '{}'; sleep 2 ;; esac",
        mark.display()
    ));
    let caller = lab.caller();
    let flag = caller.cancel.clone();
    let watched = mark.clone();
    let leaving = std::thread::spawn(move || {
        while !watched.exists() {
            std::thread::sleep(Duration::from_millis(20));
        }
        flag.store(true, Ordering::SeqCst);
    });
    let result = lab.import_with("green", "work", false, &caller);
    leaving.join().expect("thread");
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(lab.imported("work").as_deref(), Some(commit.as_str()));
}

/// A wrapped git whose `update-ref` sets the ref and then fails, and whose listing of refs after
/// it does `then`: the import cannot learn where the ref is.
fn update_then_unreadable(lab: &mut Lab, then: &str) {
    let marker = lab.root.join("updated");
    lab.wrap_git(&format!(
        "case \" $* \" in
           *\" update-ref \"*) '{git}' \"$@\"; : > '{marker}'; exit 1 ;;
           *\" for-each-ref \"*) [ -e '{marker}' ] && {{ {then}; }} ;;
         esac",
        git = lab.git.display(),
        marker = marker.display(),
    ));
}

/// The owner's own commit as the bot's branch: the import writes no pack.
fn owners_commit_as_branch(lab: &Lab) -> String {
    let side = lab.owner_git(&["commit-tree", "-m", "side", "main^{tree}", "-p", "main"]);
    lab.owner_git(&["update-ref", "refs/heads/side", &side]);
    lab.set_branch("work", &side);
    side
}

#[test]
fn a_ref_unread_after_the_update_started_is_failed_not_nothing_changed() {
    for then in [
        // The read stalls past its deadline.
        "sleep 20",
        // The read answers what is not a commit id.
        "printf 'refs/foldbots/green/work\\000nothex\\000\\n'; exit 0",
    ] {
        let mut lab = Lab::new();
        let side = owners_commit_as_branch(&lab);
        update_then_unreadable(&mut lab, then);
        let result = lab.import("work", false);
        assert!(
            matches!(result, Err(Error::Failed(_))),
            "{then}: {result:?}"
        );
        assert_eq!(
            lab.imported("work").as_deref(),
            Some(side.as_str()),
            "{then}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_broker_logs_a_ref_unread_after_the_update_as_unknown() {
    let mut lab = Lab::new();
    let side = owners_commit_as_branch(&lab);
    update_then_unreadable(&mut lab, "sleep 20");
    let broker = lab.wired(
        r#"{"mode":"approve_push"}"#,
        lab.settings(),
        broker::Timing::default(),
    );
    let decision = support::wired::import(&broker, "work").await;
    assert!(
        matches!(
            decision.verdict,
            broker::Verdict::Unknown(broker::Reason::Git(broker::GitError::Failed))
        ),
        "{decision:?}"
    );
    assert_eq!(lab.imported("work").as_deref(), Some(side.as_str()));
}

/// A wrapped git whose `update-ref` runs `first`, then the real update, then ends with `end`:
/// it fails or dies after the ref moved.
fn update_lands_then(lab: &mut Lab, first: &str, end: &str) {
    lab.wrap_git(&format!(
        "case \" $* \" in *\" update-ref \"*) {first}; '{git}' \"$@\"; {end} ;; esac",
        git = lab.git.display(),
    ));
}

/// How a git that moved the ref may still end badly: an exit code, or a signal.
const BAD_ENDS: [&str; 2] = ["exit 1", "kill -KILL $$"];

#[test]
fn an_update_that_lands_and_then_fails_or_dies_is_imported() {
    for end in BAD_ENDS {
        let mut lab = Lab::new();
        let commit = lab.bot_commit("work", &[("a", b"a\n")]);
        update_lands_then(&mut lab, ":", end);
        let result = lab.import("work", false);
        assert!(result.is_ok(), "{end}: {result:?}");
        assert_eq!(
            lab.imported("work").as_deref(),
            Some(commit.as_str()),
            "{end}"
        );
    }
}

#[test]
fn a_caller_that_leaves_while_a_landed_update_fails_still_gets_the_ref_read() {
    let mut lab = Lab::new();
    let commit = lab.bot_commit("work", &[("a", b"a\n")]);
    let mark = lab.root.join("updating");
    update_lands_then(
        &mut lab,
        &format!("touch '{}'; sleep 1", mark.display()),
        "exit 1",
    );
    let caller = lab.caller();
    let flag = caller.cancel.clone();
    let leaving = std::thread::spawn(move || {
        while !mark.exists() {
            std::thread::sleep(Duration::from_millis(20));
        }
        flag.store(true, Ordering::SeqCst);
    });
    let result = lab.import_with("green", "work", false, &caller);
    leaving.join().expect("thread");
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(lab.imported("work").as_deref(), Some(commit.as_str()));
}

#[test]
fn a_ref_that_holds_neither_value_after_a_failed_update_is_failed() {
    for end in BAD_ENDS {
        let mut lab = Lab::new();
        lab.bot_commit("work", &[("a", b"a\n")]);
        let main = lab.owner_git(&["rev-parse", "main"]);
        // The update lands, and another git moves the ref on before this one ends: the import
        // cannot tell what its update did.
        lab.wrap_git(&format!(
            "case \" $* \" in *\" update-ref \"*)
               '{git}' \"$@\"; '{git}' update-ref refs/foldbots/green/work {main}; {end} ;;
             esac",
            git = lab.git.display(),
        ));
        let result = lab.import("work", false);
        assert!(matches!(result, Err(Error::Failed(_))), "{end}: {result:?}");
        assert_eq!(
            lab.imported("work").as_deref(),
            Some(main.as_str()),
            "{end}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_broker_logs_an_update_that_landed_and_then_died_as_allowed() {
    let mut lab = Lab::new();
    let commit = lab.bot_commit("work", &[("a", b"a\n")]);
    update_lands_then(&mut lab, ":", "kill -KILL $$");
    let broker = lab.wired(
        r#"{"mode":"approve_push"}"#,
        lab.settings(),
        broker::Timing::default(),
    );
    let decision = support::wired::import(&broker, "work").await;
    assert_eq!(decision.verdict, broker::Verdict::Allowed, "{decision:?}");
    assert_eq!(lab.imported("work").as_deref(), Some(commit.as_str()));
}

#[test]
fn checks_that_end_past_their_time_stop_the_import_before_it_writes() {
    once_reached(|checks| {
        let mut lab = Lab::new();
        // No new object: no pack, and nothing but the time stands between the last look and the
        // update.
        owners_commit_as_branch(&lab);
        let [once, twice, go] = ["read-once", "read-twice", "go"].map(|f| lab.root.join(f));
        // The second read of the bot's ref, the last look before the update, which runs to the
        // call's end, returns only once the checks' time is over.
        lab.wrap_git(&format!(
            "case \" $* \" in *'%(symref)'*)
               if [ -e '{twice}' ]; then :
               elif [ -e '{once}' ]; then
                 touch '{twice}'; while [ ! -e '{go}' ]; do sleep 0.05; done
               else touch '{once}'; fi ;;
             esac",
            once = once.display(),
            twice = twice.display(),
            go = go.display(),
        ));
        // Never waited for: the import ends at the checks' end.
        lab.limits = Limits {
            owner_time: Duration::from_secs(HOLD),
            import_time: Duration::from_secs(600),
            ..lab.limits
        };
        let checks_end = Instant::now() + checks;
        let deadline = checks_end + lab.limits.owner_time;
        let opening = std::thread::spawn(move || {
            std::thread::sleep(checks_end.saturating_duration_since(Instant::now()));
            std::fs::write(go, "").expect("go");
        });
        let result = lab.import_with("green", "work", false, &Caller::until(deadline));
        let ended = Instant::now();
        opening.join().expect("thread");
        assert!(matches!(result, Err(Error::Deadline)), "{result:?}");
        assert!(ended < deadline, "ended by the checks' end, not the call's");
        assert_eq!(lab.imported("work"), None);
        // Else the checks' time was over before the last look.
        twice.exists().then_some(())
    });
}
