//! One real provider turn in each of two bots, local only: the provider binary named by
//! `FOLDBOTS_NODE_PROVIDER`, through the launcher and the exit, against the lab model upstream,
//! with no credential anywhere. The turn is asked for as an engine asks, in JSON lines, after its
//! tool servers. Prints what reached the upstream: each call's method, path,
//! header names, `anthropic-beta` and `anthropic-version` values, and the exit's refusals.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use crate::jailprobe::lab::Run;
use crate::reach::{initialize, prompt, servers, set_servers};
use crate::world::World;

/// The key the lab's configuration hands the exit, as `World` writes it.
const LAB_KEY: &str = "lab-key-not-a-credential";

/// What every tool server of the lab engine holds.
const TOKEN: &str = "lab-tool-token-of-the-real-provider-run";

pub fn real_provider() {
    let provider = std::env::var_os("FOLDBOTS_NODE_PROVIDER")
        .map(PathBuf::from)
        .expect("FOLDBOTS_NODE_PROVIDER names the provider binary to run");
    let mut world = World::running(["green", "blue"], Some(provider));
    let limit = Duration::from_secs(120);
    let mut printed = Vec::new();
    std::thread::scope(|s| {
        let runs: Vec<_> = world
            .bots
            .iter_mut()
            .map(|bot| {
                s.spawn(move || {
                    let input = bot.lab.root.join("engine-input");
                    let lines = [
                        initialize(),
                        set_servers(&servers(TOKEN)),
                        prompt("Reply with the word ok."),
                    ];
                    std::fs::write(&input, lines.map(|line| line + "\n").concat()).unwrap();
                    let mut turn = bot.started(&[
                        "--output-format",
                        "stream-json",
                        "--verbose",
                        "--input-format",
                        "stream-json",
                        "--permission-prompt-tool",
                        "stdio",
                        "--setting-sources=user,project,local",
                        "--permission-mode",
                        "default",
                    ]);
                    turn.stdin(std::fs::File::open(&input).unwrap());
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
        // Its lines, the first after the run's status.
        let said: Vec<Value> = out
            .lines()
            .filter_map(|line| serde_json::from_str(&line[line.find('{')?..]).ok())
            .collect();
        let result = said.iter().find(|line| line["type"] == "result");
        let started = said.iter().find(|line| line["subtype"] == "init");
        println!(
            "  {bot}: tool servers {}",
            started.map_or(Value::Null, |line| line["mcp_servers"].clone())
        );
        assert!(
            !out.contains(TOKEN),
            "{bot}'s provider printed the engine's token"
        );
        println!(
            "  {bot}: {}; result {:?}, is_error {:?}",
            out.split(';').next().unwrap_or_default(),
            result.map(|r| r["result"].clone()),
            result.map(|r| r["is_error"].clone())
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
