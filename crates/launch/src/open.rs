//! A bot with no wall: `foldbots-launch open SETTINGS [--] ARGS...` starts its provider as the owner
//! would, with their home, their search path and their files. No jail, no filter over `.git`, no exit and
//! no login of FoldBots' making: Claude Code reads and renews the login in its own folder.
//!
//! It is a command of its own, with settings of its own that hold no field of the jail's, so nothing in
//! [`crate::run`] leads here: a jail that cannot start stays an error. Who writes the program that the
//! engine starts chooses, once, by the word it writes there.
//!
//! What it still does:
//!
//! 1. Judges the engine's arguments and standard input by the same closed lists ([`crate::args`],
//!    [`crate::input`]), and leaves why it refused in `<private>/refused`.
//! 2. Drops the engine's own tool servers. Their token speaks for the engine's whole session, with which
//!    a bot could act in another one's conversation. The owner's own servers load, as in a terminal: there is no
//!    `--strict-mcp-config` here. Beside them is one of FoldBots' own, with the one tool by which a bot tells
//!    the steps of its work ([`crate::steps`]).
//! 3. Runs one session of the bot at a time ([`crate::queue`]). A start that can run no turn takes no
//!    lock, and runs in an empty folder of the launcher's, always the same one: Claude Code writes down
//!    each folder it was started in, in the owner's own settings.
//! 4. Builds the provider's environment from the settings and inherits nothing: the engine's has the
//!    engine's.
//! 5. Ends everything the provider started as this user when the session ends, or the launcher does, however
//!    that is.
//!
//! For the last there are two processes. The one the engine started ([`run`]) starts this program again as the
//! keeper ([`keep`]), hands it the engine's streams, and waits. The keeper holds the lock and starts the
//! provider. It is the parent the kernel gives to whatever its descendants leave behind
//! (`PR_SET_CHILD_SUBREAPER`), so it finds them all, also those that left the process group, and it is in a
//! group of its own, so it outlives a kill of the engine's. It sees the first one's end by a socket.
//!
//! # Not guaranteed
//!
//! - **Anything about what the bot does.** It is the owner's user. It can read, change and delete what
//!   they can: FoldBots' own files too, the sessions of its services among them, and it can end the
//!   keeper. What is kept from its environment and arguments is kept from leaving by accident, not from a
//!   bot that looks for it.
//! - That something ends which the bot had another service start, such as systemd or a container's.
//! - That something ends which the bot started as another user: as root, where `sudo` asks no password. The
//!   launcher may not signal it. The session ends without it, and says so on the standard error.

use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

use rustix::fs::{Access, AtFlags, CWD, accessat};
use rustix::io::Errno;
use rustix::process::{
    Pid, Signal, WaitOptions, WaitStatus, getpid, kill_process, set_child_subreaper, wait,
};
use serde::{Deserialize, Serialize};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;

use crate::args::{self, Own};
use crate::handoff::{self, Launcher, PLAN_FD};
use crate::inner::{INPUT_REFUSED, LAUNCH_FAILED, exit_code};
use crate::input::Filter;
use crate::owner::{Error, error};
use crate::pump::{Pump, Refused};
use crate::queue;
use crate::refused::{self, What};
use crate::run::{SESSION_OPEN, engine_left, runs_in, unless_left};
use crate::settings::{LABEL_ENV, Private, apart_on_disk, private_folder, read_settings};
use crate::steps;

/// How long a provider that is asked to end has for it. It may be renewing its login, and one that is cut off
/// between the server's answer and its own file could be signed out. Who stops a session from outside has
/// to wait for longer: `stop` of `scripts/first-bot.sh` does for ten seconds.
const GRACE: Duration = Duration::from_secs(5);

/// How long what it left may take to end once it is killed.
const GONE: Duration = Duration::from_secs(10);

/// How long what this user may not end has to end by itself, once nothing else is left: what the bot ran as
/// root. It is short, since the session waits for it.
const OTHERS: Duration = Duration::from_millis(500);

/// The folder in the launcher's own where a start that runs no turn works. It stays empty.
const ASKS: &str = "asks";

/// What the launcher needs to start one bot with no wall. Paths are absolute. None of the jail's
/// fields is here, and one that is named is refused.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// The folder the bot works in, on the files themselves.
    pub project: PathBuf,
    /// The launcher's own folder for this bot, mode `0700`: the lock and its queue, and the refusals.
    pub private: PathBuf,
    /// The owner's home, which the provider gets as `HOME`.
    pub home: PathBuf,
    /// The rest of the provider's environment, but for `PWD` and [`LABEL_ENV`].
    #[serde(default)]
    pub env: Vec<(String, String)>,
    /// The provider's program.
    pub provider: PathBuf,
    /// What everything the launcher starts carries as [`LABEL_ENV`], so the caller can find it. No secret.
    #[serde(default)]
    pub label: Option<String>,
    /// How long a start waits for the bot's lock, in seconds.
    pub wait_seconds: u16,
}

impl Settings {
    pub fn load(path: &Path) -> Result<Settings, Error> {
        let settings: Settings = serde_json::from_slice(&read_settings(path)?)
            .map_err(|e| error!("the settings {} are not valid: {e}", path.display()))?;
        settings.check()?;
        Ok(settings)
    }

    fn check(&self) -> Result<(), Error> {
        for path in [&self.project, &self.private, &self.home, &self.provider] {
            if !path.is_absolute() {
                return Err(error!("{} is not an absolute path", path.display()));
            }
        }
        let private = private_folder(&self.private)?;
        let project = self
            .project
            .canonicalize()
            .map_err(|e| error!("cannot resolve {}: {e}", self.project.display()))?;
        if !project.is_dir() {
            return Err(error!("{} is not a folder", project.display()));
        }
        if project.starts_with(&private) || private.starts_with(&project) {
            return Err(error!(
                "the launcher's folder {} and {} sit one inside the other",
                private.display(),
                project.display()
            ));
        }
        apart_on_disk(&private, &project)
    }

    fn private(&self) -> Private<'_> {
        Private::at(&self.private)
    }
}

/// What [`run`] would fail on, for a caller that wants to know before a launch is asked for. It makes and
/// starts nothing. The settings are checked where they are loaded.
pub fn check(settings: &Settings) -> Result<(), Error> {
    let can = |path: &Path, access, what: &str| {
        accessat(CWD, path, access, AtFlags::EACCESS)
            .map_err(|e| error!("the launcher cannot {what} {}: {e}", path.display()))
    };
    let write = Access::WRITE_OK | Access::EXEC_OK;
    can(&settings.private, write, "write in its folder")?;
    can(&settings.project, Access::EXEC_OK, "work in")?;
    can(&settings.provider, Access::EXEC_OK, "run")?;
    if !settings.provider.is_file() {
        let provider = settings.provider.display();
        return Err(error!("the provider {provider} is not a file"));
    }
    Ok(())
}

/// What the keeper is told. It goes on a sealed descriptor: the engine's arguments may hold credentials, and
/// so there is no `Debug`.
#[derive(Serialize, Deserialize)]
struct Plan {
    settings: Settings,
    /// The engine's, as they came.
    args: Vec<String>,
}

/// The engine's side: starts the keeper, hands a stop signal on, and returns the status to exit with.
pub fn run(settings: &Settings, args: &[String]) -> Result<i32, Error> {
    // Before the keeper is there, so that no signal ends this one and leaves the keeper unasked.
    let mut signals =
        Signals::new([SIGTERM, SIGINT, SIGHUP]).map_err(|e| error!("cannot watch signals: {e}"))?;
    let handle = signals.handle();
    let plan = serde_json::to_vec(&Plan {
        settings: settings.clone(),
        args: args.to_vec(),
    })
    .map_err(|e| error!("the plan: {e}"))?;
    let me = std::env::current_exe().map_err(|e| error!("this program's own path: {e}"))?;
    // If the keeper is killed, what it leaves comes here.
    subreaper()?;
    let label = settings.label.as_ref().map(|label| (LABEL_ENV, label));
    // Open until this process ends, which is how the keeper knows.
    let (mut keeper, _open) =
        handoff::keeper(&me, &plan, label).map_err(|e| error!("cannot start the keeper: {e}"))?;
    let pid = Pid::from_child(&keeper);
    let forwards = std::thread::Builder::new()
        .name("signals".into())
        .spawn(move || {
            for _ in signals.forever() {
                let _ = kill_process(pid, Signal::TERM);
            }
        });
    let forwards = match forwards {
        Ok(forwards) => forwards,
        Err(e) => {
            let _ = kill_process(pid, Signal::TERM);
            let _ = keeper.wait();
            return Err(error!("cannot start the signal thread: {e}"));
        }
    };
    // Not reaped yet, so the number is still the keeper's until the thread has ended.
    let ended = rustix::process::WaitIdOptions::EXITED | rustix::process::WaitIdOptions::NOWAIT;
    let ended = rustix::io::retry_on_intr(|| {
        rustix::process::waitid(rustix::process::WaitId::Pid(pid), ended)
    });
    handle.close();
    let _ = forwards.join();
    ended.map_err(|e| error!("wait for the keeper: {e}"))?;
    let status = keeper
        .wait()
        .map_err(|e| error!("wait for the keeper: {e}"))?;
    sweep()?;
    Ok(exit_code(status))
}

/// The keeper's side, from the plan at [`PLAN_FD`]: returns the status to exit with.
pub fn keep() -> Result<i32, Error> {
    let bytes = std::fs::read(format!("/proc/self/fd/{PLAN_FD}"))
        .map_err(|e| error!("cannot read the plan: {e}"))?;
    let Plan { settings, args } =
        serde_json::from_slice(&bytes).map_err(|e| error!("the plan: {e}"))?;
    let stop = Arc::new(AtomicI32::new(0));
    watch(&stop)?;
    subreaper()?;
    let me = std::env::current_exe().map_err(|e| error!("this program's own path: {e}"))?;
    let me = me
        .to_str()
        .ok_or_else(|| error!("this program's own path is not UTF-8"))?;
    let own = Own {
        servers: steps::servers(me, Path::new(steps::MANAGED)),
        others: true,
        ..Own::default()
    };
    let private = settings.private();
    let start = match args::provider(&args, &own) {
        Ok(start) => start,
        Err(refusal) => {
            refused::tell(&private.refused(), What::Run, &refusal.to_string());
            return Ok(INPUT_REFUSED);
        }
    };
    let filter = start.input.elsewhere(!runs_in(&settings.project)?);
    if !filter.takes_turns() {
        let folder = settings.private.join(ASKS);
        let made = std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&folder);
        made.map_err(|e| error!("cannot make {}: {e}", folder.display()))?;
        return session(&settings, &folder, &start.args, filter, &stop);
    }
    let until = Instant::now() + Duration::from_secs(settings.wait_seconds.into());
    let left = || engine_left() || stopped(&stop).is_some();
    let Some(_lock) = queue::enter(private, until, &left)? else {
        if let Some(code) = stopped(&stop) {
            return Ok(code);
        }
        refused::tell(&private.refused(), What::Session, unless_left(SESSION_OPEN));
        return Err(error!(
            "another launcher runs this bot ({})",
            settings.private.display()
        ));
    };
    // They were judged at load, and a session of the bot may have run since.
    settings.check()?;
    // From here on it may have written where it works.
    let ran = private.ran();
    std::fs::File::create(&ran).map_err(|e| error!("cannot write {}: {e}", ran.display()))?;
    session(&settings, &settings.project, &start.args, filter, &stop)
}

fn subreaper() -> Result<(), Error> {
    set_child_subreaper(Some(getpid())).map_err(|e| error!("cannot keep what the bot starts: {e}"))
}

/// Notes in `stop` a stop signal, and the end of the launcher as one.
fn watch(stop: &Arc<AtomicI32>) -> Result<(), Error> {
    let mut signals =
        Signals::new([SIGTERM, SIGINT, SIGHUP]).map_err(|e| error!("cannot watch signals: {e}"))?;
    let launcher = Launcher::new().map_err(|e| error!("no launcher: {e}"))?;
    let thread = |name: &str, work: Box<dyn FnOnce() + Send>| {
        std::thread::Builder::new()
            .name(name.into())
            .spawn(work)
            .map(|_| ())
            .map_err(|e| error!("cannot start the thread {name}: {e}"))
    };
    let (by_signal, by_end) = (Arc::clone(stop), Arc::clone(stop));
    thread(
        "signals",
        Box::new(move || {
            for signal in signals.forever() {
                by_signal.store(signal, Ordering::SeqCst);
            }
        }),
    )?;
    thread(
        "launcher",
        Box::new(move || {
            launcher.ended();
            by_end.store(SIGTERM, Ordering::SeqCst);
        }),
    )
}

fn stopped(stop: &AtomicI32) -> Option<i32> {
    match stop.load(Ordering::SeqCst) {
        0 => None,
        signal => Some(128 + signal),
    }
}

/// How a session ended.
enum Ended {
    /// The provider ended by itself, with this status.
    Itself(i32),
    /// A stop signal came, or the launcher ended.
    Stopped(i32),
    /// Its input was refused. Its pipe is open until the provider is gone, which it is already when `gone`: its
    /// status was taken, and its number may be another process's.
    Refused {
        refused: Refused<ChildStdin>,
        gone: bool,
    },
}

/// Runs the provider in `folder` to its end, and ends what it leaves.
fn session(
    settings: &Settings,
    folder: &Path,
    args: &[String],
    filter: Filter,
    stop: &AtomicI32,
) -> Result<i32, Error> {
    if let Some(code) = stopped(stop) {
        return Ok(code);
    }
    let mut command = Command::new(&settings.provider);
    command
        .args(args)
        .env_clear()
        .envs(settings.env.iter().map(|(name, value)| (name, value)))
        .env("HOME", &settings.home)
        .env("PWD", folder)
        .current_dir(folder)
        .stdin(Stdio::piped());
    if let Some(label) = &settings.label {
        command.env(LABEL_ENV, label);
    }
    let mut provider: Child = command
        .spawn()
        .map_err(|e| error!("cannot start {}: {e}", settings.provider.display()))?;
    let pid = Pid::from_child(&provider);
    let ended = provider
        .stdin
        .take()
        .ok_or_else(|| error!("the provider has no standard input"))
        .and_then(|pipe| Pump::start(|| std::io::stdin().lock(), pipe, filter))
        .and_then(|pump| until_it_ends(pid, pump, stop));
    if !matches!(
        ended,
        Ok(Ended::Itself(_) | Ended::Refused { gone: true, .. })
    ) {
        let _ = kill_process(pid, Signal::TERM);
        let until = Instant::now() + GRACE;
        while reap(Some(pid))?.is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let swept = sweep();
    let code = match ended? {
        Ended::Itself(code) | Ended::Stopped(code) => code,
        Ended::Refused { refused, .. } => {
            let folder = settings.private().refused();
            refused::tell(&folder, What::Run, &refused.reason);
            INPUT_REFUSED
        }
    };
    swept.map(|()| code)
}

fn until_it_ends(
    provider: Pid,
    mut pump: Pump<ChildStdin>,
    stop: &AtomicI32,
) -> Result<Ended, Error> {
    loop {
        let status = reap(Some(provider))?;
        // Asked after the provider: it may end by itself right after a line is refused.
        let wait = Duration::from_millis(if status.is_some() { 0 } else { 20 });
        if let Some(refused) = pump.refused(wait) {
            let gone = status.is_some();
            return Ok(Ended::Refused { refused, gone });
        }
        if let Some(status) = status {
            return Ok(Ended::Itself(status));
        }
        if let Some(code) = stopped(stop) {
            return Ok(Ended::Stopped(code));
        }
    }
}

/// Takes the status of every child that has ended, and gives that of `provider` if it is among them. One
/// that has no child left has ended too: its status was taken before.
fn reap(provider: Option<Pid>) -> Result<Option<i32>, Error> {
    let mut code = None;
    loop {
        match wait(WaitOptions::NOHANG) {
            Ok(Some((pid, status))) if Some(pid) == provider => code = Some(code_of(status)),
            Ok(Some(_)) | Err(Errno::INTR) => {}
            Ok(None) => return Ok(code),
            Err(Errno::CHILD) => return Ok(code.or(Some(LAUNCH_FAILED))),
            Err(e) => return Err(error!("wait for the provider: {e}")),
        }
    }
}

fn code_of(status: WaitStatus) -> i32 {
    let signal = || status.terminating_signal().map(|signal| 128 + signal);
    status
        .exit_status()
        .or_else(signal)
        .unwrap_or(LAUNCH_FAILED)
}

/// Kills everything this process has below it. Only its own children are killed, whose numbers are theirs
/// until their status is taken here, and what each leaves becomes this one's child then. What is another
/// user's is left, and said, once it is all there is for [`OTHERS`].
fn sweep() -> Result<(), Error> {
    let until = Instant::now() + GONE;
    let mut others: Option<Instant> = None;
    loop {
        let left = children()?;
        if left.is_empty() {
            return Ok(());
        }
        let mut ours = false;
        for child in &left {
            ours |= kill_process(*child, Signal::KILL) != Err(Errno::PERM);
        }
        reap(None)?;
        if ours {
            others = None;
        } else if others.get_or_insert_with(Instant::now).elapsed() > OTHERS {
            eprintln!(
                "foldbots-launch: the bot started what this user may not end, and it goes on: processes {left:?}"
            );
            return Ok(());
        }
        if Instant::now() > until {
            return Err(error!(
                "what the bot started does not end: processes {left:?}"
            ));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// This process's children, those that ended and wait among them.
fn children() -> Result<Vec<Pid>, Error> {
    let own = getpid();
    let all = std::fs::read_dir("/proc").map_err(|e| error!("cannot read /proc: {e}"))?;
    let numbers = all
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok());
    Ok(numbers
        .filter_map(Pid::from_raw)
        .filter(|pid| parent_of(*pid) == Some(own))
        .collect())
}

/// A process's parent, from its `stat`: the second field after the command name, which ends at the last `)`.
fn parent_of(pid: Pid) -> Option<Pid> {
    let stat = std::fs::read(format!("/proc/{}/stat", pid.as_raw_nonzero())).ok()?;
    let stat = String::from_utf8_lossy(&stat);
    let (_, after) = stat.rsplit_once(')')?;
    Pid::from_raw(after.split_whitespace().nth(1)?.parse().ok()?)
}
