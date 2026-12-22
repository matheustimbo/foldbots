//! The service as a program: one configuration file, one engine, and a stop by signal.

use crate::bots::Bots;
use crate::config::{Config, EngineSection};
use crate::core::OnStep;
use crate::courier::Reports;
use crate::engine::Engine;
use crate::server::{Central, Options, serve};
use crate::space::Seed;
use crate::store::Store;
use crate::{Clock, Limits, Web};
use std::error::Error;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use tokio::signal::unix::{Signal, SignalKind, signal};

pub(crate) type Failure = Box<dyn Error>;

/// What the configuration says to an engine.
#[derive(Clone, Debug)]
pub struct Setup {
    /// The file's `engine` section. This crate does not read it.
    pub section: EngineSection,
    /// The bots the file declares: the only ones the engine will hear of. Empty for a file with no
    /// `bots`, which is refused later when the space has any.
    pub bots: Bots,
}

/// Runs the service until SIGTERM or SIGINT, over the configuration file that `args` name:
/// `<program> --config <absolute path>`, the program's own name first, as
/// [`std::env::args_os`] gives them. It has a runtime of its own, so call it from outside any.
///
/// The engine comes in two steps. `prepare` reads its section and judges it. It runs once the file is
/// judged and before the store is opened, so what it refuses changes nothing. Its error is printed as
/// it is: name what is wrong, and never what a file of a secret holds. **An engine that cannot be
/// reached now is not an error**, since the two may start in any order: prepare it all the same, and
/// have it answer [`EngineError`](crate::engine::EngineError) until it is there. What `prepare` gives
/// is then called with the handle the bots report through, and makes the engine. That call must not
/// wait: work that goes on beside the deliveries belongs in a task it spawns.
///
/// **`prepare` runs before the store is locked**, so it runs in a second process over the same file too,
/// which only then stops. The start can be refused after it for other reasons too: a file that forgot
/// its `bots` gives `prepare` an empty list, and is refused once the store is read. So it must do nothing
/// to what the engine runs, and turn nothing off because a bot is not on the list: read, connect, and
/// no more.
///
/// ```no_run
/// # use central::engine::{Delivery, Engine, EngineError};
/// # struct Mine(central::Reports);
/// # impl Engine for Mine {
/// #     async fn deliver(&self, _: Delivery) -> Result<(), EngineError> { Ok(()) }
/// # }
/// fn main() -> std::process::ExitCode {
///     central::run(std::env::args_os(), async |setup: central::Setup| {
///         let section = setup.section.into_value();
///         if section.is_null() {
///             return Err("the configuration has no `engine` section".to_owned());
///         }
///         Ok(|reports| Mine(reports))
///     })
/// }
/// ```
///
/// It prints where it listens on the standard output, and what went wrong on the standard error.
/// Returns the process's status: 0 after a stop by signal, 2 for arguments it does not know, 1 for
/// anything else.
pub fn run<E, M, W>(
    args: impl IntoIterator<Item = OsString>,
    prepare: impl AsyncFnOnce(Setup) -> Result<M, W>,
) -> ExitCode
where
    E: Engine,
    M: FnOnce(Reports) -> E,
    W: Into<Failure>,
{
    let mut args = args.into_iter();
    let name = args.next().unwrap_or_default();
    let (Some(flag), Some(path), None) = (args.next(), args.next(), args.next()) else {
        return usage(&name);
    };
    if flag != "--config" {
        return usage(&name);
    }
    in_runtime(async {
        let mut told = Told::listen()?;
        let config = Config::read(&PathBuf::from(path))?;
        let bots = config.bots.clone().unwrap_or_default();
        let section = config.engine.clone();
        let make = tokio::select! {
            made = prepare(Setup { section, bots }) => made.map_err(Into::into)?,
            () = told.wait() => return Ok(()),
        };
        let central = start(config, None, None, make).await.map_err(|e| {
            // The one program that has the flag, and it gives this name.
            if e.is::<NoList>() && name == "foldbots-central" {
                format!("{e}. A space the lab made goes on with `--lab`").into()
            } else {
                e
            }
        })?;
        until_told(central, told).await
    })
}

fn usage(name: &OsString) -> ExitCode {
    let name = PathBuf::from(name);
    let name = name.file_name().unwrap_or_default().to_string_lossy();
    eprintln!("usage: {name} --config <absolute path>");
    ExitCode::from(2)
}

pub(crate) fn in_runtime(work: impl Future<Output = Result<(), Failure>>) -> ExitCode {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build();
    match runtime
        .map_err(Failure::from)
        .and_then(|runtime| runtime.block_on(work))
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("foldbots-central: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The signals that stop the program, heard from here on.
pub(crate) struct Told {
    terminate: Signal,
    interrupt: Signal,
}

impl Told {
    pub fn listen() -> io::Result<Self> {
        Ok(Self {
            terminate: signal(SignalKind::terminate())?,
            interrupt: signal(SignalKind::interrupt())?,
        })
    }

    async fn wait(&mut self) {
        tokio::select! {
            _ = self.terminate.recv() => {}
            _ = self.interrupt.recv() => {}
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error(
    "the configuration has no `bots`, and the space has bots: put the list back. To let every one of them go, write `\"bots\": []`: they are paused, and keep their history"
)]
struct NoList;

/// Starts the service the configuration asks for. A new store starts as `seed`, or empty. With a
/// `seed`, a configuration without `bots` leaves those of the space as they are. Without one it is
/// refused when the space has any: a list that was forgotten must not pause them all.
pub(crate) async fn start<E: Engine>(
    mut config: Config,
    seed: Option<Seed>,
    on_step: Option<OnStep>,
    engine: impl FnOnce(Reports) -> E,
) -> Result<Central, Failure> {
    let web = config.web.as_deref();
    let web = web.map(|folder| Web::read(folder, &Limits::default()));
    let web = web.transpose()?;
    let mut store = Store::open(&config.store, Clock::system())?;
    if config.bots.is_none() && seed.is_none() {
        if store.has_bots()? {
            return Err(NoList.into());
        }
        config.bots = Some(Bots::default());
    }
    if !store.has_space()? {
        let empty = || Seed::empty(config.space, config.machine);
        store.seed(&seed.unwrap_or_else(empty))?;
    }
    let mut options = Options::new(config.listen);
    options.origins = config.origins;
    options.web = web;
    options.bots = config.bots;
    options.on_step = on_step;
    if let Some(most) = config.stored_bytes {
        options.limits.stored_bytes = most;
    }
    Ok(serve(store, options, engine).await?)
}

/// Says where the service listens, and serves until a signal says to stop.
pub(crate) async fn until_told(mut central: Central, mut told: Told) -> Result<(), Failure> {
    println!("listening on ws://{}", central.addr());
    tokio::select! {
        () = told.wait() => {}
        () = central.failed() => return Err("the core stopped".into()),
    }
    central.stop().await;
    Ok(())
}
