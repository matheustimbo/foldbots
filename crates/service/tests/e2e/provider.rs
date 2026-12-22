//! One real provider turn in each of two bots, local only: the provider binary named by
//! `FOLDBOTS_NODE_PROVIDER`, through the launcher and the exit, against the lab model upstream,
//! with no credential anywhere. Prints what reached the upstream: each call's method, path,
//! header names, `anthropic-beta` and `anthropic-version` values, and the exit's refusals.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use crate::jailprobe::lab::Run;
use crate::world::World;

/// The key the lab's configuration hands the exit, as `World` writes it.
const LAB_KEY: &str = "lab-key-not-a-credential";

pub fn real_provider() {
    let provider = std::env::var_os("FOLDBOTS_NODE_PROVIDER")
        .map(PathBuf::from)
        .expect("FOLDBOTS_NODE_PROVIDER names the provider binary to run");
    let mut world = World::running(["green", "blue"], provider);
    let limit = Duration::from_secs(120);
    let mut printed = Vec::new();
    std::thread::scope(|s| {
        let runs: Vec<_> = world
            .bots
            .iter_mut()
            .map(|bot| {
                s.spawn(move || {
                    let turn = bot.command(&[
                        "-p",
                        "Reply with the word ok.",
                        "--max-turns",
                        "1",
                        "--output-format",
                        "json",
                    ]);
                    (bot.name.clone(), bot.lab.run(Run::Plain(turn), limit))
                })
            })
            .collect();
        for run in runs {
            printed.push(run.join().expect("a bot's run"));
        }
    });
    let status = world.stop_service(rustix::process::Signal::TERM);
    let log = world.log();

    for (bot, out) in &printed {
        let result = out
            .find('{')
            .and_then(|i| serde_json::from_str::<Value>(out[i..].lines().next()?).ok());
        println!(
            "  {bot}: {}; result {:?}, is_error {:?}",
            out.split(';').next().unwrap_or_default(),
            result.as_ref().map(|r| r["result"].clone()),
            result.as_ref().map(|r| r["is_error"].clone())
        );
    }
    let calls = world.upstream.all();
    println!("  upstream: {} calls", calls.len());
    let mut keys_ok = true;
    for call in &calls {
        let headers = call["headers"].as_array().cloned().unwrap_or_default();
        let value = |name: &str| {
            headers
                .iter()
                .filter(|h| h[0] == name)
                .map(|h| h[1].as_str().unwrap_or_default().to_owned())
                .collect::<Vec<_>>()
        };
        keys_ok &= value("x-api-key") == [LAB_KEY] && value("authorization").is_empty();
        let names: BTreeSet<&str> = headers.iter().filter_map(|h| h[0].as_str()).collect();
        let body: Value =
            serde_json::from_str(call["body"].as_str().unwrap_or_default()).unwrap_or_default();
        println!(
            "    {} {} model {} stream {} beta {:?} version {:?}\n      headers {:?}",
            call["method"].as_str().unwrap_or_default(),
            call["path"].as_str().unwrap_or_default(),
            body["model"],
            body["stream"],
            value("anthropic-beta"),
            value("anthropic-version"),
            names
        );
    }
    for line in log.lines().filter(|l| l.contains("the exit refused")) {
        println!("  {line}");
    }

    assert!(status.success(), "the service: {status}\n{log}");
    // The exit replaced the provider's placeholder with the host's key on every call.
    assert!(
        keys_ok,
        "a call reached the upstream without the host's key alone"
    );
    for (bot, out) in &printed {
        assert!(out.starts_with("exit status: 0"), "{bot}: {out}");
    }
    let turns = calls
        .iter()
        .filter(|c| {
            c["method"] == "POST"
                && c["path"]
                    .as_str()
                    .is_some_and(|p| p.starts_with("/v1/messages") && !p.contains("count_tokens"))
        })
        .count();
    assert!(turns >= 2, "fewer model calls than bots: {turns}");
}
