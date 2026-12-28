//! The launcher's half on the host: everything it reads and makes before the bot starts, then
//! the mount namespace, its stop, and the check that nothing is left mounted.

use std::fs::{DirBuilder, File};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use jail::{Jail, Project, ProjectSource, ReadOnlyAt, Spec, View};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{Access, AtFlags, CWD, accessat};
use rustix::process::{Pid, Signal, kill_process, kill_process_group};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;

use crate::args::{self, Own};
use crate::asks::Asks;
use crate::botgit::{self, OBJECTS_INSIDE};
use crate::handoff::{self, Outer};
use crate::inner::{self, INPUT_REFUSED, Input, Plan, eventually, exit_code};
use crate::mounts::holders;
use crate::owner::{self, Caller, Error, Git, error};
use crate::queue;
use crate::refused::{self, What};
use crate::settings::{LABEL_ENV, Settings};

/// How long a stop may take before everything left in the namespace is killed.
const STOP_GRACE: Duration = Duration::from_secs(30);

/// What the launcher found and made before the bot starts.
pub struct Prepared {
    pub owner: Option<owner::Owner>,
}

/// Checks the `protect` paths for links ([`crate::protected`]) and reads the owner's repository
/// with `git`. Makes nothing and runs nothing the bot has touched.
fn read(settings: &Settings, git: &Git) -> Result<Prepared, Error> {
    crate::protected::check(&settings.project, &settings.protect)?;
    let owner = owner::read(git, &settings.project)?;
    if let Some(owner) = &owner {
        crate::settings::apart_on_disk(settings.private().root(), &owner.common_dir)?;
    }
    Ok(Prepared { owner })
}

/// Reads the owner's repository after the checks of `protect`, and makes the bot's git directory
/// and the mount point. Runs nothing the bot has touched.
pub fn prepare(settings: &Settings) -> Result<Prepared, Error> {
    make(settings, read(settings, &settings.git())?)
}

/// Makes the bot's git directory and the mount point.
fn make(settings: &Settings, prepared: Prepared) -> Result<Prepared, Error> {
    let private = settings.private();
    botgit::ensure(&private.git(), prepared.owner.as_ref())?;
    let mount = private.mount();
    if !mount.exists() {
        DirBuilder::new()
            .mode(0o700)
            .create(&mount)
            .map_err(|e| error!("cannot make {}: {e}", mount.display()))?;
    }
    Ok(prepared)
}

/// Everything [`run`] checks of the settings before it starts a process of the bot's, for a
/// caller that wants to know a launch would fail before one is asked for. It makes and changes
/// nothing on disk: the bot's git directory is made at the first launch, from the owner's
/// repository as it is then. It starts nothing of the bot's and mounts nothing. It does run the
/// owner's git, which ends when `caller` is gone.
pub fn check(settings: &Settings, caller: Caller) -> Result<(), Error> {
    let git = Git {
        caller: Some(caller),
        ..settings.git()
    };
    let private = settings.private();
    // The first launch makes its files there. The settings hold the folder to this user already.
    let needed = Access::WRITE_OK | Access::EXEC_OK;
    accessat(CWD, private.root(), needed, AtFlags::EACCESS).map_err(|e| {
        error!(
            "the launcher cannot write in its folder {}: {e}",
            private.root().display()
        )
    })?;
    let prepared = read(settings, &git)?;
    botgit::missing(&private.git(), prepared.owner.as_ref())?;
    // What an engine asks first, for the names of our own tool servers to be judged too.
    let args = ["--input-format=stream-json", "--output-format=stream-json"].map(str::to_owned);
    let input = input(settings, &args, false);
    let start = args::provider(&args, &input.own).map_err(|e| error!("mcp_servers: {e}"))?;
    login(settings).map_err(|why| error!("{why}"))?;
    let spec = spec(settings, &prepared, &start.args, NO_TOKEN)?;
    Jail::before_view(spec, &settings.home).map_err(|e| error!("{e}"))?;
    plan(settings, Vec::new(), input).map(drop)
}

/// What the inner half judges the provider's standard input with.
fn input(settings: &Settings, args: &[String], elsewhere: bool) -> Input {
    Input {
        args: args.to_vec(),
        own: Own {
            servers: settings.mcp_servers.clone(),
            ..Own::default()
        },
        elsewhere,
        refused: settings.private().refused(),
    }
}

/// Whether this process runs in `project` itself, by the folder and not by its name.
pub(crate) fn runs_in(project: &Path) -> Result<bool, Error> {
    let folder = |path: &Path| {
        std::fs::metadata(path)
            .map(|meta| (meta.dev(), meta.ino()))
            .map_err(|e| error!("cannot read {}: {e}", path.display()))
    };
    Ok(folder(Path::new("."))? == folder(project)?)
}

/// All the inner half will run, `jail`'s arguments for bubblewrap among it.
fn plan(settings: &Settings, jail: Vec<String>, input: Input) -> Result<Plan, Error> {
    let private = settings.private();
    Ok(Plan {
        mount: private.mount(),
        daemon: daemon_args(settings)?,
        path: settings
            .search_path()
            .into_string()
            .map_err(|p| error!("the search path {p:?} is not UTF-8"))?,
        fusermount: settings.tools.fusermount(&settings.path)?,
        label: settings.label.clone(),
        bwrap: settings.tools.bwrap.clone(),
        jail,
        input,
        launcher_namespaces: inner::namespaces()?,
    })
}

/// Runs the bot's provider with what [`args::provider`] makes of the engine's `args` and returns
/// the status to exit with. A start that may run a turn is a session of the bot's: one at a time,
/// by a lock in its folder, which it waits for ([`crate::queue`]) before it makes or starts
/// anything, for as long as the engine keeps the standard input open. One that may not
/// ([`crate::input::Filter::takes_turns`]) needs no lock and nothing of the project
/// ([`crate::asks`]).
pub fn run(settings: &Settings, args: &[String]) -> Result<i32, Error> {
    let private = settings.private();
    let input = input(settings, args, !runs_in(&settings.project)?);
    let start = match args::provider(args, &input.own) {
        Ok(start) => start,
        Err(refusal) => {
            refused::tell(&private.refused(), What::Run, &refusal.to_string());
            return Ok(INPUT_REFUSED);
        }
    };
    if !start.input.elsewhere(input.elsewhere).takes_turns() {
        let asks = Asks::new(private.root())?;
        let settings = asks.settings(settings);
        let prepared = make(&settings, Prepared { owner: None })?;
        return confined(
            &settings,
            &prepared,
            &start.args,
            NO_TOKEN,
            input,
            asks.lock(),
        );
    }
    let until = Instant::now() + Duration::from_secs(settings.wait_seconds.into());
    let Some(lock) = queue::enter(private, until, &engine_left)? else {
        refused::tell(&private.refused(), What::Session, unless_left(SESSION_OPEN));
        return Err(error!(
            "another launcher runs this bot ({})",
            private.root().display()
        ));
    };
    handoff::reap(&private.mount());
    not_mounted(settings, until.max(Instant::now() + MOUNT_GOES))?;
    // They were judged at load, and a session of the bot may have run since.
    settings.check()?;
    let token = token(settings)?;
    let prepared = prepare(settings)?;
    confined(settings, &prepared, &start.args, &token, input, &lock)
}

/// What a start that can run no turn has in place of the owner's access token. The provider then
/// answers what it is asked as one that is signed in does, and the exit takes no call with it.
const NO_TOKEN: &str = "foldbots-gives-the-login-to-a-session-only";

/// The owner's Claude login as it is now, for a bot that has one, or why the bot may not have it.
/// The file is only read. Where a crash of the bot's would leave the token outside its jail, the
/// file is not opened. Any other bot has no credential of the owner's to lose, so it starts there
/// too.
fn login(settings: &Settings) -> Result<Option<claude_login::Login>, String> {
    let Some(file) = &settings.claude_login else {
        return Ok(None);
    };
    jail::crashes_leave_nothing()?;
    claude_login::read(file)
        .map(Some)
        .map_err(|e| e.to_string())
}

/// The access token for a session, read at each. Why there is none is told to the owner.
fn token(settings: &Settings) -> Result<String, Error> {
    match login(settings) {
        Ok(None) => Ok(NO_TOKEN.into()),
        Ok(Some(login)) => Ok(login.token.expose().to_owned()),
        Err(why) => {
            refused::tell(&settings.private().refused(), What::Session, &why);
            Err(error!("{why}"))
        }
    }
}

/// Why a second session of a bot does not start.
pub(crate) const SESSION_OPEN: &str =
    "another session of this bot is open, and it runs one at a time";
/// Why no session of a bot starts over what a last one left.
const STILL_MOUNTED: &str = "a last session of this bot still has its project mounted";

/// Why a session does not start whose engine did not wait for its turn.
const ENGINE_LEFT: &str = "the engine left while its session waited for a last one to end";

/// What to tell the owner of a start that waited in vain: `why`, unless its engine left.
pub(crate) fn unless_left(why: &'static str) -> &'static str {
    if engine_left() { ENGINE_LEFT } else { why }
}

/// The least time a start gives the mount of a last session to go, however late it took the lock.
const MOUNT_GOES: Duration = Duration::from_secs(2);

/// Whether the engine closed its end of the standard input, whatever it wrote before: nothing is
/// read. What is no pipe and no socket has no other end to close.
pub(crate) fn engine_left() -> bool {
    let input = std::io::stdin();
    let mut input = [PollFd::new(&input, PollFlags::RDHUP)];
    let now = Timespec::default();
    poll(&mut input, Some(&now)).is_ok()
        && input[0]
            .revents()
            .intersects(PollFlags::HUP | PollFlags::RDHUP)
}

/// Fails when something is still mounted at the mount point at `until`, or once the engine has
/// left. The kernel gives back the lock of a session that was killed before it ends the mount.
fn not_mounted(settings: &Settings, until: Instant) -> Result<(), Error> {
    let mount = settings.private().mount();
    let mut left = Vec::new();
    let gone = queue::wait(until, &engine_left, || {
        left = holders(&mount)?;
        Ok(left.is_empty())
    })?;
    if gone {
        return Ok(());
    }
    let why = unless_left(STILL_MOUNTED);
    refused::tell(&settings.private().refused(), What::Session, why);
    Err(error!(
        "{} is still mounted, in the mount namespace of process {left:?}. Stop it first",
        mount.display()
    ))
}

/// Runs the provider with `args` in the jail over the filter's view, to its end. The inner half
/// holds `lock` too, so it stays locked if this process ends first.
fn confined(
    settings: &Settings,
    prepared: &Prepared,
    args: &[String],
    token: &str,
    input: Input,
    lock: &File,
) -> Result<i32, Error> {
    let spec = spec(settings, prepared, args, token)?;
    let jail = Jail::new(spec, &settings.home).map_err(|e| error!("{e}"))?;
    let plan = plan(settings, text(jail.args())?, input)?;
    let plan_json = serde_json::to_vec(&plan).map_err(|e| error!("the plan: {e}"))?;
    let status = run_namespace(settings, &plan_json, lock, &plan.input.refused)?;
    confirm_unmounted(settings)?;
    Ok(status)
}

fn text(args: Vec<std::ffi::OsString>) -> Result<Vec<String>, Error> {
    args.into_iter()
        .map(|a| {
            a.into_string()
                .map_err(|a| error!("the argument {a:?} is not UTF-8"))
        })
        .collect()
}

/// The filter's arguments: its folders, and the settings' `protect` paths, which it keeps
/// read-only to the bot.
fn daemon_args(settings: &Settings) -> Result<Vec<String>, Error> {
    let private = settings.private();
    let path = |p: &Path| {
        p.to_str()
            .map(str::to_owned)
            .ok_or_else(|| error!("the path {} is not UTF-8", p.display()))
    };
    let mut args = vec![
        path(&settings.tools.gitfilter)?,
        "--project".into(),
        path(&settings.project)?,
        "--bot-git".into(),
        path(&private.git())?,
        "--mount".into(),
        path(&private.mount())?,
    ];
    for protect in &settings.protect {
        args.extend(["--protect".into(), protect.clone()]);
    }
    Ok(args)
}

/// The jail over the filter's view, with the owner's objects read-only at [`OBJECTS_INSIDE`].
/// Every path in it is UTF-8: the settings' are, and the objects folder is checked here. `token`
/// goes in its environment when the bot uses the owner's Claude login, and nowhere otherwise.
fn spec(
    settings: &Settings,
    prepared: &Prepared,
    args: &[String],
    token: &str,
) -> Result<Spec, Error> {
    let entry = &settings.tools.entry;
    let mut read_only: Vec<ReadOnlyAt> = settings
        .read_only
        .iter()
        .cloned()
        .map(ReadOnlyAt::from)
        .collect();
    // The jail shows the system's folders itself, and refuses to bind a path below one. The
    // settings keep the entry out of every read-only path.
    if !jail::SYSTEM.iter().any(|p| entry.starts_with(p)) {
        read_only.push(entry.clone().into());
    }
    if let Some(owner) = &prepared.owner {
        let objects = owner.objects();
        if objects.to_str().is_none() {
            return Err(error!("the path {} is not UTF-8", objects.display()));
        }
        read_only.push(ReadOnlyAt {
            source: objects,
            inside: OBJECTS_INSIDE.into(),
        });
    }
    let socket_dir = settings
        .socket
        .parent()
        .ok_or_else(|| error!("the socket has no folder"))?;
    let mut entry_args = vec![
        settings.socket.clone().into_os_string(),
        settings.port.to_string().into(),
        settings.provider.clone().into_os_string(),
    ];
    entry_args.extend(args.iter().map(Into::into));
    let private = settings.private();
    Ok(Spec {
        project: Project {
            inside: settings.inside().to_path_buf(),
            source: ProjectSource::View(View {
                mount: private.mount(),
                project: settings.project.clone(),
                git: private.git(),
            }),
        },
        state: settings.state.clone(),
        socket_dir: socket_dir.to_path_buf(),
        read_only,
        env: settings
            .env
            .iter()
            .map(|(k, v)| (k.clone(), v.into()))
            .chain(
                settings
                    .claude_login
                    .iter()
                    .map(|_| (claude_login::TOKEN_VARIABLE.to_owned(), token.into())),
            )
            .collect(),
        program: entry.clone(),
        args: entry_args,
    })
}

/// What the namespace's bubblewrap makes: a user, mount and PID namespace whose inner half
/// holds `CAP_SYS_ADMIN` only there, over the host's whole file system.
const NAMESPACE: &[&str] = &[
    "--unshare-user",
    "--unshare-pid",
    "--die-with-parent",
    "--cap-add",
    "CAP_SYS_ADMIN",
    "--dev-bind",
    "/",
    "/",
    "--proc",
    "/proc",
];

/// Starts this program's inner half in a new user, mount and PID namespace that holds
/// `CAP_SYS_ADMIN` only inside it, and waits for it. Bubblewrap's options and the plan go on
/// descriptors of their own, so its command line and the inner half's name only this program.
/// A stop signal goes to the inner half, which stops the jail and the filter; past
/// [`STOP_GRACE`] the namespace is killed whole. One that comes before there is a namespace waits
/// for it. The thread that forwards signals ends here, with any kill still pending.
/// The inner half gets `lock` once it runs ([`handoff::Session::wait`]). When it cannot be given,
/// nothing ran, and the owner is told in the folder `refused`.
fn run_namespace(
    settings: &Settings,
    plan: &[u8],
    lock: &File,
    refused: &Path,
) -> Result<i32, Error> {
    let signals =
        Signals::new([SIGTERM, SIGINT, SIGHUP]).map_err(|e| error!("cannot watch signals: {e}"))?;
    let me = std::env::current_exe().map_err(|e| error!("this program's own path: {e}"))?;
    let path = settings.search_path();
    let mut env = vec![("PATH", path.as_os_str())];
    if let Some(label) = &settings.label {
        env.push((LABEL_ENV, label.as_ref()));
    }
    let outer = Outer::new(
        &settings.tools.bwrap,
        NAMESPACE,
        &[me.clone().into_os_string(), "inner".into()],
        plan,
        &env,
    )
    .map_err(|e| error!("the namespace's command: {e}"))?;
    let session = outer
        .spawn()
        .map_err(|e| error!("cannot start {}: {e}", settings.tools.bwrap.display()))?;
    let group = Pid::from_child(&session.monitor);
    let signalled = Arc::new(AtomicI32::new(0));
    let forwarder = Forwarder::start(signals, Arc::clone(&signalled), group, me)?;
    let status = session.wait(lock);
    forwarder.stop();
    let signal = signalled.load(Ordering::SeqCst);
    match status {
        _ if signal != 0 => Ok(128 + signal),
        Ok(status) => Ok(exit_code(status)),
        Err(e) => {
            let why = format!("the bot's lock could not be given to the session: {e}");
            refused::tell(refused, What::Session, &why);
            Err(error!("the session was ended before it ran"))
        }
    }
}

/// The thread that forwards stop signals to the namespace, until [`Forwarder::stop`].
struct Forwarder {
    handle: signal_hook::iterator::Handle,
    thread: std::thread::JoinHandle<()>,
    /// Dropped on stop: a kill still waiting out [`STOP_GRACE`] then kills nothing, since the
    /// group's ID may name other processes once the namespace has ended.
    running: mpsc::Sender<()>,
}

impl Forwarder {
    fn start(
        mut signals: Signals,
        signalled: Arc<AtomicI32>,
        group: Pid,
        me: PathBuf,
    ) -> Result<Forwarder, Error> {
        let handle = signals.handle();
        let (running, ended) = mpsc::channel::<()>();
        let mut ended = Some(ended);
        let thread = std::thread::Builder::new()
            .name(SIGNAL_THREAD.into())
            .spawn(move || {
                for signal in signals.forever() {
                    signalled.store(signal, Ordering::SeqCst);
                    match inner_pid(&me, group) {
                        Some(inner) => {
                            let _ = kill_process(inner, Signal::TERM);
                        }
                        None => {
                            let _ = kill_process_group(group, Signal::KILL);
                        }
                    }
                    if let Some(ended) = ended.take() {
                        std::thread::spawn(move || {
                            let waited = ended.recv_timeout(STOP_GRACE);
                            if waited == Err(mpsc::RecvTimeoutError::Timeout) {
                                let _ = kill_process_group(group, Signal::KILL);
                            }
                        });
                    }
                }
            })
            .map_err(|e| error!("cannot start the signal thread: {e}"))?;
        Ok(Forwarder {
            handle,
            thread,
            running,
        })
    }

    /// Ends the thread and any kill still pending, and unregisters its handlers.
    fn stop(self) {
        drop(self.running);
        self.handle.close();
        let _ = self.thread.join();
    }
}

/// The name of the thread that forwards signals.
const SIGNAL_THREAD: &str = "launch-signals";

/// The inner half's host process ID: the process of the namespace's group that runs this
/// program as `inner`. The namespace has its own `/proc`, so the inner half cannot tell it.
fn inner_pid(me: &Path, group: Pid) -> Option<Pid> {
    for entry in std::fs::read_dir("/proc").ok()?.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse().ok())
            .and_then(Pid::from_raw)
        else {
            continue;
        };
        if group_of(&entry.path()) != Some(group.as_raw_nonzero().get()) {
            continue;
        }
        let Ok(cmdline) = std::fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        let mut args = cmdline.split(|b| *b == 0);
        if args.next() == Some(me.as_os_str().as_encoded_bytes()) && args.next() == Some(b"inner") {
            return Some(pid);
        }
    }
    None
}

/// A process's group, from its `stat`: the third field after the command name, which ends at the
/// last `)`. Kernel threads have group 0, which `getpgid` cannot return.
fn group_of(proc_dir: &Path) -> Option<i32> {
    let stat = std::fs::read_to_string(proc_dir.join("stat")).ok()?;
    let (_, after) = stat.rsplit_once(')')?;
    after.split_whitespace().nth(2)?.parse().ok()
}

/// The mount namespace ends with its last process. Waits until no process of this machine keeps
/// a mount at the mount point.
fn confirm_unmounted(settings: &Settings) -> Result<(), Error> {
    let mount = settings.private().mount();
    // A `proc` that cannot be read confirms nothing.
    if eventually(Instant::now() + inner::STOP_DEADLINE, || {
        holders(&mount).is_ok_and(|left| left.is_empty())
    }) {
        Ok(())
    } else {
        Err(error!(
            "{} is still mounted in process {:?}",
            mount.display(),
            holders(&mount)?
        ))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use std::os::unix::process::CommandExt;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::AtomicI32;

    use rustix::process::Pid;

    use super::{Forwarder, Jail, Prepared, SIGNAL_THREAD, spec};
    use crate::settings::Settings;

    /// This process's threads named `name`, by thread ID.
    fn threads_named(name: &str) -> std::collections::BTreeSet<String> {
        std::fs::read_dir("/proc/self/task")
            .unwrap()
            .flatten()
            .filter(|t| {
                std::fs::read_to_string(t.path().join("comm")).is_ok_and(|c| c.trim() == name)
            })
            .map(|t| t.file_name().to_string_lossy().into_owned())
            .collect()
    }

    /// `run` called as a library returns with its signal thread ended, so it leaves no thread
    /// behind that would forward a later signal to a namespace that is gone. Other tests run
    /// `run` alongside, each with a signal thread of its own, so this one follows its own by ID.
    #[test]
    fn the_signal_thread_ends_when_the_run_does() {
        let mut group = Command::new("/usr/bin/sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .unwrap();
        let pid = Pid::from_raw(group.id() as i32).unwrap();
        let before = threads_named(SIGNAL_THREAD);
        let forwarder = Forwarder::start(
            super::Signals::new([super::SIGTERM]).unwrap(),
            Arc::new(AtomicI32::new(0)),
            pid,
            PathBuf::from("/nonexistent"),
        )
        .unwrap();
        let deadline = || std::time::Instant::now() + std::time::Duration::from_secs(5);
        // A thread takes its name once it runs.
        let mut own = Vec::new();
        let named = crate::inner::eventually(deadline(), || {
            own = threads_named(SIGNAL_THREAD)
                .difference(&before)
                .cloned()
                .collect();
            !own.is_empty()
        });
        assert!(named, "control: the thread runs");
        forwarder.stop();
        // A joined thread can stay listed a moment while the kernel reaps it.
        let gone = crate::inner::eventually(deadline(), || {
            let now = threads_named(SIGNAL_THREAD);
            own.iter().all(|tid| !now.contains(tid))
        });
        let _ = group.kill();
        let _ = group.wait();
        assert!(gone, "the signal thread outlived the run: {own:?}");
    }

    /// Settings for a lab at `root` whose jail entry is `entry`.
    fn settings(root: &Path, entry: &Path) -> Settings {
        for dir in ["project", "private", "state", "exit", "home", "tools"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        std::fs::set_permissions(root.join("private"), PermissionsExt::from_mode(0o700)).unwrap();
        std::fs::create_dir_all(root.join("private/mnt")).unwrap();
        std::fs::create_dir_all(root.join("private/git")).unwrap();
        let file = root.join("settings.json");
        let mut tools = crate::tools::lab::json(root);
        tools["entry"] = serde_json::json!(entry);
        let json = serde_json::json!({
            "project": root.join("project"),
            "private": root.join("private"),
            "state": root.join("state"),
            "socket": root.join("exit/sock"),
            "home": root.join("home"),
            "provider": "/usr/bin/true",
            "tools": tools,
        });
        std::fs::write(&file, json.to_string()).unwrap();
        Settings::load(&file).unwrap()
    }

    /// An entry installed with the system, below `/usr`, is already in the jail: binding it again
    /// would be refused by the jail, so every start would fail. One elsewhere is bound read-only.
    #[test]
    fn an_entry_below_the_system_folders_is_not_bound_again() {
        let lab = tempfile::tempdir().unwrap();
        let root = lab.path().canonicalize().unwrap();
        let prepared = Prepared { owner: None };
        let system = settings(&root, Path::new("/usr/bin/true"));
        let jail = |settings: &Settings| {
            Jail::new(
                spec(settings, &prepared, &[], super::NO_TOKEN).unwrap(),
                &settings.home,
            )
        };
        jail(&system).expect("a jail with the system's entry");
        let tool = root.join("tools/entry");
        std::fs::write(&tool, "").unwrap();
        let own = settings(&root, &tool);
        let args = jail(&own).expect("a jail").args();
        assert!(args.iter().any(|a| Path::new(a) == tool), "bound read-only");
    }

    /// The folder counts, not its name: a link to it is it, and the one above or below is not.
    #[test]
    fn the_project_is_told_from_any_other_folder() {
        let here = std::env::current_dir().unwrap();
        let lab = tempfile::tempdir().unwrap();
        let link = lab.path().join("link");
        std::os::unix::fs::symlink(&here, &link).unwrap();
        for (project, runs) in [
            (here.as_path(), true),
            (&link, true),
            (here.parent().unwrap(), false),
            (&here.join("src"), false),
            (lab.path(), false),
        ] {
            assert_eq!(
                super::runs_in(project).unwrap(),
                runs,
                "{}",
                project.display()
            );
        }
        assert!(super::runs_in(&lab.path().join("none")).is_err());
    }

    #[test]
    fn a_process_group_comes_from_its_stat_even_for_a_kernel_thread() {
        let own = rustix::process::getpgrp().as_raw_nonzero().get();
        assert_eq!(super::group_of(Path::new("/proc/self")), Some(own));
        // kthreadd: group 0, which `getpgid` asserts never happens.
        assert_eq!(super::group_of(Path::new("/proc/2")), Some(0));
    }
}
