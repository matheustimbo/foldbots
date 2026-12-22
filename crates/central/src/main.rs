//! `foldbots-central`: the central service over one configuration file.
//!
//! ```text
//! foldbots-central --config <absolute path> [--lab [--lab-kill-at <step>]]
//! foldbots-central pair --config <absolute path>
//! foldbots-central devices --config <absolute path>
//! foldbots-central remove <id> | --all --config <absolute path>
//! ```
//!
//! The last three ask the running service: see [`central::ask`].
//!
//! With `--lab`, a new store starts with a small seeded space, and the bots follow the scripts of
//! [`central::lab`]. Without it no engine is attached: the space can be read, and what the owner
//! posts waits in the store. `--lab-kill-at` ends the process with SIGKILL at that step of its
//! work, counted from 1, for the tests of crashes.

use central::ask;
use central::engine::{Delivery, Engine, EngineError};
use central::lab::{self, Lab};
use central::{Central, Clock, Config, Limits, Options, Seed, Store, Web, serve};
use std::error::Error;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::signal::unix::{SignalKind, signal};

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

async fn start(args: Args) -> Result<Central, Box<dyn Error>> {
    let config = Config::read(&args.config)?;
    let web = config.web.as_deref();
    let web = web.map(|folder| Web::read(folder, &Limits::default()));
    let web = web.transpose()?;
    let mut store = Store::open(&config.store, Clock::system())?;
    if !store.has_space()? {
        store.seed(&if args.lab {
            lab::seed()?
        } else {
            Seed::empty(config.space, config.machine)
        })?;
    }
    let mut options = Options::new(config.listen);
    options.origins = config.origins;
    options.web = web;
    if let Some(most) = config.stored_bytes {
        options.limits.stored_bytes = most;
    }
    if let Some(at) = args.kill_at {
        let steps = AtomicU64::new(0);
        options.on_step = Some(Box::new(move |_| {
            if steps.fetch_add(1, Ordering::Relaxed) + 1 == at {
                let own = rustix::process::getpid();
                rustix::process::kill_process(own, rustix::process::Signal::KILL).ok();
            }
        }));
    }
    if !args.lab {
        return Ok(serve(store, options, |_| Nobody).await?);
    }
    let pace = Duration::from_millis(if args.kill_at.is_some() { 0 } else { 40 });
    let central = serve(store, options, |reports| Lab::new(reports, pace)).await?;
    let bots: Vec<_> = lab::seed()?.bots.into_iter().map(|b| b.bot_id).collect();
    Lab::wake(&central.reports(), &bots).await;
    Ok(central)
}

async fn run(args: Args) -> Result<(), Box<dyn Error>> {
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut central = start(args).await?;
    println!("listening on ws://{}", central.addr());
    tokio::select! {
        _ = terminate.recv() => {}
        _ = interrupt.recv() => {}
        () = central.failed() => return Err("the core stopped".into()),
    }
    central.stop().await;
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    let given: Vec<OsString> = std::env::args_os().skip(1).collect();
    let usage = || {
        eprintln!("{USAGE}\n{}", ask::USAGE);
        ExitCode::from(2)
    };
    let ran = match ask::asked(&given) {
        Some(None) => return usage(),
        Some(Some(asked)) => asked.run(&mut std::io::stdout()).map_err(Into::into),
        None => match args(given.into_iter()) {
            None => return usage(),
            Some(args) => run(args).await,
        },
    };
    match ran {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("foldbots-central: {e}");
            ExitCode::FAILURE
        }
    }
}
