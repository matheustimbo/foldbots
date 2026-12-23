//! The launcher's half inside the mount namespace: it mounts the filter there, starts the jail
//! over the mount without any capability, and unmounts when the jail ends.

use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, getpid, kill_process};
use rustix::thread::{CapabilitySet, CapabilitySets, clear_ambient_capability_set};
use serde::{Deserialize, Serialize};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;

use crate::args::{self, Own};
use crate::handoff::{self, Launcher, PLAN_FD};
use crate::input::Filter;
use crate::mounts::{filter_mounted_here, mounted_here};
use crate::owner::{Error, error};
use crate::pump::{Pump, Refused};
use crate::refused::What;
use crate::settings::LABEL_ENV;

/// How long the filter may take to say it is ready and to show in `mountinfo`.
pub const READY_DEADLINE: Duration = Duration::from_secs(30);
/// How long the filter may take to stop once asked, past its own deadline.
pub const STOP_DEADLINE: Duration = Duration::from_secs(10);
/// The status the launcher exits with when it fails itself: it could not start the provider, or
/// could not confirm the filter's unmount after the run.
pub const LAUNCH_FAILED: i32 = 125;
/// The status the launcher exits with when the filter ended while the jail ran, which the
/// launcher then ended.
pub const FILTER_DIED: i32 = 124;

/// The status the launcher exits with when it ended the run for what the engine sent: an argument
/// or a line of the standard input that is refused. Why is in the settings' private folder
/// ([`crate::refused`]).
pub const INPUT_REFUSED: i32 = 123;

/// What the host half hands to this one. No `Debug`: the engine's arguments may hold credentials.
#[derive(Serialize, Deserialize)]
pub struct Plan {
    /// The first field: [`handoff::reap`] knows a bot's plan by how it begins.
    pub mount: PathBuf,
    /// The filter's program and arguments.
    pub daemon: Vec<String>,
    /// `PATH` for the filter: the settings' search path, never the caller's.
    pub path: String,
    /// The FUSE mount helper, by its absolute path, which the filter runs as `FUSERMOUNT_PATH`
    /// instead of searching `PATH` for it.
    pub fusermount: PathBuf,
    /// The settings' label, carried in the filter's environment.
    pub label: Option<String>,
    pub bwrap: PathBuf,
    /// Bubblewrap's arguments for the jail.
    pub jail: Vec<String>,
    /// The provider's standard input: what judges it, and where a refusal goes.
    pub input: Input,
    /// The launcher's own user, mount and PID namespaces, from [`namespaces`]. The inner half
    /// runs in none of them.
    pub launcher_namespaces: Vec<String>,
}

/// What makes the filter of the provider's standard input.
#[derive(Serialize, Deserialize)]
pub struct Input {
    /// The engine's arguments as they came, whose credentials the filter must know.
    pub args: Vec<String>,
    pub own: Own,
    /// The launcher was started in another folder than the bot's project.
    pub elsewhere: bool,
    /// The folder a refusal is left in.
    pub refused: PathBuf,
}

impl Input {
    fn filter(&self) -> Result<Filter, Error> {
        args::provider(&self.args, &self.own)
            .map(|start| start.input.elsewhere(self.elsewhere))
            .map_err(|e| error!("the engine's arguments: {e}"))
    }
}

/// The namespaces the inner half must not share with the launcher.
const NAMESPACES: [&str; 3] = ["user", "mnt", "pid"];

/// This process's user, mount and PID namespaces, as `/proc/self/ns` names them.
pub fn namespaces() -> Result<Vec<String>, Error> {
    NAMESPACES
        .iter()
        .map(|kind| {
            let link = format!("/proc/self/ns/{kind}");
            std::fs::read_link(&link)
                .map_err(|e| error!("cannot read {link}: {e}"))
                .map(|target| target.to_string_lossy().into_owned())
        })
        .collect()
}

impl Plan {
    /// The plan the launcher left on [`PLAN_FD`], whole, from an inner half that runs in
    /// namespaces of its own. A plan cut short does not parse, and a run in any of the
    /// launcher's namespaces means bubblewrap did not make them: either stops the inner half
    /// before it starts anything.
    pub fn read() -> Result<Plan, Error> {
        let path = format!("/proc/self/fd/{PLAN_FD}");
        let bytes = std::fs::read(&path).map_err(|e| error!("cannot read the plan: {e}"))?;
        let plan = Plan::parse(&bytes)?;
        plan.apart(&namespaces()?)?;
        Ok(plan)
    }

    fn parse(bytes: &[u8]) -> Result<Plan, Error> {
        serde_json::from_slice(bytes).map_err(|e| error!("the plan: {e}"))
    }

    /// Fails unless `own` names other namespaces than the launcher's, kind by kind.
    fn apart(&self, own: &[String]) -> Result<(), Error> {
        if own.len() != NAMESPACES.len() || self.launcher_namespaces.len() != NAMESPACES.len() {
            return Err(error!("the plan does not name the launcher's namespaces"));
        }
        for ((kind, own), launcher) in NAMESPACES.iter().zip(own).zip(&self.launcher_namespaces) {
            if own == launcher {
                return Err(error!(
                    "the inner half runs in the launcher's {kind} namespace: bubblewrap did not make its own"
                ));
            }
        }
        Ok(())
    }
}

/// Runs the plan and returns the status to exit with: the jail's, or 128 plus the stop signal,
/// or [`INPUT_REFUSED`], or [`FILTER_DIED`], or [`LAUNCH_FAILED`].
///
/// It starts nothing before it holds the launcher's lock itself, which it keeps to the end: with
/// the launcher gone by then it holds none and starts nothing, and with the launcher gone later no
/// other session starts beside it.
///
/// Capabilities are a thread's own, so the order matters: the filter starts from this process's
/// one thread, which then drops every capability before any other thread exists. The signal
/// handler is registered first, and the thread that reads it starts after the drop, as do the one
/// that waits for the launcher's end, the one that reads the filter's ready line and the one that
/// carries the provider's standard input.
/// No thread of the inner half holds `CAP_SYS_ADMIN` while the jail runs
/// (`inner_half_threads_hold_no_capability` reads them from the host).
pub fn run(plan: &Plan) -> i32 {
    let stop = Arc::new(AtomicI32::new(0));
    let jail_pid = Arc::new(AtomicU32::new(0));
    let failed = |e: Error| {
        crate::say(&e.to_string());
        LAUNCH_FAILED
    };
    let filter = match plan.input.filter() {
        Ok(filter) => filter,
        Err(e) => return failed(e),
    };
    let signals = match Signals::new([SIGTERM, SIGINT, SIGHUP]) {
        Ok(signals) => signals,
        Err(e) => return failed(error!("cannot watch signals: {e}")),
    };
    let held = Launcher::new().and_then(|launcher| launcher.lock().map(|lock| (launcher, lock)));
    let (launcher, _lock) = match held {
        Ok(held) => held,
        Err(e) => return failed(error!("no lock from the launcher: {e}")),
    };
    let mut daemon = match spawn_filter(plan) {
        Ok(daemon) => daemon,
        Err(e) => return failed(e),
    };
    let started = drop_capabilities()
        .and_then(|()| watch_signals(signals, Arc::clone(&stop), Arc::clone(&jail_pid)))
        .and_then(|()| watch_launcher(launcher))
        .and_then(|()| wait_ready(plan, &mut daemon, &stop));
    if let Err(e) = started {
        let _ = daemon.kill();
        let _ = daemon.wait();
        return failed(e);
    }
    let ended = if let Some(code) = stopped(&stop) {
        Ok(Ended::Jail(code))
    } else {
        run_jail(plan, filter, &mut daemon, &stop, &jail_pid)
    };
    let stopped_cleanly = stop_filter(plan, &mut daemon);
    if let Ok(Ended::Refused(reason)) = &ended {
        crate::refused::tell(&plan.input.refused, What::Run, reason);
    }
    match (ended, stopped_cleanly) {
        (Ok(Ended::Refused(_)), Ok(())) => stopped(&stop).unwrap_or(INPUT_REFUSED),
        (Ok(Ended::Jail(code)), Ok(())) => stopped(&stop).unwrap_or(code),
        (Ok(Ended::FilterDied), Ok(())) => {
            crate::say("the filter ended while the jail ran");
            FILTER_DIED
        }
        (Err(e), _) | (_, Err(e)) => failed(e),
    }
}

/// How the jail's run ended.
enum Ended {
    /// The jail ended with this status.
    Jail(i32),
    /// The filter ended first, and the jail was ended.
    FilterDied,
    /// The standard input was refused, for this reason, and the jail was ended.
    Refused(String),
}

fn stopped(stop: &AtomicI32) -> Option<i32> {
    match stop.load(Ordering::SeqCst) {
        0 => None,
        signal => Some(128 + signal),
    }
}

/// Drops every capability of this process, which must have one thread: capabilities are each
/// thread's own, and a thread started before would keep them.
fn drop_capabilities() -> Result<(), Error> {
    let status = std::fs::read_to_string("/proc/self/status")
        .map_err(|e| error!("cannot read this process's status: {e}"))?;
    let threads = status
        .lines()
        .find_map(|line| line.strip_prefix("Threads:"))
        .map(str::trim);
    if threads != Some("1") {
        return Err(error!(
            "the inner half has {} threads before it drops its capabilities, not 1",
            threads.unwrap_or("an unknown number of")
        ));
    }
    clear_ambient_capability_set().map_err(|e| error!("cannot clear capabilities: {e}"))?;
    rustix::thread::set_capabilities(
        None,
        CapabilitySets {
            effective: CapabilitySet::empty(),
            permitted: CapabilitySet::empty(),
            inheritable: CapabilitySet::empty(),
        },
    )
    .map_err(|e| error!("cannot drop capabilities: {e}"))
}

/// A stop signal is recorded, and ends the jail when it runs. The filter is stopped after.
fn watch_signals(
    mut signals: Signals,
    stop: Arc<AtomicI32>,
    jail_pid: Arc<AtomicU32>,
) -> Result<(), Error> {
    std::thread::Builder::new()
        .name("signals".into())
        .spawn(move || {
            for signal in signals.forever() {
                stop.store(signal, Ordering::SeqCst);
                let pid = jail_pid.load(Ordering::SeqCst);
                if let Some(pid) = Pid::from_raw(pid as i32) {
                    let _ = kill_process(pid, Signal::KILL);
                }
            }
        })
        .map(|_| ())
        .map_err(|e| error!("cannot start the signal thread: {e}"))
}

/// Stops this half when the launcher ends, as a stop signal does. The kernel ends the namespace
/// with its bubblewrap, and that one with the launcher, but each only from the moment it asked to.
fn watch_launcher(launcher: Launcher) -> Result<(), Error> {
    std::thread::Builder::new()
        .name("launcher".into())
        .spawn(move || {
            launcher.ended();
            let _ = kill_process(getpid(), Signal::TERM);
        })
        .map(|_| ())
        .map_err(|e| error!("cannot start the thread that watches the launcher: {e}"))
}

/// Starts the filter with its arguments on standard input and the plan's environment.
fn spawn_filter(plan: &Plan) -> Result<Child, Error> {
    let (program, args) = plan
        .daemon
        .split_first()
        .ok_or_else(|| error!("the plan names no filter"))?;
    let mut list: Vec<&str> = args.iter().map(String::as_str).collect();
    list.push(gitfilter::ARGS_END);
    let list = handoff::nul_list(&list)
        .and_then(|list| handoff::sealed("foldbots-filter-args", &list))
        .map_err(|e| error!("the filter's arguments: {e}"))?;
    let mut command = Command::new(program);
    command
        .arg(gitfilter::ARGS_ON_STDIN)
        .env_clear()
        .env("PATH", &plan.path)
        .env("FUSERMOUNT_PATH", &plan.fusermount);
    if let Some(label) = &plan.label {
        command.env(LABEL_ENV, label);
    }
    command
        .stdin(std::fs::File::from(list))
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| error!("cannot start the filter {program}: {e}"))
}

/// Waits for the filter's ready line and its mount in this namespace's `mountinfo`. A stop
/// signal ends the wait without an error, so the caller stops the filter.
fn wait_ready(plan: &Plan, daemon: &mut Child, stop: &AtomicI32) -> Result<(), Error> {
    let stdout = daemon
        .stdout
        .take()
        .ok_or_else(|| error!("the filter has no output"))?;
    let (lines, first) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let _ = lines.send(line);
        }
    });
    let expected = format!("ready {}", plan.mount.display());
    let deadline = Instant::now() + READY_DEADLINE;
    let ready = loop {
        if stopped(stop).is_some() {
            break false;
        }
        match first.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(line)) => break line == expected,
            Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => break false,
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() > deadline => break false,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    };
    let shown = ready && eventually(deadline, || mounted_here(&plan.mount).unwrap_or(false));
    if !shown && stopped(stop).is_none() {
        return Err(error!(
            "the filter did not mount {} within {READY_DEADLINE:?}",
            plan.mount.display()
        ));
    }
    Ok(())
}

/// Runs the jail and waits for it, once the filter is still alive and the mount point holds its
/// mount: the last mount there, of the filter's file system type. If the filter ends first, the
/// jail is ended. The jail's standard input is a pipe that only this process writes, and only
/// what `filter` gives.
fn run_jail(
    plan: &Plan,
    filter: Filter,
    daemon: &mut Child,
    stop: &AtomicI32,
    jail_pid: &AtomicU32,
) -> Result<Ended, Error> {
    let mut command = jail_command(plan)?;
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    if daemon.try_wait().ok().flatten().is_some() {
        return Ok(Ended::FilterDied);
    }
    if !filter_mounted_here(&plan.mount)? {
        return Err(error!(
            "{} does not hold the filter's mount right before the jail starts",
            plan.mount.display()
        ));
    }
    let mut jail = command
        .spawn()
        .map_err(|e| error!("cannot start {}: {e}", plan.bwrap.display()))?;
    jail_pid.store(jail.id(), Ordering::SeqCst);
    if stopped(stop).is_some() {
        let _ = jail.kill();
    }
    let pump = jail
        .stdin
        .take()
        .ok_or_else(|| error!("the jail has no standard input"))
        .and_then(|pipe| Pump::start(|| std::io::stdin().lock(), pipe, filter));
    let ended = pump.and_then(|pump| watch(&mut jail, daemon, pump));
    // Whatever ended the wait, the jail is gone before anything else happens.
    let _ = jail.kill();
    let _ = jail.wait();
    ended.map(|(ended, _pipe)| ended)
}

/// Waits until the jail or the filter ends or the input is refused. A refusal keeps the
/// provider's pipe, for the caller to close once the jail is gone.
fn watch(
    jail: &mut Child,
    daemon: &mut Child,
    mut pump: Pump<ChildStdin>,
) -> Result<(Ended, Option<Refused<ChildStdin>>), Error> {
    loop {
        let status = jail
            .try_wait()
            .map_err(|e| error!("wait for the jail: {e}"))?;
        // Asked after the jail: a provider may end by itself right after a line is refused.
        let wait = Duration::from_millis(if status.is_some() { 0 } else { 20 });
        if let Some(refused) = pump.refused(wait) {
            return Ok((Ended::Refused(refused.reason.clone()), Some(refused)));
        }
        if let Some(status) = status {
            return Ok((Ended::Jail(exit_code(status)), None));
        }
        if daemon.try_wait().ok().flatten().is_some() {
            return Ok((Ended::FilterDied, None));
        }
    }
}

/// The jail's bubblewrap, with its options and filter on descriptors of its own. A list with no
/// command is refused.
fn jail_command(plan: &Plan) -> Result<jail::JailCommand, Error> {
    let args: Vec<OsString> = plan.jail.iter().map(OsString::from).collect();
    jail::bwrap_command(&plan.bwrap, &args).map_err(|e| error!("the jail's command: {e}"))
}

/// Asks the filter to stop, waits for it, and confirms nothing is mounted at the mount point.
fn stop_filter(plan: &Plan, daemon: &mut Child) -> Result<(), Error> {
    if let Some(pid) = Pid::from_raw(daemon.id() as i32) {
        let _ = kill_process(pid, Signal::TERM);
    }
    let deadline = Instant::now() + gitfilter::limits::STOP_DEADLINE + STOP_DEADLINE;
    if !eventually(deadline, || daemon.try_wait().ok().flatten().is_some()) {
        let _ = daemon.kill();
        let _ = daemon.wait();
    }
    if eventually(Instant::now() + STOP_DEADLINE, || {
        mounted_here(&plan.mount).is_ok_and(|mounted| !mounted)
    }) {
        Ok(())
    } else {
        Err(error!(
            "{} is still mounted after the filter stopped",
            plan.mount.display()
        ))
    }
}

pub fn exit_code(status: std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    match (status.code(), status.signal()) {
        (Some(code), _) => code,
        (None, Some(signal)) => 128 + signal,
        (None, None) => LAUNCH_FAILED,
    }
}

pub fn eventually(deadline: Instant, mut check: impl FnMut() -> bool) -> bool {
    loop {
        if check() {
            return true;
        }
        if Instant::now() > deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicI32, AtomicU32};
    use std::time::Duration;

    use super::{Ended, Input, Plan, jail_command, namespaces, run_jail, watch};
    use crate::args::Own;
    use crate::input::Filter;
    use crate::pump::Pump;

    fn plan(launcher_namespaces: Vec<String>, jail: &[&str]) -> Plan {
        Plan {
            mount: "/lab/private/mnt".into(),
            daemon: vec!["/usr/bin/foldbots-gitfilter".into()],
            path: "/usr/bin".into(),
            fusermount: "/usr/bin/fusermount3".into(),
            label: None,
            bwrap: "/usr/bin/bwrap".into(),
            jail: jail.iter().map(|a| (*a).to_owned()).collect(),
            input: Input {
                args: vec!["--version".into()],
                own: Own::default(),
                elsewhere: false,
                refused: "/lab/private/refused".into(),
            },
            launcher_namespaces,
        }
    }

    #[test]
    fn an_inner_half_in_any_of_the_launchers_namespaces_refuses_to_run() {
        let own = namespaces().expect("this process's namespaces");
        assert_eq!(own.len(), 3);
        assert!(plan(own.clone(), &[]).apart(&own).is_err());
        for kind in 0..3 {
            let mut launcher: Vec<String> = own.iter().map(|n| format!("{n}-other")).collect();
            launcher[kind] = own[kind].clone();
            assert!(plan(launcher, &[]).apart(&own).is_err(), "kind {kind}");
        }
        let launcher: Vec<String> = own.iter().map(|n| format!("{n}-other")).collect();
        plan(launcher, &[])
            .apart(&own)
            .expect("namespaces of its own");
        assert!(plan(Vec::new(), &[]).apart(&own).is_err(), "none named");
    }

    /// One line outside the table, and word of when it was read to its end.
    struct OneLine(std::io::Cursor<&'static [u8]>, std::sync::mpsc::Sender<()>);

    impl std::io::Read for OneLine {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(into)
        }
    }

    impl Drop for OneLine {
        fn drop(&mut self) {
            let _ = self.1.send(());
        }
    }

    /// A provider that ends by itself as its line is refused hides nothing: the run ended for the
    /// refusal, not with the provider's own status.
    #[test]
    fn a_refusal_stands_when_the_provider_ended_first() {
        let mut provider = Command::new("/usr/bin/true")
            .stdin(Stdio::piped())
            .spawn()
            .expect("a provider");
        let pipe = provider.stdin.take().expect("its pipe");
        provider.wait().expect("its end");
        let mut daemon = Command::new("/usr/bin/sleep")
            .arg("60")
            .spawn()
            .expect("a filter");
        let (read, done) = std::sync::mpsc::channel();
        let line = move || OneLine(std::io::Cursor::new(b"{}\n"), read);
        let pump = Pump::start(line, pipe, Filter::default()).expect("a pump");
        done.recv_timeout(Duration::from_secs(30))
            .expect("the line read");
        // The thread says why right after it let the input go.
        std::thread::sleep(Duration::from_millis(300));
        let ended = watch(&mut provider, &mut daemon, pump);
        let _ = daemon.kill();
        let _ = daemon.wait();
        assert!(matches!(ended, Ok((Ended::Refused(_), Some(_)))));
    }

    #[test]
    fn a_plan_cut_short_anywhere_is_refused() {
        let whole = serde_json::to_vec(&plan(
            vec!["user:[1]".into(), "mnt:[2]".into(), "pid:[3]".into()],
            &["--unshare-net", "--", "/entry"],
        ))
        .expect("a plan");
        Plan::parse(&whole).expect("whole");
        for at in 0..whole.len() {
            assert!(Plan::parse(&whole[..at]).is_err(), "cut at {at}");
        }
    }

    /// The filter's whole environment: the plan's search path, the mount helper by its path, so
    /// the filter never searches for it, and the label. A stand-in filter records it and ends
    /// without a ready line, which the start reports.
    #[test]
    fn the_filter_gets_the_search_path_the_mount_helper_and_the_label_alone() {
        let lab = tempfile::tempdir().expect("a folder");
        let recorder = lab.path().join("filter");
        let out = lab.path().join("env");
        std::fs::write(
            &recorder,
            format!(
                "#!/bin/sh
/usr/bin/env >{}
",
                out.display()
            ),
        )
        .expect("a script");
        std::fs::set_permissions(&recorder, std::fs::Permissions::from_mode(0o755)).expect("0755");
        let mut plan = plan(Vec::new(), &[]);
        plan.daemon = vec![recorder.display().to_string()];
        plan.label = Some("lab-label".into());
        let mut tries = 0;
        // Another test's fork can hold the script open for writing until it execs.
        let mut filter = loop {
            match super::spawn_filter(&plan) {
                Ok(filter) => break filter,
                Err(e) => {
                    tries += 1;
                    assert!(e.0.contains("Text file busy") && tries < 100, "{e}");
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        };
        filter.wait().expect("the stand-in filter");
        let env = std::fs::read_to_string(&out).expect("the filter's environment");
        let expected = [
            "FOLDBOTS_LAUNCH_LABEL=lab-label",
            "FUSERMOUNT_PATH=/usr/bin/fusermount3",
            "PATH=/usr/bin",
        ];
        let lines: Vec<&str> = env
            .lines()
            .filter(|l| !["PWD=", "SHLVL=", "_="].iter().any(|p| l.starts_with(p)))
            .collect();
        // Only counts leave the test: the caller's environment is not the lab's to print.
        let others = lines.iter().filter(|l| !expected.contains(l)).count();
        assert_eq!(others, 0, "{others} variables beyond the expected ones");
        for line in expected {
            assert!(lines.contains(&line), "missing: {line}");
        }
    }

    /// Right before the jail starts, the filter must still run and the mount point must hold
    /// its mount. A stand-in bubblewrap records whether it ran; the control runs it directly.
    #[test]
    fn the_jail_starts_only_over_a_live_filters_mount() {
        let lab = tempfile::tempdir().expect("a folder");
        let ran = lab.path().join("ran");
        let bwrap = lab.path().join("bwrap");
        std::fs::write(&bwrap, format!("#!/bin/sh\ntouch {}\n", ran.display())).expect("a script");
        std::fs::set_permissions(&bwrap, std::fs::Permissions::from_mode(0o755)).expect("0755");
        let mut plan = plan(Vec::new(), &["--", "/entry"]);
        plan.bwrap = bwrap;
        plan.mount = lab.path().join("mnt");
        std::fs::create_dir(&plan.mount).expect("the mount point");
        let (stop, jail_pid) = (AtomicI32::new(0), AtomicU32::new(0));

        let mut ended = Command::new("/usr/bin/true").spawn().expect("a filter");
        ended.wait().expect("it ends");
        let end = run_jail(&plan, Filter::default(), &mut ended, &stop, &jail_pid).expect("an end");
        assert!(matches!(end, Ended::FilterDied), "a filter that ended");
        assert!(!ran.exists(), "the jail started after the filter ended");

        let mut live = Command::new("/usr/bin/sleep")
            .arg("30")
            .spawn()
            .expect("a filter");
        let refused = run_jail(&plan, Filter::default(), &mut live, &stop, &jail_pid);
        let _ = live.kill();
        let _ = live.wait();
        let error = refused
            .err()
            .expect("a mount point without the filter's mount");
        assert!(
            error.0.contains("does not hold the filter's mount"),
            "{error}"
        );
        assert!(!ran.exists(), "the jail started over a plain folder");

        let mut tries = 0;
        // Another test's fork can hold the script open for writing until it execs.
        let mut control = loop {
            match jail_command(&plan).expect("the command").spawn() {
                Ok(child) => break child,
                Err(e) => {
                    tries += 1;
                    assert!(e.raw_os_error() == Some(26) && tries < 100, "{e}");
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        };
        control.wait().expect("the stand-in");
        assert!(ran.exists(), "control: the stand-in bubblewrap did not run");
    }

    #[test]
    fn a_jail_list_with_no_command_is_refused() {
        for jail in [&[][..], &["--unshare-net"], &["--unshare-net", "--"]] {
            assert!(jail_command(&plan(Vec::new(), jail)).is_err(), "{jail:?}");
        }
    }
}
