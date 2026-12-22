//! Parts of the launcher's chain killed at chosen moments, by the kernel's own signals and with no
//! word to the rest: whatever is left, no two sessions of a bot run at once, and none keeps the
//! next from starting.

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use launch::mounts::holders;
use rustix::process::{Pid, Signal, kill_process};

use crate::input::{initialize, lines, prompt};
use crate::lab::{
    BWRAP, ENGINE, Lab, assert_nothing_left, eventually, finish, processes_naming, signal, text,
    wait_for_file,
};
use crate::lifecycle::{WAIT, opened, wait_for_place, waits};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Who {
    Launcher,
    /// The launcher's own child: the bubblewrap that watches the namespace.
    Monitor,
    /// The namespace's first process.
    First,
    /// The launcher's inner half.
    Inner,
}

const ALL: [Who; 4] = [Who::Launcher, Who::Monitor, Who::First, Who::Inner];

fn children(pid: u32) -> Vec<u32> {
    let children = fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"));
    let children = children.unwrap_or_default();
    children
        .split_whitespace()
        .filter_map(|pid| pid.parse().ok())
        .collect()
}

fn find(launcher: u32, who: Who) -> Option<u32> {
    let is_bwrap = |pid: &u32| {
        fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|name| name.trim() == "bwrap")
    };
    let is_inner = |pid: &u32| {
        let line = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        line.split(|b| *b == 0).nth(1) == Some(b"inner")
    };
    let monitor = || children(launcher).into_iter().find(is_bwrap);
    let first = || children(monitor()?).first().copied();
    match who {
        Who::Launcher => Some(launcher),
        Who::Monitor => monitor(),
        Who::First => first(),
        Who::Inner => children(first()?).into_iter().find(is_inner),
    }
}

/// Finds it without a pause, for at most `limit`.
fn sought(launcher: u32, who: Who, limit: Duration) -> Option<u32> {
    let deadline = Instant::now() + limit;
    loop {
        let found = find(launcher, who);
        if found.is_some() || Instant::now() > deadline {
            return found;
        }
    }
}

/// The lab's bubblewrap with `stretch.c` in it, in the way `how` names.
fn stretched(lab: &mut Lab, how: &str) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/e2e/stretch.c");
    let library = lab.root.join("stretch.so");
    let cc = Command::new("cc")
        .args(["-shared", "-fPIC", "-Wall", "-Werror", "-o"])
        .arg(&library)
        .arg(source)
        .arg("-ldl")
        .output()
        .expect("a C compiler, which Rust links with too");
    assert!(cc.status.success(), "{}", text(&cc));
    program(
        lab,
        "bwrap",
        &format!(
            "case \"$*\" in *' inner') export {how}=1 LD_PRELOAD='{}' ;; esac\nexec {BWRAP} \"$@\"",
            library.display()
        ),
    );
}

/// Puts a shell script in the place of the lab's `tool`.
fn program(lab: &mut Lab, tool: &str, script: &str) {
    let at = lab.root.join(format!("lab-{tool}"));
    fs::write(&at, format!("#!/bin/sh\n{script}\n")).expect("a script");
    fs::set_permissions(&at, fs::Permissions::from_mode(0o755)).expect("0755");
    lab.settings["tools"][tool] = serde_json::json!(at);
}

/// A filter that takes half a second to come up, so a session has no mount until then.
fn slow_filter(lab: &mut Lab) {
    let filter = lab.settings["tools"]["gitfilter"].as_str().expect("a path");
    let script = format!("sleep 0.5 </dev/null\nexec '{filter}' \"$@\"");
    program(lab, "gitfilter", &script);
}

/// A filter that, asked to stop, does so only once there is the file this gives: the session it
/// serves then takes as long to end.
fn held_filter(lab: &mut Lab) -> PathBuf {
    let go = lab.root.join("tmp/go");
    let filter = lab.settings["tools"]["gitfilter"].as_str().expect("a path");
    let script = format!(
        "trap : TERM\n'{filter}' \"$@\" <&0 &\nwhile [ ! -e '{}' ]; do sleep 0.05 </dev/null; done\n\
         kill $!\nwait $!",
        go.display()
    );
    program(lab, "gitfilter", &script);
    go
}

fn lock_is_free(lab: &Lab) -> bool {
    let lock = fs::File::options()
        .write(true)
        .open(lab.private.join("lock"));
    lock.is_ok_and(|lock| lock.try_lock().is_ok())
}

/// The folders of the starts that run no turn.
fn asks(lab: &Lab) -> Vec<PathBuf> {
    let entries = fs::read_dir(&lab.private).expect("the launcher's folder");
    let named = entries.flatten().map(|entry| entry.path()).filter(|path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with(launch::asks::PREFIX)
    });
    named.collect()
}

/// A start that runs no turn, with `script` for the provider.
fn asking(lab: &Lab, script: &str) -> Command {
    lab.launch_script(script, &["--version"])
}

/// Bubblewrap's first process waits for its monitor to let it go on, and waits for ever when the
/// monitor ends first. It holds nothing meanwhile that keeps the next start out, and that one ends
/// it.
pub fn stuck_before_it_runs() {
    let session = [Who::Launcher, Who::Monitor]
        .into_iter()
        .flat_map(|who| [(false, who, Signal::KILL), (false, who, Signal::TERM)]);
    let mut wrong = Vec::new();
    for (asks_only, who, sig) in session.chain([(true, Who::Launcher, Signal::KILL)]) {
        let mut lab = waits(3);
        let quick = lab.settings["tools"]["bwrap"].clone();
        stretched(&mut lab, "STRETCH_SLOW");
        let start = |lab: &Lab| match asks_only {
            true => asking(lab, "exit 0"),
            false => lab.launch(&["-c", "exit 0"]),
        };
        let mut left = start(&lab).spawn().expect("the launcher");
        let id = left.id();
        let first = sought(id, Who::First, Duration::from_secs(20)).expect("a namespace");
        std::thread::sleep(Duration::from_millis(200));
        signal(find(id, who).expect("the one to kill"), sig);
        // Its pipes may stay open in what is left, so they are not read.
        let ended = left.wait().expect("wait");
        std::thread::sleep(Duration::from_millis(500));
        let stuck = Path::new(&format!("/proc/{first}")).exists();
        let free = asks_only || lock_is_free(&lab);
        lab.settings["tools"]["bwrap"] = quick;
        let next = start(&lab).spawn().expect("the next launcher");
        let next = finish(next, Duration::from_secs(60));
        println!(
            "  {who:?} {sig:?}, asks only {asks_only}: {ended}, first process left {stuck}, lock \
             free {free}, the next start: {}",
            next.status
        );
        // A launcher that lives ends it itself.
        let killed = (who, sig) == (Who::Launcher, Signal::KILL);
        if !free || (stuck && !killed) || !next.status.success() {
            wrong.push(format!(
                "{who:?} {sig:?}: free {free}, stuck {stuck}, {}",
                text(&next)
            ));
            let _ = kill(first, Signal::KILL);
        }
        assert_nothing_left(&lab);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The launcher killed, and bubblewrap not told: the inner half sees it and ends the session, which
/// takes a while here. The bot's lock stays with it, so no other session starts until it has ended.
pub fn session_keeps_its_lock() {
    let mut lab = waits(120);
    let quick = lab.settings["tools"].clone();
    stretched(&mut lab, "STRETCH_DEAF");
    let go = held_filter(&mut lab);
    let mut first = lab.launch(&["-c", WAIT]).spawn().expect("the launcher");
    wait_for_file(&lab.project.join(".lab-up"), &mut first);
    let inner = find(first.id(), Who::Inner).expect("the inner half");
    signal(first.id(), Signal::KILL);
    let _ = first.wait();

    lab.settings["tools"] = quick;
    let second = lab.launch(&["-c", "exit 0"]).spawn();
    let mut second = second.expect("a second launcher");
    wait_for_place(&lab, &second, 1);
    let kept = !eventually(Duration::from_secs(1), || lock_is_free(&lab));
    let runs = Path::new(&format!("/proc/{inner}")).exists();
    let waits = second.try_wait().expect("wait").is_none();
    fs::write(go, "").expect("go");
    let second = finish(second, Duration::from_secs(60));
    assert!(runs, "control: the first session had ended");
    assert!(kept && waits, "the lock is free beside a session");
    assert!(second.status.success(), "{}", text(&second));
    assert_nothing_left(&lab);
}

/// The same for a start that runs no turn: its folder is not taken for a left one while anything
/// runs over it, and goes with the first start after.
pub fn asks_keeps_its_folder() {
    let mut lab = Lab::new();
    let quick = lab.settings["tools"].clone();
    stretched(&mut lab, "STRETCH_DEAF");
    let go = held_filter(&mut lab);
    let script = r#": >"$HOME/up"; while :; do sleep 0.1; done"#;
    let mut first = asking(&lab, script).spawn().expect("the launcher");
    wait_for_file(&lab.state.join("up"), &mut first);
    let inner = find(first.id(), Who::Inner).expect("the inner half");
    signal(first.id(), Signal::KILL);
    let _ = first.wait();

    lab.settings["tools"] = quick;
    let run = || {
        let start = asking(&lab, "exit 0").spawn().expect("a launcher");
        finish(start, Duration::from_secs(60))
    };
    let beside = run();
    let during = asks(&lab);
    let whole = during.iter().all(|at| at.join("project").is_dir());
    let runs = Path::new(&format!("/proc/{inner}")).exists();
    fs::write(go, "").expect("go");
    assert!(beside.status.success(), "{}", text(&beside));
    assert!(runs, "control: the first start had ended");
    assert!(during.len() == 1 && whole, "taken from one that runs");
    let root = lab.root.to_string_lossy().into_owned();
    let ended = || processes_naming(&root).is_empty();
    assert!(eventually(Duration::from_secs(20), ended), "it runs on");
    assert_eq!(asks(&lab).len(), 1, "no one is there to remove it");
    let after = run();
    assert!(after.status.success(), "{}", text(&after));
    assert_nothing_left(&lab);
}

/// Runs `each` for every number below `rounds`, `at_once` at a time.
fn rounds(rounds: usize, at_once: usize, each: impl Fn(usize) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let run = || {
            loop {
                let n = next.fetch_add(1, Ordering::Relaxed);
                if n >= rounds {
                    break;
                }
                each(n);
            }
        };
        let threads: Vec<_> = (0..at_once).map(|_| scope.spawn(run)).collect();
        for thread in threads {
            thread.join().expect("a round failed");
        }
    });
}

/// Says who it is, `times` over, in the order the host reads.
fn here(times: u32) -> String {
    format!(
        r#"read -r me </proc/sys/kernel/random/uuid; n=0
while [ "$n" -lt {times} ]; do n=$((n + 1)); echo "$me" >>"$P/.lab-here"; sleep 0.02; done"#
    )
}

/// Two of the chain killed at once or one right after the other, from the first moment there is a
/// bubblewrap to well into the session, while another start waits: that one runs, and never beside
/// what is left of the first.
pub fn two_killed() {
    let mut cases = Vec::new();
    for a in ALL {
        for b in ALL.into_iter().filter(|b| *b != a) {
            for sig in [Signal::KILL, Signal::TERM] {
                for (delay, gap) in [(0, 0), (1_000, 1_000), (100_000, 0), (900_000, 1_000)] {
                    cases.push((a, b, sig, delay, gap));
                }
            }
        }
    }
    assert_eq!(cases.len(), 96);
    rounds(cases.len(), 8, |n| {
        let (a, b, sig, delay, gap) = cases[n];
        let what = format!("{a:?}, {b:?} {sig:?} after {delay} us, {gap} us apart");
        let mut lab = waits(30);
        slow_filter(&mut lab);
        let first = lab.launch(&["-c", &here(3000)]).spawn();
        let first = first.expect("the first launcher");
        let lock = lab.private.join("lock");
        let holds = eventually(Duration::from_secs(20), || opened(&first, &lock));
        assert!(holds, "{what}: the first start never took the lock");
        let second = lab.launch(&["-c", &here(15)]).spawn();
        let second = second.expect("the second launcher");
        let id = first.id();
        assert!(sought(id, Who::Monitor, Duration::from_secs(20)).is_some());
        spin(Duration::from_micros(delay));
        // Both found before either is gone.
        let pids = [a, b].map(|who| sought(id, who, Duration::from_secs(5)));
        for pid in pids.into_iter().flatten() {
            let _ = kill(pid, sig);
            spin(Duration::from_micros(gap));
        }
        let ended = [first, second].map(|child| finish(child, Duration::from_secs(60)));
        assert!(ended[1].status.success(), "{what}: {}", text(&ended[1]));
        one_at_a_time(&lab, &what);
        assert_nothing_left(&lab);
    });
}

/// No provider said it is there after another had.
fn one_at_a_time(lab: &Lab, what: &str) {
    let ran = fs::read_to_string(lab.project.join(".lab-here")).unwrap_or_default();
    let mut turns: Vec<&str> = ran.lines().collect();
    turns.dedup();
    let ids: BTreeSet<&&str> = turns.iter().collect();
    assert_eq!(ids.len(), turns.len(), "{what}: two at once: {ran}");
}

fn spin(time: Duration) {
    let from = Instant::now();
    while from.elapsed() < time {}
}

fn kill(pid: u32, sig: Signal) -> bool {
    Pid::from_raw(pid as i32).is_some_and(|pid| kill_process(pid, sig).is_ok())
}

/// How many launchers [`launcher_killed_as_it_starts`] kills.
const KILLS: usize = 1500;

/// The launcher alone killed, at every moment of the first milliseconds of its bubblewrap, over and
/// over for the same few bots: the lock comes free each time, and each bot still starts.
pub fn launcher_killed_as_it_starts() {
    const BOTS: usize = 8;
    let of_one = KILLS.div_ceil(BOTS);
    rounds(BOTS, BOTS, |bot| {
        let lab = waits(20);
        let mut starts: Vec<Child> = Vec::new();
        for n in 0..of_one {
            // Its own: a second at once would show in the file as two in turn.
            let start = lab.launch(&["-c", &here(100)]).spawn();
            let mut start = start.expect("a launcher");
            let id = start.id();
            let there = sought(id, Who::Monitor, Duration::from_secs(30)).is_some();
            assert!(there, "bot {bot}, {n}: the lock was not free");
            spin(Duration::from_micros(((n * BOTS + bot) * 37 % 4000) as u64));
            signal(id, Signal::KILL);
            let _ = start.wait();
            starts.push(start);
        }
        let what = format!("bot {bot}");
        let last = lab.launch(&["-c", &here(5)]).spawn().expect("a launcher");
        let last = finish(last, Duration::from_secs(60));
        assert!(last.status.success(), "{what}: {}", text(&last));
        one_at_a_time(&lab, &what);
        assert_nothing_left(&lab);
        assert!(holders(&lab.mount()).expect("the mounts").is_empty());
    });
    println!("  {} launchers killed", of_one * BOTS);
}

/// The turn an engine wrote before it left is not run once the bot is free: a start that waits sees
/// its standard input closed at the other end, and goes. One that need not wait runs what it was
/// given, whoever has left (`input_ends_cleanly_however_it_ends`).
pub fn engine_leaves_as_it_waits() {
    use std::io::Write;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    // As each kind of engine gives it: a pipe, or a socket that is closed for writing alone.
    let pipe = || {
        let (theirs, ours) = std::io::pipe().expect("a pipe");
        (OwnedFd::from(theirs), OwnedFd::from(ours), false)
    };
    let socket = || {
        let (theirs, ours) = UnixStream::pair().expect("a socket");
        (theirs.into(), ours.into(), true)
    };
    for (what, (theirs, ours, half)) in [("a pipe", pipe()), ("a socket", socket())] {
        let lab = waits(120);
        let mut first = lab.launch(&["-c", WAIT]).spawn().expect("the launcher");
        wait_for_file(&lab.project.join(".lab-up"), &mut first);
        let mut command = lab.launch_script(r#": >"$P/.lab-second"; cat"#, &ENGINE);
        let second = command.stdin(theirs).spawn();
        drop(command);
        let mut second = second.expect("one that waits");
        let mut engine = fs::File::from(ours);
        engine
            .write_all(&lines(&[initialize(), prompt("say ok")]))
            .expect("a turn");
        wait_for_place(&lab, &second, 1);
        std::thread::sleep(Duration::from_millis(300));
        assert!(second.try_wait().expect("wait").is_none(), "{what}: early");
        let kept = half.then(|| {
            let engine = UnixStream::from(OwnedFd::from(engine.try_clone().expect("a copy")));
            engine.shutdown(std::net::Shutdown::Write).expect("half");
            engine
        });
        drop(engine);
        let left = eventually(Duration::from_secs(5), || {
            second.try_wait().is_ok_and(|ended| ended.is_some())
        });
        drop(kept);
        fs::write(lab.project.join(".lab-stop"), "").expect("stop");
        let second = finish(second, Duration::from_secs(60));
        let first = finish(first, Duration::from_secs(60));
        println!("  {what}: {}", second.status);
        assert!(left, "{what}: it waits for no one");
        assert_eq!(second.status.code(), Some(125), "{what}: {}", text(&second));
        assert!(!lab.project.join(".lab-second").exists(), "{what}: it ran");
        assert!(first.status.success(), "{what}: {}", text(&first));
        let told = launch::refused::read(&lab.private.join("refused")).expect("the refusals");
        assert_eq!(told.len(), 1, "{what}: a turn was not run, untold");
        assert_nothing_left(&lab);
    }
}
