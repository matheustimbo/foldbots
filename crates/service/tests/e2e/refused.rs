//! An engine that sends one bot what the launcher refuses, while the other bot runs: the refused
//! run ends and its provider never got the line, the service says why, with the bot's name and
//! no value, and the other bot runs on.

use std::fs;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::process::Stdio;
use std::time::{Duration, Instant};

use launch::input::LONGEST_LINE;

use crate::reach::{initialize, prompt, servers, set_servers};
use crate::world::{
    Bot, ENGINE, World, decoy_status, eventually, kill_group, next_decoy_outcome, nonce,
};

const LIMIT: Duration = Duration::from_secs(60);

/// Opens a session of `bot`'s, sends `line` once the provider has the lines before it, and leaves
/// the engine's end open. Returns the launcher's status and what the provider got.
fn session(bot: &Bot, token: &str, line: String) -> (Option<i32>, String) {
    let n = nonce();
    let mut child = bot
        .command(&["session", &n])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the registered program");
    let mut stdin = child.stdin.take().expect("a pipe");
    let before = [initialize(), set_servers(&servers(token))].map(|line| line + "\n");
    stdin
        .write_all(before.concat().as_bytes())
        .expect("the lines before");
    let got = bot.lab.project.join(format!(".lab-stdin-{n}"));
    let read = || fs::read_to_string(&got).unwrap_or_default();
    let passed = eventually(LIMIT, || read().lines().count() == 2);
    assert!(passed, "the lines before did not pass: {:?}", read());
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all((line + "\n").as_bytes());
        stdin
    });
    let deadline = Instant::now() + LIMIT;
    let status = loop {
        if let Some(status) = child.try_wait().expect("the launcher") {
            break status.code();
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    drop(writer.join().expect("the engine's side"));
    (status, read())
}

pub fn a_refused_run_ends_alone() {
    let mut world = World::new(["green", "blue"]);
    let (green, blue) = (&world.bots[0], &world.bots[1]);
    let mut decoy = blue
        .command(&["calling-decoy", &blue.name, &nonce()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("blue's provider");
    let up = eventually(LIMIT, || decoy_status(blue).is_some());
    assert!(up, "blue's decoy did not start");

    let token = format!("lab-tool-token-{}", nonce());
    let mark = format!("lab-line-{}", nonce());
    let outside = format!(
        r#"{{"type":"control_request","request_id":"{mark}","request":{{"subtype":"mcp_message"}}}}"#
    );
    let cases = [
        ("outside the table", outside, "unknown subtype"),
        (
            "a dropped credential coming back",
            prompt(&format!("{mark} use {token}")),
            "a credential dropped from a tool server list",
        ),
        (
            "enormous",
            prompt(&format!("{mark} {}", "x".repeat(LONGEST_LINE))),
            "larger than its bound",
        ),
        ("not JSON", format!("{mark} {{"), "not valid JSON"),
    ];
    let said = |world: &World| world.log().matches("bot green: its run was ended").count();
    let mut wrong = Vec::new();
    for (what, line, why) in cases {
        let before = said(&world);
        let (status, got) = session(green, &token, line);
        let told = eventually(Duration::from_secs(10), || said(&world) == before + 1);
        let log = world.log();
        let last = log.lines().rfind(|l| l.contains("its run was ended"));
        let other = next_decoy_outcome(blue);
        println!(
            "  {what}: green's launcher ended with {status:?}, its provider got {} lines, blue's \
             next call {other}\n    the service: {}",
            got.lines().count(),
            last.unwrap_or_default()
        );
        if status != Some(launch::inner::INPUT_REFUSED) {
            wrong.push(format!("{what}: status {status:?}"));
        }
        if got.lines().count() != 2 || got.contains(&mark) || got.contains(&token) {
            wrong.push(format!("{what}: the provider got {} bytes", got.len()));
        }
        if !told || !last.is_some_and(|l| l.contains(why)) {
            wrong.push(format!("{what}: the service said {last:?}"));
        }
        if log.contains(&mark) || log.contains(&token) {
            wrong.push(format!("{what}: the service's log holds a value"));
        }
        if other != "ok" {
            wrong.push(format!("{what}: blue's call: {other}"));
        }
    }

    // An argument that is not on the list starts nothing.
    let n = nonce();
    let mut engine = ENGINE.to_vec();
    engine.extend(["--plugin-dir", "/tmp"]);
    let before = said(&world);
    let status = green
        .command_with(&["session", &n], &engine)
        .stderr(Stdio::null())
        .status()
        .expect("the registered program");
    let told = eventually(Duration::from_secs(10), || said(&world) == before + 1);
    let started = green.lab.project.join(format!(".lab-argv-{n}")).exists();
    println!("  an argument off the list: {status}, provider started {started}, told {told}");
    if status.code() != Some(launch::inner::INPUT_REFUSED) || started || !told {
        wrong.push(format!(
            "an argument: {status}, started {started}, told {told}"
        ));
    }

    // And green's next ordinary session runs.
    let again = green
        .command(&["session", &nonce()])
        .stderr(Stdio::null())
        .status()
        .expect("the registered program");
    println!(
        "  green's next session: {again}; blue's next call {}",
        next_decoy_outcome(blue)
    );
    if !again.success() {
        wrong.push(format!("green's next session: {again}"));
    }
    kill_group(decoy.id());
    let _ = decoy.wait();
    let status = world.stop_service(rustix::process::Signal::TERM);
    assert!(status.success(), "the service: {status}");
    assert!(wrong.is_empty(), "{wrong:#?}");
}
