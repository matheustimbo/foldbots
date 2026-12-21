//! A stop signal while the node starts: the start stops, every exit it opened closes, the
//! programs it wrote go, and the service exits. Its own test binary, since it signals its own
//! process.

#![allow(clippy::unwrap_used)]

mod support;

use std::process::ExitCode;
use std::time::{Duration, Instant};

use support::*;

#[test]
fn sigterm_while_the_engine_never_answers_stops_the_start() {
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
        let code = service::run(&path, |_, _, _| async move { Ok(engine) });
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
