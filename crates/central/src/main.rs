//! `foldbots-central`: the central service over one configuration file.
//!
//! ```text
//! foldbots-central --config <absolute path> [--lab [--lab-kill-at <step>]]
//! foldbots-central pair [--config <absolute path>]
//! foldbots-central devices [--config <absolute path>]
//! foldbots-central remove <id> | --all [--config <absolute path>]
//! ```
//!
//! The last three ask the running service. `--store <folder>` in place of `--config` names it by the folder of
//! its store. They are of [`central::run`], so every program that calls it has them.
//!
//! With `--lab`, the bots follow the scripts of [`central::lab`]: those the configuration declares,
//! or, when it has no `bots`, every bot the store has, one that left an earlier list included. A new
//! store then starts with a small space. Without it no engine is
//! attached: the space can be read, and what the owner posts waits in the store. `--lab-kill-at`
//! ends the process with SIGKILL at that step of its work, counted from 1, for the tests of crashes.

use central::engine::{Delivery, Engine, EngineError};
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

/// The configuration, and the step to end at.
struct Lab(PathBuf, Option<u64>);

/// The command line of the lab. None for every other, a wrong one included.
fn lab(given: &[OsString]) -> Option<Lab> {
    let (mut config, mut lab, mut kill_at) = (None, false, None);
    let mut given = given.iter();
    while let Some(arg) = given.next() {
        match arg.to_str()? {
            "--config" => config = Some(PathBuf::from(given.next()?)),
            "--lab" => lab = true,
            "--lab-kill-at" => kill_at = Some(given.next()?.to_str()?.parse().ok()?),
            _ => return None,
        }
    }
    lab.then_some(Lab(config?, kill_at))
}

/// No engine: every delivery waits in the store for one.
struct Nobody;

impl Engine for Nobody {
    async fn deliver(&self, _: Delivery) -> Result<(), EngineError> {
        Err(EngineError)
    }
}

fn main() -> ExitCode {
    let given: Vec<OsString> = std::env::args_os().skip(1).collect();
    if let Some(Lab(config, kill_at)) = lab(&given) {
        return central::lab::run(&config, kill_at);
    }
    let args = std::iter::once("foldbots-central".into()).chain(given);
    central::run(args, async |_| Ok::<_, String>(|_| Nobody))
}
