//! A stop signal while the node starts: the start stops, every exit it opened closes, the
//! programs it wrote go, and the service exits. Its own test binary, since it signals its own
//! process, one test at a time.

#![allow(clippy::unwrap_used)]

mod support;

use std::process::ExitCode;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use support::*;

/// Held by the test whose service takes the process's signals.
static SIGNALS: Mutex<()> = Mutex::new(());

/// Runs the service on `lab`'s configuration, sends this process SIGTERM once `reached`, and
/// returns the service's code and how long it took to end. Fails rather than wait on a start that
/// does not honour the signal, after `release`.
fn stopped_once(
    lab: &Lab,
    engine: LabEngine,
    reached: impl Fn() -> bool,
    release: impl Fn(),
) -> (ExitCode, Duration) {
    let path = lab.root.join("node.json");
    let service = std::thread::spawn(move || {
        service::run(&path, |_, _, _| async move { Ok((engine, Vec::new())) })
    });
    assert!(soon(reached), "the start never got there");
    let signalled = Instant::now();
    rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::TERM)
        .unwrap();
    let ended = soon(|| service.is_finished());
    let took = signalled.elapsed();
    release();
    assert!(ended, "the start did not stop on SIGTERM");
    (service.join().unwrap(), took)
}

/// SIGTERM while a bot's git never returns ends the service, and the git with its child.
#[test]
fn sigterm_while_a_bots_git_never_returns_ends_the_service() {
    let _signals = SIGNALS.lock().unwrap_or_else(PoisonError::into_inner);
    let lab = Lab::new();
    let mut a = lab.bot("a");
    lab.hanging_git(&mut a);
    lab.config(&lab.file(vec![a], "http://127.0.0.1:9"));
    let hung = || lab.hung().is_some();
    let alive = std::cell::Cell::new(true);
    let (code, took) = stopped_once(&lab, LabEngine::default(), hung, || {
        let pids = lab.hung().unwrap();
        alive.set(pids.iter().any(|pid| runs(*pid)));
        pids.into_iter().for_each(kill);
    });
    assert_eq!(code, ExitCode::from(143));
    assert!(took < Duration::from_secs(1), "the stop took {took:?}");
    assert!(!alive.get(), "the git or its child outlived the service");
    assert!(!lab.socket("a").exists() && !lab.program("a").exists());
}

/// SIGTERM while the checks wait on a file that never answers ends the service too.
#[test]
fn sigterm_while_a_file_never_answers_ends_the_service() {
    let _signals = SIGNALS.lock().unwrap_or_else(PoisonError::into_inner);
    let lab = Lab::new();
    let mut a = lab.bot("a");
    let fifo = lab.silent_file(&mut a);
    lab.config(&lab.file(vec![a], "http://127.0.0.1:9"));
    // The checks read the FIFO a moment after git, which makes it, has ended.
    let reached = || {
        let made = fifo.exists();
        if made {
            std::thread::sleep(Duration::from_millis(500));
        }
        made
    };
    let (code, _) = stopped_once(&lab, LabEngine::default(), reached, || release(&fifo));
    assert_eq!(code, ExitCode::from(143));
    assert!(!lab.socket("a").exists() && !lab.program("a").exists());
}

#[test]
fn sigterm_while_the_engine_never_answers_stops_the_start() {
    let _signals = SIGNALS.lock().unwrap_or_else(PoisonError::into_inner);
    let lab = Lab::new();
    let engine = LabEngine {
        hang_register: true,
        ..LabEngine::default()
    };
    let path = lab.root.join("node.json");
    let file = lab.file(vec![lab.bot("a"), lab.bot("b")], "http://127.0.0.1:9");
    lab.config(&file);
    let seen = engine.seen.clone();
    let service = std::thread::spawn(move || {
        let started = Instant::now();
        let code = service::run(&path, |_, _, _| async move { Ok((engine, Vec::new())) });
        (code, started.elapsed())
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    while !seen.all().iter().any(|l| l == "register a") {
        assert!(
            Instant::now() < deadline,
            "the start never reached the engine"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    // a's exit is open and its program written; the engine never answers its registration.
    assert!(lab.socket("a").exists() && lab.program("a").exists());
    let signalled = Instant::now();
    rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::TERM)
        .unwrap();
    // A start that does not honour the signal never ends: fail rather than wait on it.
    while !service.is_finished() {
        assert!(
            signalled.elapsed() < Duration::from_secs(10),
            "the start did not stop on SIGTERM"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let (code, _) = service.join().unwrap();
    let took = signalled.elapsed();
    assert_eq!(code, ExitCode::from(143));
    assert!(took < Duration::from_secs(5), "the stop took {took:?}");
    assert!(!lab.socket("a").exists(), "a's socket outlived the stop");
    assert!(!lab.program("a").exists(), "a's program outlived the stop");
    assert!(!lab.root.join("run/a/launch.json").exists());
    assert!(
        !seen.all().iter().any(|l| l == "register b"),
        "{:?}",
        seen.all()
    );
}
