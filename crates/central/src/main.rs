//! `foldbots-central`: the central service over one configuration file.
//!
//! ```text
//! foldbots-central --config <absolute path> [--lab [--lab-kill-at <step>]]
//! ```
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

const USAGE: &str =
    "usage: foldbots-central --config <absolute path> [--lab [--lab-kill-at <step>]]";

struct Args {
    config: PathBuf,
    lab: bool,
    kill_at: Option<u64>,
}

fn args(mut given: impl Iterator<Item = OsString>) -> Option<Args> {
    let (mut config, mut lab, mut kill_at) = (None, false, None);
    while let Some(arg) = given.next() {
        match arg.to_str()? {
            "--config" => config = Some(PathBuf::from(given.next()?)),
            "--lab" => lab = true,
            "--lab-kill-at" => kill_at = Some(given.next()?.to_str()?.parse().ok()?),
            _ => return None,
        }
    }
    (lab || kill_at.is_none()).then_some(Args {
        config: config?,
        lab,
        kill_at,
    })
}

/// No engine: every delivery waits in the store for one.
struct Nobody;

impl Engine for Nobody {
    async fn deliver(&self, _: Delivery) -> Result<(), EngineError> {
        Err(EngineError)
    }
}

fn main() -> ExitCode {
    let Some(args) = args(std::env::args_os().skip(1)) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if args.lab {
        return central::lab::run(&args.config, args.kill_at);
    }
    let args = [
        "foldbots-central".into(),
        "--config".into(),
        args.config.into(),
    ];
    central::run(args, async |_| Ok::<_, String>(|_| Nobody))
}
