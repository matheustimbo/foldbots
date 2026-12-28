//! `foldbots-central`: the central service over one configuration file.
//!
//! ```text
//! foldbots-central --config <absolute path> [--lab [--lab-kill-at <step>] [--lab-link-life <seconds, 1 to 300>] [--lab-tasks <milliseconds>]]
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
//! `--lab-link-life` is how long a link for another device lasts, for the tests that see one end: less
//! than the five minutes of the owner's, or as much. With `--lab-tasks` the service keeps tasks, and each wait of
//! a task is this long: the ones between its tries and the one after the usage limit.

use central::engine::{Delivery, Engine, EngineError};
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

/// The configuration, and what the tests change.
struct Lab(PathBuf, central::lab::Trial);

/// The command line of the lab. None for every other, a wrong one included.
fn lab(given: &[OsString]) -> Option<Lab> {
    let (mut config, mut lab, mut trial) = (None, false, central::lab::Trial::default());
    let mut given = given.iter();
    while let Some(arg) = given.next() {
        match arg.to_str()? {
            "--config" => config = Some(PathBuf::from(given.next()?)),
            "--lab" => lab = true,
            "--lab-kill-at" => trial.kill_at = Some(given.next()?.to_str()?.parse().ok()?),
            "--lab-link-life" => {
                let life = Duration::from_secs(given.next()?.to_str()?.parse().ok()?);
                let longest = central::Limits::default().link_life;
                if life.is_zero() || life > longest {
                    return None;
                }
                trial.link_life = Some(life);
            }
            "--lab-tasks" => {
                let wait = Duration::from_millis(given.next()?.to_str()?.parse().ok()?);
                trial.tasks = (!wait.is_zero()).then_some(wait);
                trial.tasks?;
            }
            _ => return None,
        }
    }
    lab.then_some(Lab(config?, trial))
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
    if let Some(Lab(config, trial)) = lab(&given) {
        return central::lab::run(&config, trial);
    }
    let args = std::iter::once("foldbots-central".into()).chain(given);
    central::run(args, async |_| {
        Ok::<_, String>(central::Prepared::new(|_| Nobody))
    })
}
