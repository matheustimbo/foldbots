//! The service as a program: one configuration file, one engine, and a stop by signal.

use crate::ask;
use crate::bots::Bots;
use crate::config::{Config, EngineSection};
use crate::courier::Reports;
use crate::engine::Engine;
use crate::node::{Node, NodeAt};
use crate::server::{Central, Options, ServeError, serve_on};
use crate::space::Seed;
use crate::store::Place;
use crate::{Clock, Limits, UpdateFiles, Web, control, own, running};
use nix::sys::signal::{SigSet, SigmaskHow, Signal as Blocked};
use std::error::Error;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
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

/// What `prepare` of [`run`] gives back.
pub struct Prepared<M> {
    /// Makes the engine, from the handle the bots report through.
    pub engine: M,
    /// The node service of this computer, when it takes bots of the app. Without one the service makes no
    /// bot, and lists no ability.
    pub node: Option<NodeAt>,
    /// The engine says of each turn what [`Options::tasks`] asks for, so the service keeps tasks.
    pub tasks: bool,
}

impl<M> Prepared<M> {
    /// An engine whose bots are all written by hand, and which says nothing of turns.
    pub fn new(engine: M) -> Self {
        Self {
            engine,
            node: None,
            tasks: false,
        }
    }
}

/// Runs the service until SIGTERM or SIGINT, over the configuration file that `args` name:
/// `<program> --config <absolute path>`, the program's own name first, as
/// [`std::env::args_os`] gives them. It has a runtime of its own, so call it from outside any.
/// Call it before any other thread exists: with threads already running, the instant in which a stop is lost is
/// only narrower. Both signals are heard when the parent did not start the program with them blocked.
///
/// `args` may name one of the owner's commands instead: `<program> pair`, `<program> devices`, and
/// `<program> remove <id>` or `--all`, each with the same `--config`, with `--store` and the folder of the
/// service's store, or with neither to find the one service that runs. It asks that service, says what it answered, and is done, without `prepare`. What they print
/// names the program as `args` do.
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
///         Ok(central::Prepared::new(|reports| Mine(reports)))
///     })
/// }
/// ```
///
/// It prints where it listens on the standard output, and what went wrong on the standard error.
/// Returns the process's status: 0 after a stop by signal, 2 for arguments it does not know, 1 for
/// anything else.
pub fn run<E, M, W>(
    args: impl IntoIterator<Item = OsString>,
    prepare: impl AsyncFnOnce(Setup) -> Result<Prepared<M>, W>,
) -> ExitCode
where
    E: Engine,
    M: FnOnce(Reports) -> E,
    W: Into<Failure>,
{
    let mut args = args.into_iter();
    let name = args.next().unwrap_or_default();
    let given: Vec<OsString> = args.collect();
    let program = Path::new(&name).file_name().unwrap_or_default();
    let program = program.to_string_lossy();
    // The one program that has the flag, and it gives this name.
    let has_lab = name == LAB_PROGRAM;
    let path = match (ask::asked(&program, &given), &given[..]) {
        (Some(Some(asked)), _) => return command(&asked, &program),
        (None, [flag, path]) if flag == "--config" => PathBuf::from(path),
        _ => return usage(&program, has_lab),
    };
    in_runtime(async |mut told: Told| {
        let config = Config::read(&path)?;
        let bots = config.bots.clone().unwrap_or_default();
        let section = config.engine.clone();
        let Prepared {
            engine,
            node,
            tasks,
        } = tokio::select! {
            made = prepare(Setup { section, bots }) => made.map_err(Into::into)?,
            () = told.wait() => return Ok(()),
        };
        let node = node.map(|node| Ok::<_, Failure>((node, folder_of_this_program()?)));
        let node = node.transpose()?;
        // As the owner named them: a link on the way is told to the node too.
        let named = [
            Some(config.store.clone()),
            Some(path.clone()),
            config.web.clone(),
            config.update.as_ref().map(|update| update.folder.clone()),
        ];
        let of_engine = |options: &mut Options, store: &Path| {
            options.tasks = tasks;
            if let Some((node, programs)) = node {
                let mut named: Vec<PathBuf> = named.into_iter().flatten().collect();
                named.push(store.to_owned());
                let own = own::places(&named, &programs, &node.home);
                options.computer = Arc::new(Node::new(node, own));
            }
        };
        let started = start(config, None, of_engine, engine);
        let (central, folder) = started.await.map_err(|e| {
            if e.is::<NoList>() && has_lab {
                format!("{e}. A space the lab made goes on with `--lab`").into()
            } else {
                e
            }
        })?;
        until_told(central, told, &path, &folder).await
    })
}

fn folder_of_this_program() -> Result<PathBuf, Failure> {
    let program = std::env::current_exe().map_err(|e| {
        format!(
            "this program cannot tell which folder it is in, and so cannot keep the bots of the app out of \
             it: {e}. Start it where /proc is mounted"
        )
    })?;
    Ok(program.parent().unwrap_or(&program).to_owned())
}

const LAB_PROGRAM: &str = "foldbots-central";

fn usage(program: &str, has_lab: bool) -> ExitCode {
    let lab = if has_lab {
        " [--lab [--lab-kill-at <step>] [--lab-link-life <seconds, 1 to 300>] [--lab-tasks <milliseconds>]]"
    } else {
        ""
    };
    eprintln!("usage: {program} --config <absolute path>{lab}");
    for command in ask::USAGE {
        eprintln!("       {program} {command} --config <absolute path>");
    }
    eprintln!("The last three find a service that runs by themselves, without `--config`.");
    eprintln!(
        "With `--store <folder>` in its place they ask the one whose store is in that folder"
    );
    ExitCode::from(2)
}

fn command(asked: &ask::Asked, program: &str) -> ExitCode {
    match asked.run(&mut io::stdout()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{program}: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Runs `work` to its end. The signals that stop the program are heard before anything else begins.
pub(crate) fn in_runtime(work: impl AsyncFnOnce(Told) -> Result<(), Failure>) -> ExitCode {
    let ran = Told::listen().map_err(Failure::from).and_then(|told| {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?;
        runtime.block_on(work(told))
    });
    match ran {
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
    /// Call it before the runtime of the program is there. `signal` first takes the signal from the kernel
    /// and then makes its listener. A signal that comes between the two waits for a runtime to announce it,
    /// so one whose threads already run would announce it to no one, and the program would never stop.
    /// The runtime made here runs nothing, and only lets `signal` be called.
    ///
    /// The library under `signal` has an instant of its own: the kernel already hands it the signal, and it does
    /// not know yet whom to tell, so it drops it. The two signals are held back until both have their listeners,
    /// and one that came meanwhile is then heard. No other thread runs yet that could take it, and the mask is
    /// again as it was before any thread or program is started that would inherit it.
    fn listen() -> io::Result<Self> {
        let held = SigSet::from_iter([Blocked::SIGTERM, Blocked::SIGINT]);
        let before = held.thread_swap_mask(SigmaskHow::SIG_BLOCK)?;
        let told = Self::register();
        before.thread_set_mask()?;
        told
    }

    fn register() -> io::Result<Self> {
        let idle = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .build()?;
        let _inside = idle.enter();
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
///
/// The control socket comes between the lock on the store's folder and the store's file. So a second
/// process hears of the store, and a socket that cannot be had leaves the file as it was.
///
/// `change` has the last word on the options but for what the configuration says. It is given the store's
/// folder, with no link in its path.
///
/// It gives the store's folder too, with no link in its path.
pub(crate) async fn start<E: Engine>(
    mut config: Config,
    seed: Option<Seed>,
    change: impl FnOnce(&mut Options, &Path),
    engine: impl FnOnce(Reports) -> E,
) -> Result<(Central, PathBuf), Failure> {
    let web = config.web.as_deref();
    let web = web.map(|folder| Web::read(folder, &Limits::default()));
    let web = web.transpose()?;
    let place = Place::take(&config.store)?;
    let folder = place.folder.clone();
    let socket = control::Socket::bind(&folder).map_err(ServeError::from)?;
    let mut store = place.open(Clock::system())?;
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
    options.web = web;
    options.address = config.address;
    options.bots = config.bots;
    if let Some(update) = config.update {
        options.updater = Some(Box::new(UpdateFiles::new(update.folder)));
    }
    change(&mut options, &folder);
    if let Some(most) = config.stored_bytes {
        options.limits.stored_bytes = most;
    }
    Ok((serve_on(socket, store, options, engine).await?, folder))
}

/// Says where the service listens, and serves until a signal says to stop. Meanwhile the commands find it by
/// themselves: it runs with the configuration at `config`, and its store is in `folder`.
pub(crate) async fn until_told(
    mut central: Central,
    mut told: Told,
    config: &Path,
    folder: &Path,
) -> Result<(), Failure> {
    let listed = running::list(config, folder);
    if let Err(e) = &listed {
        // Where nobody can be told, it runs all the same.
        writeln!(
            io::stderr(),
            "foldbots-central: `pair`, `devices` and `remove` do not find this service by themselves, so give them `--store {}`: {e}",
            control::quoted(folder)
        )
        .ok();
    }
    println!("listening on ws://{}", central.addr());
    tokio::select! {
        () = told.wait() => {}
        () = central.failed() => return Err("the core stopped, or what hands the bots their work".into()),
    }
    // Off the list before the stop frees the store: the next service with it has the same place there.
    drop(listed);
    central.stop().await;
    Ok(())
}
