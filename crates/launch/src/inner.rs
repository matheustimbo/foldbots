//! The launcher's half inside the mount namespace: it mounts the filter there, starts the jail
//! over the mount without any capability, and unmounts when the jail ends.

use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process};
use rustix::thread::{CapabilitySet, CapabilitySets, clear_ambient_capability_set};
use serde::{Deserialize, Serialize};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};

use crate::handoff::{self, PLAN_FD};
use crate::mounts::mounted_here;
use crate::owner::{Error, error};

/// How long the filter may take to say it is ready and to show in `mountinfo`.
pub const READY_DEADLINE: Duration = Duration::from_secs(30);
/// How long the filter may take to stop once asked, past its own deadline.
pub const STOP_DEADLINE: Duration = Duration::from_secs(10);
/// The status the launcher exits with when it fails itself.
pub const LAUNCH_FAILED: i32 = 125;

/// What the host half hands to this one.
#[derive(Debug, Serialize, Deserialize)]
pub struct Plan {
    pub mount: PathBuf,
    /// The filter's program and arguments.
    pub daemon: Vec<String>,
    /// `PATH` for the filter, which finds `fusermount3` there.
    pub path: String,
    pub bwrap: PathBuf,
    /// Bubblewrap's arguments for the jail.
    pub jail: Vec<String>,
    /// The launcher's own user, mount and PID namespaces, from [`namespaces`]. The inner half
    /// runs in none of them.
    pub launcher_namespaces: Vec<String>,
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
/// or [`LAUNCH_FAILED`].
pub fn run(plan: &Plan) -> i32 {
    let stop = Arc::new(AtomicI32::new(0));
    let jail_pid = Arc::new(AtomicU32::new(0));
    if let Err(e) = watch_signals(Arc::clone(&stop), Arc::clone(&jail_pid)) {
        eprintln!("foldbots-launch: {e}");
        return LAUNCH_FAILED;
    }
    let mut daemon = match start_filter(plan, &stop) {
        Ok(daemon) => daemon,
        Err(e) => {
            eprintln!("foldbots-launch: {e}");
            return LAUNCH_FAILED;
        }
    };
    let status = if let Some(code) = stopped(&stop) {
        Ok(code)
    } else {
        run_jail(plan, &mut daemon, &stop, &jail_pid)
    };
    let stopped_cleanly = stop_filter(plan, &mut daemon);
    match (status, stopped_cleanly) {
        (Ok(code), Ok(())) => stopped(&stop).unwrap_or(code),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("foldbots-launch: {e}");
            LAUNCH_FAILED
        }
    }
}

fn stopped(stop: &AtomicI32) -> Option<i32> {
    match stop.load(Ordering::SeqCst) {
        0 => None,
        signal => Some(128 + signal),
    }
}

/// A stop signal is recorded, and ends the jail when it runs. The filter is stopped after.
fn watch_signals(stop: Arc<AtomicI32>, jail_pid: Arc<AtomicU32>) -> Result<(), Error> {
    let mut signals = signal_hook::iterator::Signals::new([SIGTERM, SIGINT, SIGHUP])
        .map_err(|e| error!("cannot watch signals: {e}"))?;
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

fn start_filter(plan: &Plan, stop: &AtomicI32) -> Result<Child, Error> {
    let (program, args) = plan
        .daemon
        .split_first()
        .ok_or_else(|| error!("the plan names no filter"))?;
    let mut list: Vec<&str> = args.iter().map(String::as_str).collect();
    list.push(gitfilter::ARGS_END);
    let list = handoff::nul_list(&list)
        .and_then(|list| handoff::sealed("foldbots-filter-args", &list))
        .map_err(|e| error!("the filter's arguments: {e}"))?;
    let mut daemon = Command::new(program)
        .arg(gitfilter::ARGS_ON_STDIN)
        .env_clear()
        .env("PATH", &plan.path)
        .stdin(std::fs::File::from(list))
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| error!("cannot start the filter {program}: {e}"))?;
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
        let _ = daemon.kill();
        let _ = daemon.wait();
        return Err(error!(
            "the filter did not mount {} within {READY_DEADLINE:?}",
            plan.mount.display()
        ));
    }
    Ok(daemon)
}

/// Drops every capability this thread holds in the namespace, then runs the jail and waits for
/// it. If the filter ends first, the jail is ended.
fn run_jail(
    plan: &Plan,
    daemon: &mut Child,
    stop: &AtomicI32,
    jail_pid: &AtomicU32,
) -> Result<i32, Error> {
    clear_ambient_capability_set().map_err(|e| error!("cannot clear capabilities: {e}"))?;
    rustix::thread::set_capabilities(
        None,
        CapabilitySets {
            effective: CapabilitySet::empty(),
            permitted: CapabilitySet::empty(),
            inheritable: CapabilitySet::empty(),
        },
    )
    .map_err(|e| error!("cannot drop capabilities: {e}"))?;
    let mut command = jail_command(plan)?;
    command
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    let mut jail = command
        .spawn()
        .map_err(|e| error!("cannot start {}: {e}", plan.bwrap.display()))?;
    jail_pid.store(jail.id(), Ordering::SeqCst);
    if stopped(stop).is_some() {
        let _ = jail.kill();
    }
    loop {
        if let Some(status) = jail
            .try_wait()
            .map_err(|e| error!("wait for the jail: {e}"))?
        {
            return Ok(exit_code(status));
        }
        if daemon.try_wait().ok().flatten().is_some() {
            let _ = jail.kill();
            let _ = jail.wait();
            return Err(error!("the filter ended while the jail ran"));
        }
        std::thread::sleep(Duration::from_millis(20));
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
    use super::{Plan, jail_command, namespaces};

    fn plan(launcher_namespaces: Vec<String>, jail: &[&str]) -> Plan {
        Plan {
            mount: "/lab/private/mnt".into(),
            daemon: vec!["/usr/bin/foldbots-gitfilter".into()],
            path: "/usr/bin".into(),
            bwrap: "/usr/bin/bwrap".into(),
            jail: jail.iter().map(|a| (*a).to_owned()).collect(),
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

    #[test]
    fn a_jail_list_with_no_command_is_refused() {
        for jail in [&[][..], &["--unshare-net"], &["--unshare-net", "--"]] {
            assert!(jail_command(&plan(Vec::new(), jail)).is_err(), "{jail:?}");
        }
    }
}
