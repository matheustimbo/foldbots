//! One real provider turn in each of two bots, local only: the provider binary named by
//! `FOLDBOTS_NODE_PROVIDER`, through the launcher and the exit, against the lab model upstream,
//! with no credential anywhere: the first bot is on a made-up login, the other on the lab's key.
//! The turn is asked for as an engine asks, in JSON lines, after its tool servers, and names its
//! bot, so a call that holds it is known for that bot's whatever credential it carries. Prints what
//! reached the upstream: each call's method, path, header names, `anthropic-beta` and
//! `anthropic-version` values, and the exit's refusals.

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

/// What only `bot`'s turn says.
fn mark(bot: &str) -> String {
    format!("turn-of-{bot}")
}

pub fn real_provider() {
    let provider = std::env::var_os("FOLDBOTS_NODE_PROVIDER")
        .map(PathBuf::from)
        .expect("FOLDBOTS_NODE_PROVIDER names the provider binary to run");
    let mut world = World::on_login(["green", "blue"], Some(provider));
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
                        prompt(&format!("Reply with the word ok. {}", mark(&bot.name))),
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
    let login = world.login.as_ref().expect("a login");
    let on_login = format!("Bearer {}", login.access);
    let mut keys_ok = true;
    let mut turns = [0, 0];
    for call in &calls {
        let headers = call["headers"].as_array().cloned().unwrap_or_default();
        let value = |name: &str| {
            headers
                .iter()
                .filter(|h| h[0] == name)
                .map(|h| h[1].as_str().unwrap_or_default().to_owned())
                .collect::<Vec<_>>()
        };
        let text = call["body"].as_str().unwrap_or_default();
        let of: Vec<usize> = (0..printed.len())
            .filter(|bot| text.contains(&mark(&printed[*bot].0)))
            .collect();
        let paid_by = match (&value("authorization")[..], &value("x-api-key")[..]) {
            ([bearer], []) if *bearer == on_login => Some(0),
            ([], [key]) if key == LAB_KEY => Some(1),
            _ => None,
        };
        keys_ok &= paid_by.is_some() && of.iter().all(|bot| Some(*bot) == paid_by);
        if let ([bot], true) = (&of[..], is_turn(call)) {
            turns[*bot] += 1;
        }
        let names: BTreeSet<&str> = headers.iter().filter_map(|h| h[0].as_str()).collect();
        let body: Value = serde_json::from_str(text).unwrap_or_default();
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
    // On the login the provider's own token passed. The other's placeholder became the host's key.
    assert!(
        keys_ok,
        "a call reached the upstream with neither the login's token alone nor the host's key \
         alone, or with the other bot's"
    );
    for (bot, out) in &printed {
        assert!(out.starts_with("exit status: 0"), "{bot}: {out}");
    }
    assert!(
        turns.iter().all(|n| *n > 0),
        "a bot with no turn: {turns:?}"
    );
    for (bot, out) in &printed {
        for token in [&login.access, &login.refresh] {
            assert!(!out.contains(token), "{bot}'s provider printed a token");
        }
    }
    assert_eq!(crate::login::told_outside(&world, login), [] as [String; 0]);
}

fn is_turn(call: &Value) -> bool {
    call["method"] == "POST"
        && call["path"]
            .as_str()
            .is_some_and(|p| p.starts_with("/v1/messages") && !p.contains("count_tokens"))
}
