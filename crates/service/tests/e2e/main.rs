//! The node service end to end, with two bots at once: the real service process, and for each
//! bot a real exit, a real `.git` filter mount and a real jail, started through the program the
//! service registered with a lab engine, as an engine would. A lab engine and a lab model
//! upstream on loopback record what reaches them. The host judges.
//!
//! This binary is also the service (`serve CONFIG ENGINE`, and `serve-app CONFIG ENGINE`, which
//! takes the steps of a bot from the app on its input), with the lab engine, and the
//! providers: the jail's probe (`probe PLAN`), the broker's hostile client (`client ME OTHER`),
//! a peek at the other bot (`peek PLAN`), a provider that keeps calling (`calling-decoy BOT
//! MARK`), the launcher's targets (`reach`), a record of what it gets (`session`), a provider that calls
//! the model (`model-calls NAME`) and a barrier
//! around any of them (`barrier STEP ...`), a bot that writes and commits (`works`),
//! the service's verdict on a configuration
//! (`load-config PATH`), and its answers in a mount namespace (`lists CONFIG ENGINE TIMES QUESTION ...`). It needs FUSE, bubblewrap
//! and unprivileged user namespaces, so it runs only when asked: `mise run node`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod bound;
mod client;
mod comes;
mod folder;
mod jailprobe;
mod labnet;
mod lifecycle;
mod login;
mod peek;
mod provider;
mod reach;
mod refused;
mod two;
mod world;

use std::time::Instant;

// The jail's probe lab names its targets and its mutations from the crate's root.
use jailprobe::{mutations, targets};

const TESTS: &[(&str, fn())] = &[
    ("two_bots_at_once", two::two_bots_at_once),
    (
        "one_bot_cannot_see_the_others",
        peek::one_bot_cannot_see_the_others,
    ),
    (
        "first_launch_after_a_commit",
        lifecycle::first_launch_after_a_commit,
    ),
    (
        "a_third_bot_comes_and_goes",
        comes::a_third_bot_comes_and_goes,
    ),
    (
        "a_bot_works_in_a_folder_of_the_home",
        folder::a_bot_works_in_a_folder_of_the_home,
    ),
    (
        "a_mount_is_in_no_list_and_is_no_bots",
        folder::a_mount_is_in_no_list_and_is_no_bots,
    ),
    ("lifecycle_sigterm", lifecycle::sigterm),
    ("lifecycle_sigkill", lifecycle::sigkill),
    (
        "a_refused_run_ends_alone",
        refused::a_refused_run_ends_alone,
    ),
    (
        "one_bot_on_the_owners_login",
        login::one_bot_on_the_owners_login,
    ),
    (
        "a_hard_core_limit_of_0_refuses_the_login_alone",
        login::a_hard_core_limit_of_0_refuses_the_login_alone,
    ),
    ("binds_are_judged_on_disk", bound::binds_are_judged_on_disk),
    ("real_provider", provider::real_provider),
];

/// Runs only when named in full, with `FOLDBOTS_NODE_PROVIDER` set.
const EXPLICIT: &str = "real_provider";

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("serve") => {
            let engine = labnet::RemoteEngine {
                addr: args[2].parse().expect("the lab engine's address"),
            };
            // The service's own exit code, whatever it is.
            return service::run(std::path::Path::new(&args[1]), |_, _, _, _| async move {
                Ok((engine, Vec::new()))
            });
        }
        Some("serve-app") => comes::serve(&args[1..]),
        Some("probe") => {
            if let Err(error) = jailprobe::probe::run(std::path::Path::new(&args[1])) {
                eprintln!("probe: {error}");
                std::process::exit(1);
            }
        }
        Some("client") => client::run(&args[1..]),
        Some("peek") => peek::run(&args[1..]),
        // The jail's probe lab starts its host decoys as `decoy ...`.
        Some("decoy") => loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
        },
        Some("calling-decoy") => world::decoy(&args[1..]),
        Some("reach") => reach::run(&args[1..]),
        Some("session") => reach::session(&args[1..]),
        Some("model-calls") => login::provider(&args[1]),
        Some("barrier") => reach::barrier(&args[1..]),
        Some("works") => folder::works(),
        Some("lists") => folder::lists(&args[1..]),
        Some("load-config") => bound::load(&args[1..]),
        _ => {
            let filters: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
            // The real provider's run is only ever run by its full name.
            let chosen: Vec<&str> = TESTS
                .iter()
                .map(|(n, _)| *n)
                .filter(|n| match *n {
                    EXPLICIT => filters.iter().any(|f| f.as_str() == EXPLICIT),
                    _ => filters.is_empty() || filters.iter().any(|f| n.contains(f.as_str())),
                })
                .collect();
            if args.iter().any(|a| a == "--list") {
                for name in chosen {
                    println!("{name}: test");
                }
            } else if args.iter().any(|a| a == "--ignored") {
                in_lab_keyring(&args);
                jailprobe::tty::take().unwrap_or_else(|e| panic!("{e}"));
                run_tests(&chosen);
            } else {
                println!("test e2e ... ignored, needs FUSE and bubblewrap: mise run node");
                println!("test result: ok. 0 passed; 0 failed; 1 ignored");
            }
        }
    }
    std::process::ExitCode::SUCCESS
}

/// Runs the suite in a new anonymous session keyring, as the jail's probe does.
fn in_lab_keyring(args: &[String]) {
    use std::os::unix::process::CommandExt;
    let flag = jailprobe::lab::IN_LAB_KEYRING;
    if std::env::var(flag).as_deref() == Ok("1") {
        return;
    }
    let error = std::process::Command::new("/usr/bin/keyctl")
        .args(["session", "-"])
        .arg(std::env::current_exe().expect("this test's own path"))
        .args(args)
        .env(flag, "1")
        .exec();
    panic!("cannot start a lab session keyring: {error}. Install keyutils");
}

fn run_tests(chosen: &[&str]) {
    let mut failed = Vec::new();
    for name in chosen {
        let started = Instant::now();
        println!("test {name} ...");
        let (_, run) = TESTS.iter().find(|(n, _)| n == name).unwrap();
        let outcome = std::panic::catch_unwind(run);
        let took = started.elapsed().as_secs_f32();
        if outcome.is_ok() {
            println!("test {name} ... ok ({took:.1}s)");
        } else {
            println!("test {name} ... FAILED ({took:.1}s)");
            failed.push(*name);
        }
    }
    if let Some(left) = world::leftovers() {
        println!("leftovers: {left}");
        failed.push("leftovers");
    }
    if failed.is_empty() {
        println!("test result: ok. {} passed; 0 failed", chosen.len());
    } else {
        println!(
            "test result: FAILED. {} passed; {} failed: {}",
            chosen.len().saturating_sub(failed.len()),
            failed.len(),
            failed.join(", ")
        );
        std::process::exit(1);
    }
}
