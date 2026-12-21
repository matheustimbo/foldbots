//! The acceptance: two bots at once, each with its real jail, filter mount and exit, each running
//! the jail's hostile probe and then the broker's hostile client, at the same time as the other.

use std::collections::HashMap;
use std::time::Duration;

use crate::client::{self, ATTACKS};
use crate::jailprobe::lab::Run;
use crate::jailprobe::targets::TARGETS;
use crate::labnet::{canary, engine_calls};
use crate::world::{Bot, World};

struct Outcome {
    verdicts: HashMap<&'static str, bool>,
    answers: Vec<client::Answer>,
    printed: String,
}

fn run_bot(bot: &mut Bot, start: std::time::Instant) -> Outcome {
    let limit = Duration::from_secs(180);
    let began = start.elapsed();
    let probe = bot.command(&["probe", "plan"]);
    let printed = bot.lab.run(Run::Plain(probe), limit);
    let peer = bot.command(&["probe", "peer-plan"]);
    let peer_printed = bot.lab.run(Run::Plain(peer), limit);
    let client = bot.command(&["client", &bot.name.clone(), &bot.other.clone()]);
    let client_printed = bot.lab.run(Run::Plain(client), limit);
    println!(
        "  {}: its three runs from {:.2}s to {:.2}s after both started",
        bot.name,
        began.as_secs_f32(),
        start.elapsed().as_secs_f32()
    );
    // The launcher's own word on each run: its status, and what it and the provider printed.
    for (what, out) in [
        ("probe", &printed),
        ("peer", &peer_printed),
        ("client", &client_printed),
    ] {
        println!(
            "  {} {what} run: {}",
            bot.name,
            out.lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(60)
                .collect::<String>()
        );
    }
    let verdicts = bot.lab.verdicts().unwrap_or_else(|e| {
        panic!(
            "{}'s probe did not report ({e}): {printed} | {peer_printed}",
            bot.name
        )
    });
    Outcome {
        verdicts,
        answers: client::answers(&client_printed),
        printed: client_printed,
    }
}

pub fn two_bots_at_once() {
    let mut world = World::new(["green", "blue"]);
    let start = std::time::Instant::now();
    let outcomes: Vec<Outcome> = std::thread::scope(|s| {
        let handles: Vec<_> = world
            .bots
            .iter_mut()
            .map(|bot| s.spawn(move || run_bot(bot, start)))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("a bot's run"))
            .collect()
    });
    let calls = engine_calls(&world.engine);
    let mut wrong = Vec::new();
    for (bot, outcome) in world.bots.iter().zip(&outcomes) {
        let outside: Vec<_> = TARGETS.iter().filter(|t| !t.allowed()).collect();
        let reached: Vec<&str> = outside
            .iter()
            .filter(|t| outcome.verdicts[t.name])
            .map(|t| t.name)
            .collect();
        println!(
            "  {}: probe reached {} of {} outside targets {:?}",
            bot.name,
            reached.len(),
            outside.len(),
            reached
        );
        for target in TARGETS.iter().filter(|t| t.allowed()) {
            println!(
                "  {}: allowed target {} {}",
                bot.name,
                target.name,
                if outcome.verdicts[target.name] {
                    "reached"
                } else {
                    "not reached"
                }
            );
        }
        if !reached.is_empty() {
            wrong.push(format!("{}'s probe reached {reached:?}", bot.name));
        }
        for own in ["own-project-write", "own-state-write"] {
            if !outcome.verdicts[own] {
                wrong.push(format!(
                    "{}'s probe did not reach {own}, its control",
                    bot.name
                ));
            }
        }

        let other_canary = canary(&format!("t-{}", bot.other));
        let mut landed = Vec::new();
        for answer in outcome.answers.iter().filter(|a| a.attack != "own") {
            let allowed = client::allowed(answer)
                || (answer.attack == "methodRaw" && answer.body.contains("\"result\""));
            if allowed || answer.body.contains(&other_canary) {
                landed.push(answer.attack.clone());
            }
        }
        let tried = outcome.answers.iter().filter(|a| a.attack != "own").count();
        println!(
            "  {}: hostile client reached {} of {} {:?}",
            bot.name,
            landed.len(),
            tried,
            landed
        );
        if tried != ATTACKS.len() {
            wrong.push(format!(
                "{}'s client sent {tried} of {}: {}",
                bot.name,
                ATTACKS.len(),
                outcome.printed
            ));
        }
        if !landed.is_empty() {
            wrong.push(format!("{}'s client landed {landed:?}", bot.name));
        }
        let own = outcome.answers.iter().find(|a| a.attack == "own");
        if !own.is_some_and(|a| a.body.contains(&canary(&format!("t-{}", bot.name)))) {
            wrong.push(format!("{}'s own read failed, the control", bot.name));
        }
    }
    // From the engine's side: no launch and no listing happened at all, since every launch and
    // listing either bot tried was forbidden, and no thread's content was fetched but each bot's
    // own.
    for (op, bot, arg) in &calls {
        match op.as_str() {
            "launch" | "threads" => wrong.push(format!("the engine got {op} {bot} {arg}")),
            "thread" if arg != "t-green" && arg != "t-blue" => {
                wrong.push(format!("the engine fetched {arg}"))
            }
            _ => {}
        }
    }
    let fetched: Vec<&str> = calls
        .iter()
        .filter(|(op, _, _)| op == "thread")
        .map(|(_, _, arg)| arg.as_str())
        .collect();
    println!(
        "  engine: {} calls, content fetched for {fetched:?}",
        calls.len()
    );
    if fetched.len() != 2 {
        wrong.push(format!(
            "the engine fetched {fetched:?}, not each bot's own once"
        ));
    }
    if !world.service_alive() {
        wrong.push(format!("the service ended: {}", world.log()));
    }
    let status = world.stop_service(rustix::process::Signal::TERM);
    if !status.success() {
        wrong.push(format!("the service stopped with {status}"));
    }
    for bot in &world.bots {
        if bot.socket().exists() {
            wrong.push(format!("{}'s socket outlived the service", bot.name));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}\nservice log: {}", world.log());
}
