//! The service stopped with SIGTERM and with SIGKILL while both bots' providers run: what is
//! left, and what the next start does with it. Each bot's provider is a decoy that makes its own
//! ordinary call every 300 ms and writes the outcome where the host reads it.

use std::os::unix::process::CommandExt;
use std::process::{Child, Stdio};
use std::time::Duration;

use rustix::process::Signal;

use crate::world::{
    World, decoy_status, eventually, kill_group, next_decoy_outcome, nonce, processes_naming,
};

fn decoys(world: &World) -> Vec<Child> {
    let mark = format!("decoy-mark-{}", nonce());
    let children: Vec<Child> = world
        .bots
        .iter()
        .map(|bot| {
            bot.command(&["calling-decoy", &bot.name, &mark])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()
                .unwrap()
        })
        .collect();
    for bot in &world.bots {
        assert!(
            eventually(Duration::from_secs(60), || decoy_status(bot).is_some()),
            "{}'s decoy did not start",
            bot.name
        );
    }
    children
}

fn mounts_held(world: &World) -> Vec<bool> {
    world
        .bots
        .iter()
        .map(|bot| {
            !launch::mounts::holders(&bot.private.join("mnt"))
                .unwrap()
                .is_empty()
        })
        .collect()
}

fn lifecycle(signal: Signal) {
    let mut world = World::new(["green", "blue"]);
    let mut children = decoys(&world);
    let before: Vec<String> = world.bots.iter().map(next_decoy_outcome).collect();
    println!(
        "  before: decoys {before:?}, mounts held {:?}",
        mounts_held(&world)
    );
    assert!(before.iter().all(|o| o == "ok"), "{before:?}");

    let status = world.stop_service(signal);
    let sockets: Vec<bool> = world.bots.iter().map(|b| b.socket().exists()).collect();
    let during: Vec<String> = world.bots.iter().map(next_decoy_outcome).collect();
    let held = mounts_held(&world);
    let service_left = processes_naming(&world.config_path().display().to_string());
    println!(
        "  after {signal:?}: status {status}, sockets left {sockets:?}, decoys {during:?}, \
         mounts held {held:?}, service processes left {}",
        service_left.len()
    );
    println!(
        "  run folder: {:?}",
        std::fs::read_dir(world.root.join("run/green"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect::<Vec<_>>()
    );
    assert!(
        during.iter().all(|o| o != "ok"),
        "a bot reached out with no service: {during:?}"
    );
    assert!(
        held.iter().all(|h| *h),
        "a running provider lost its mount: {held:?}"
    );
    assert!(service_left.is_empty(), "{service_left:?}");
    match signal {
        Signal::TERM => {
            assert!(status.success(), "{status}");
            assert!(sockets.iter().all(|s| !s), "{sockets:?}");
        }
        _ => assert!(
            sockets.iter().all(|s| *s),
            "SIGKILL leaves the sockets: {sockets:?}"
        ),
    }

    world.start_service();
    let after: Vec<String> = world.bots.iter().map(next_decoy_outcome).collect();
    println!("  after the next start: decoys {after:?}");
    assert!(after.iter().all(|o| o == "ok"), "{after:?}");

    for child in &mut children {
        kill_group(child.id());
        let _ = child.wait();
    }
    assert!(
        eventually(Duration::from_secs(20), || mounts_held(&world)
            .iter()
            .all(|h| !h)),
        "a mount outlived its launcher"
    );
    let status = world.stop_service(Signal::TERM);
    assert!(status.success());
}

pub fn sigterm() {
    lifecycle(Signal::TERM);
}

pub fn sigkill() {
    lifecycle(Signal::KILL);
}
