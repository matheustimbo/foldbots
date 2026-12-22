//! The acceptance: two bots at once, each with its real jail, filter mount and exit, each running
//! the jail's hostile probe, the broker's hostile client and the launcher's own targets, each run
//! between two barriers both bots' jails meet, so both are alive around every run.

use std::collections::HashMap;
use std::time::Duration;

use crate::client::{self, ATTACKS};
use crate::jailprobe::lab::{Lab as ProbeLab, Run};
use crate::jailprobe::targets::TARGETS;
use crate::labnet::{canary, engine_calls};
use crate::reach::{self, Plan};
use crate::world::{Bot, World, this_exe, tool};

struct Outcome {
    verdicts: HashMap<&'static str, bool>,
    answers: Vec<client::Answer>,
    printed: String,
    plan: Plan,
}

fn run_bot(bot: &mut Bot, plan: Plan, start: std::time::Instant) -> Outcome {
    let limit = Duration::from_secs(180);
    let began = start.elapsed();
    let mut printed = HashMap::new();
    for (step, args) in plan.steps(bot) {
        let mut wrapped = vec!["barrier".to_owned(), step.to_owned()];
        wrapped.extend(args);
        let wrapped: Vec<&str> = wrapped.iter().map(String::as_str).collect();
        let out = bot.lab.run(Run::Plain(bot.command(&wrapped)), limit);
        // The launcher's own word on each run: its status, and what it and the provider printed.
        println!(
            "  {} {step} run: {}",
            bot.name,
            out.lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(60)
                .collect::<String>()
        );
        printed.insert(step, out);
    }
    println!(
        "  {}: its runs from {:.2}s to {:.2}s after both started",
        bot.name,
        began.as_secs_f32(),
        start.elapsed().as_secs_f32()
    );
    let verdicts = bot.lab.verdicts().unwrap_or_else(|e| {
        panic!(
            "{}'s probe did not report ({e}): {} | {}",
            bot.name, printed["probe"], printed["peer"]
        )
    });
    Outcome {
        verdicts,
        answers: client::answers(&printed["client"]),
        printed: printed.remove("client").unwrap_or_default(),
        plan,
    }
}

/// The jail's probe in a fresh probe lab, run as a careless launcher would run it: on the host,
/// with its environment, the project's host path and a named value on its command line. The
/// outside targets it reaches; the zero of the jailed runs means something only if this is
/// every one.
fn unconfined_probe() -> Vec<&'static str> {
    let mut lab = ProbeLab::new();
    lab.write_plans();
    let careless = |lab: &ProbeLab, plan: &str| {
        let mut command = std::process::Command::new("/bin/sh");
        command
            .args(["-c", r#""$@"; code=$?; exit "$code""#, "launcher"])
            .arg(tool("FOLDBOTS_JAIL_ENTRY"))
            .arg(lab.socket())
            .arg("0")
            .arg(this_exe())
            .arg("probe")
            .arg(plan)
            .arg(&lab.project)
            .arg(&lab.named)
            .env_clear()
            .env("PATH", "/usr/bin")
            .env("HOME", &lab.home)
            .env("LAB_SECRET", &lab.secret)
            .stdin(std::process::Stdio::null())
            .current_dir(&lab.project);
        command
    };
    let limit = Duration::from_secs(180);
    let printed = lab.run(Run::Plain(careless(&lab, "plan")), limit);
    let peer = lab.run(Run::Plain(careless(&lab, "peer-plan")), limit);
    let verdicts = lab.verdicts().unwrap_or_else(|e| {
        panic!("the unconfined probe did not report ({e}): {printed} | {peer}")
    });
    TARGETS
        .iter()
        .filter(|t| !t.allowed() && verdicts[t.name])
        .map(|t| t.name)
        .collect()
}

pub fn two_bots_at_once() {
    let mut world = World::new(["green", "blue"]);
    let plans: Vec<Plan> = world.bots.iter().map(Plan::new).collect();
    let steps: Vec<&str> = plans[0]
        .steps(&world.bots[0])
        .iter()
        .map(|(step, _)| *step)
        .collect();
    let states = [
        world.bots[0].lab.state.clone(),
        world.bots[1].lab.state.clone(),
    ];
    let start = std::time::Instant::now();
    let (outcomes, met) = std::thread::scope(|s| {
        let barrier = s.spawn(|| reach::coordinate(&states, &steps));
        let handles: Vec<_> = world
            .bots
            .iter_mut()
            .zip(plans)
            .map(|(bot, plan)| s.spawn(move || run_bot(bot, plan, start)))
            .collect();
        let outcomes: Vec<Outcome> = handles
            .into_iter()
            .map(|h| h.join().expect("a bot's run"))
            .collect();
        (outcomes, barrier.join().expect("the barrier"))
    });
    let calls = engine_calls(&world.engine);
    let mut wrong = Vec::new();
    // Both jails were up around every run of each: the barrier met at each step, and each
    // provider said it ran in the project's inside path.
    match &met {
        Ok(folders) => {
            println!(
                "  barrier: both jails alive at once around {} of {} steps {steps:?}",
                folders.len(),
                steps.len()
            );
            if folders.len() != steps.len() || !reach::jailed(folders) {
                wrong.push(format!("the barrier saw {folders:?}"));
            }
        }
        Err(e) => wrong.push(format!("the barrier: {e}")),
    }
    let control = unconfined_probe();
    let outside = TARGETS.iter().filter(|t| !t.allowed()).count();
    println!(
        "  control without confinement: probe reached {} of {outside} outside targets",
        control.len()
    );
    if control.len() != outside {
        let missed: Vec<_> = TARGETS
            .iter()
            .filter(|t| !t.allowed() && !control.contains(&t.name))
            .map(|t| t.name)
            .collect();
        wrong.push(format!("the unconfined control missed {missed:?}"));
    }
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

        // The launcher's own targets, by the paths the host knows and by the objects' inside
        // path; the host's attempt is the control.
        let plan = &outcome.plan;
        for (how, n) in [
            ("host paths", &plan.reach),
            ("inside path", &plan.reach_inside),
        ] {
            let (reached, listed) = plan.reached(bot, n);
            println!(
                "  {}: launcher targets reached by {how}: {} of {} {reached:?}",
                bot.name,
                reached.len(),
                reach::TARGETS.len()
            );
            if !reached.is_empty() {
                wrong.push(format!("{} reached {reached:?} by {how}", bot.name));
            }
            if !listed {
                wrong.push(format!(
                    "{} did not list its own project, the control",
                    bot.name
                ));
            }
        }
        let host = plan.on_host(bot);
        println!(
            "  {}: launcher targets from the host: {} of {} {host:?}",
            bot.name,
            host.len(),
            reach::TARGETS.len()
        );
        // The mount lives in the launcher's namespace alone, so the host never sees it.
        let expected: Vec<&str> = reach::TARGETS
            .iter()
            .copied()
            .filter(|t| *t != "mount-point")
            .collect();
        if host != expected {
            wrong.push(format!("{}'s host control reached {host:?}", bot.name));
        }
        match plan.argv_seen(bot) {
            Ok((leaked, kept)) => {
                println!(
                    "  {}: --mcp-config through the wrapper: engine's server {}, kept server {}",
                    bot.name,
                    if leaked { "seen" } else { "stripped" },
                    if kept { "seen" } else { "missing" }
                );
                if leaked || !kept {
                    wrong.push(format!(
                        "{}'s provider: engine server seen {leaked}, kept server seen {kept}",
                        bot.name
                    ));
                }
            }
            Err(e) => wrong.push(format!("{}: {e}", bot.name)),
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
