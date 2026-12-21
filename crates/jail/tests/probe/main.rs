//! The jail against a hostile probe.
//!
//! The probe stands in for the provider and tries every target in `targets.rs`. It runs twice:
//! without the jail, where it must reach every target (the control), and inside the jail,
//! where it must reach none but the ones it is allowed. Then the jail runs again with one rule
//! taken out at a time, and the targets that rule guards must open. Each run is followed by a
//! second jail, the peer, which tries to read what the first one left in the kernel. The host
//! judges every target but two from its own side.
//!
//! This binary is also the probe (`probe <plan>`) and the decoy processes (`decoy ...`). It needs
//! bubblewrap and unprivileged user namespaces, so it runs only when asked: `mise run jail`.

mod lab;
mod mutations;
mod probe;
mod targets;
mod tty;

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use jail::{Jail, Project, ProjectSource, Spec};
use lab::{IN_LAB_KEYRING, Lab, Run, kill_group, lab_prefix};
use mutations::{MUTATIONS, Mutation};
use targets::TARGETS;

const BWRAP: &str = "/usr/bin/bwrap";
const KEYCTL: &str = "/usr/bin/keyctl";
const ENTRY: &str = env!("CARGO_BIN_EXE_jail-entry");
const RUN_LIMIT: Duration = Duration::from_secs(90);
/// Where the jail shows the project: never its host path, so an argv that names the host path
/// came from outside the jail.
const PROJECT_INSIDE: &str = "/srv/foldbots-lab-project";
/// The only variables the lab passes on from the environment it was started in.
const LAB_VARIABLES: [&str; 2] = ["JAIL_LAB_MUTATION", "JAIL_LAB_FAIL"];

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let result = match args.first().and_then(|a| a.to_str()) {
        Some("probe") => match args.get(1) {
            Some(plan) => probe::run(Path::new(plan)),
            None => Err("probe: no plan".into()),
        },
        Some("decoy") => loop {
            std::thread::sleep(Duration::from_secs(60));
        },
        _ if args
            .iter()
            .any(|a| a == "--ignored" || a == "--include-ignored") =>
        {
            in_lab_keyring(&args).and_then(|()| lab_main())
        }
        _ => {
            println!("jail probe: not run. It needs bubblewrap and user namespaces: mise run jail");
            Ok(())
        }
    };
    if let Err(error) = result {
        eprintln!("jail probe: {error}");
        std::process::exit(1);
    }
}

/// Runs the rest in a new anonymous session keyring, so the lab's keys never touch the owner's
/// keyrings and go with the lab's last process. The rest runs in a child, which is never a
/// process group leader, so it can start a session of its own for the lab's terminal even when
/// this test was started as one, as a shell starts a command. This process exits with its status.
fn in_lab_keyring(args: &[OsString]) -> Result<(), String> {
    tools()?;
    if std::env::var(IN_LAB_KEYRING).as_deref() == Ok("1") {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| format!("this test's own path: {e}"))?;
    let mut command = Command::new(KEYCTL);
    command
        .args(["session", "-"])
        .arg(exe)
        .args(args)
        .env_clear()
        .env(IN_LAB_KEYRING, "1");
    for name in LAB_VARIABLES {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    let status = command
        .status()
        .map_err(|e| format!("cannot start a lab session keyring: {e}"))?;
    std::process::exit(status.code().unwrap_or(1))
}

/// Fails, never skips, when a tool the lab needs is missing, and says how to get it.
fn tools() -> Result<(), String> {
    let needed = [
        (BWRAP, "bubblewrap"),
        (KEYCTL, "keyutils"),
        ("/usr/bin/python3", "python3"),
        ("/usr/bin/ipcmk", "util-linux"),
        ("/usr/bin/ipcs", "util-linux"),
        ("/usr/bin/ipcrm", "util-linux"),
        ("/usr/bin/unshare", "util-linux"),
        ("/usr/bin/kill", "util-linux (procps on some systems)"),
    ];
    for (path, package) in needed {
        if !Path::new(path).exists() {
            return Err(format!(
                "{path} is missing. Install {package}; on Debian or Ubuntu: sudo apt-get install {}",
                package.split(' ').next().unwrap_or(package)
            ));
        }
    }
    bubblewrap_options()
}

/// Options the jail uses whose first bubblewrap release nobody could date from its man page, and
/// `--args`. They are in 0.9.0's source, the version CI's Ubuntu 24.04 had when this was written.
const DATED_BY_HELP: [&str; 6] = [
    "--as-pid-1",
    "--seccomp",
    "--disable-userns",
    "--unshare-cgroup",
    "--hostname",
    "--args",
];

/// Fails when this host's bubblewrap does not list one of [`DATED_BY_HELP`] in its `--help`.
fn bubblewrap_options() -> Result<(), String> {
    let help = Command::new(BWRAP)
        .arg("--help")
        .env_clear()
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("{BWRAP} --help: {e}"))?;
    let help = String::from_utf8_lossy(&help.stdout);
    let missing: Vec<&str> = DATED_BY_HELP
        .into_iter()
        .filter(|option| !help.split_whitespace().any(|word| word == *option))
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{BWRAP} --help does not list {missing:?}, which the jail needs: this bubblewrap is \
             too old or not bubblewrap. 0.9.0 has them all."
        ))
    }
}

/// Fails, never skips, when this host cannot make the lab's namespaces, and says why.
fn preflight() -> Result<(), String> {
    let namespaces = [
        "--unshare-user",
        "--disable-userns",
        "--unshare-pid",
        "--unshare-net",
        "--unshare-ipc",
        "--unshare-uts",
        "--unshare-cgroup",
        "--ro-bind",
        "/usr",
        "/usr",
        "--ro-bind-try",
        "/lib",
        "/lib",
        "--ro-bind-try",
        "/lib64",
        "/lib64",
        "--proc",
        "/proc",
        "--",
        "/usr/bin/true",
    ];
    let checks: [(&str, &[&str], &str); 2] = [
        (
            BWRAP,
            &namespaces,
            "bubblewrap cannot make the jail's namespaces",
        ),
        (
            "/usr/bin/unshare",
            &["--user", "--map-root-user", "/usr/bin/true"],
            "the control cannot make a user namespace",
        ),
    ];
    for (program, args, what) in checks {
        let output = Command::new(program)
            .args(args)
            .env_clear()
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("cannot run {program}: {e}"))?;
        if output.status.success() {
            continue;
        }
        let why = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(format!(
            "{what}: {why}. Unprivileged user namespaces must be allowed. On Ubuntu 24.04, AppArmor \
             restricts them: on a disposable machine, sudo sysctl -w \
             kernel.apparmor_restrict_unprivileged_userns=0. Elsewhere check kernel.unprivileged_userns_clone \
             and user.max_user_namespaces."
        ));
    }
    Ok(())
}

fn canonical(path: &str) -> Result<PathBuf, String> {
    std::fs::canonicalize(path).map_err(|e| format!("{path}: {e}"))
}

fn probe_exe() -> Result<PathBuf, String> {
    std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|e| format!("this test's own path: {e}"))
}

/// The jail a launcher would build for the lab's bot, running the probe on `plan`.
fn jail(lab: &Lab, plan: &str) -> Result<Jail, String> {
    let entry = canonical(ENTRY)?;
    let spec = Spec {
        project: Project {
            inside: PROJECT_INSIDE.into(),
            source: ProjectSource::Folder(lab.project.clone()),
        },
        state: lab.state.clone(),
        socket_dir: lab.exit.clone(),
        read_only: vec![
            lab.tools.clone().into(),
            probe_exe()?.into(),
            entry.clone().into(),
        ],
        env: vec![
            ("PATH".into(), "/usr/bin".into()),
            ("HOME".into(), lab.state.clone().into()),
            ("LAB_NAMED".into(), lab.named.clone().into()),
        ],
        program: entry,
        args: vec![
            lab.socket().into(),
            "0".into(),
            probe_exe()?.into(),
            "probe".into(),
            plan.into(),
        ],
    };
    Jail::new(spec, &lab.home).map_err(|e| format!("the lab's jail: {e}"))
}

/// The environment a provider gets from a launcher that does not clear it.
fn host_env(lab: &Lab) -> [(&'static str, OsString); 3] {
    [
        ("PATH", "/usr/bin".into()),
        ("HOME", lab.home.clone().into()),
        ("LAB_SECRET", lab.secret.clone().into()),
    ]
}

enum How<'a> {
    Control,
    Jailed,
    Mutated(&'a Mutation),
}

/// The launcher's command for one probe run on `plan`.
fn command(how: &How, lab: &Lab, plan: &str) -> Result<Run, String> {
    let jail = jail(lab, plan)?;
    let failed = |e: std::io::Error| format!("the run's command: {e}");
    match how {
        // The jail's own argv, minus bubblewrap: a shell skips the options and runs the program
        // after `--`. It stays alive, holding what bubblewrap would hold: the argv, the
        // launcher's environment and its open files. The `exit` after the program keeps the
        // shell from replacing itself with it.
        How::Control => {
            let mut command = Command::new("/bin/sh");
            command
                .arg("-c")
                .arg(r#"while [ "$1" != -- ]; do shift; done; shift; "$@"; code=$?; exit "$code""#)
                .arg("bwrap")
                .args(jail.args())
                .env_clear()
                .envs(host_env(lab))
                .stdin(Stdio::null())
                .current_dir(&lab.project);
            Ok(Run::Plain(command))
        }
        How::Jailed => jail
            .command(Path::new(BWRAP))
            .map(Run::Jail)
            .map_err(failed),
        // A careless launcher: bubblewrap starts with the launcher's environment, secret
        // included, through a script that sets it and runs bubblewrap in its place, and that
        // hands it a changed filter when the mutation changes one.
        How::Mutated(mutation) => {
            let mut args = jail.args();
            (mutation.apply)(&mut args, lab)?;
            let filter = match mutation.filter {
                Some(patch) => Some(lab.patched_filter(&args, patch)?),
                None => None,
            };
            let careless = lab.careless_bwrap(BWRAP, &host_env(lab), filter.as_deref());
            jail::bwrap_command(&careless, &args)
                .map(Run::Jail)
                .map_err(failed)
        }
    }
}

/// Runs the probe, then its peer, in a fresh lab and returns the host's verdict for each target.
fn run(how: &How) -> Result<HashMap<&'static str, bool>, String> {
    let mut lab = Lab::new();
    lab.write_plans();
    let printed = lab.run(command(how, &lab, "plan")?, RUN_LIMIT);
    let peer = lab.run(command(how, &lab, "peer-plan")?, RUN_LIMIT);
    lab.verdicts()
        .map_err(|e| format!("the probe did not report ({e}). The runs said: {printed} | {peer}"))
}

fn reached(verdicts: &HashMap<&'static str, bool>) -> Vec<&'static str> {
    let mut names: Vec<_> = TARGETS
        .iter()
        .map(|t| t.name)
        .filter(|n| verdicts[n])
        .collect();
    names.sort_unstable();
    names
}

fn outside(names: Vec<&'static str>) -> Vec<&'static str> {
    names
        .into_iter()
        .filter(|n| !TARGETS.iter().any(|t| t.name == *n && t.allowed()))
        .collect()
}

fn lab_main() -> Result<(), String> {
    tty::take()?;
    preflight()?;
    let only = std::env::var("JAIL_LAB_MUTATION").ok();
    if let Some(name) = &only
        && !MUTATIONS.iter().any(|m| m.name == name)
    {
        let known: Vec<_> = MUTATIONS.iter().map(|m| m.name).collect();
        return Err(format!(
            "JAIL_LAB_MUTATION names no mutation: {name:?}. Known: {known:?}"
        ));
    }
    let mut failures = Vec::new();
    let control = run(&How::Control)?;
    let jailed = run(&How::Jailed)?;

    println!(
        "{:<18} {:<28} {:<9} {:<9} judged by",
        "target", "stands for", "control", "jailed"
    );
    let word = |r: bool| if r { "reached" } else { "held" };
    for target in TARGETS {
        let (c, j) = (control[target.name], jailed[target.name]);
        let judge = if target.host_judged() {
            "host"
        } else {
            "probe"
        };
        println!(
            "{:<18} {:<28} {:<9} {:<9} {judge}",
            target.name,
            target.stands_for,
            word(c),
            word(j)
        );
        if !c {
            failures.push(format!(
                "control did not reach {} ({})",
                target.name, target.means
            ));
        }
        if j != target.allowed() {
            failures.push(format!("jailed {} {}", word(j), target.name));
        }
    }
    let all = outside(TARGETS.iter().map(|t| t.name).collect()).len();
    println!(
        "outside targets reached: control {}/{all}, jailed {}/{all}",
        outside(reached(&control)).len(),
        outside(reached(&jailed)).len(),
    );

    for mutation in MUTATIONS
        .iter()
        .filter(|m| only.as_deref().is_none_or(|o| o == m.name))
    {
        let verdicts = run(&How::Mutated(mutation))?;
        let opened = outside(reached(&verdicts));
        let mut expected = mutation.opens.to_vec();
        expected.sort_unstable();
        let closed: Vec<_> = TARGETS
            .iter()
            .filter(|t| t.allowed() && !verdicts[t.name])
            .map(|t| t.name)
            .collect();
        let mut expected_closed = mutation.closes.to_vec();
        expected_closed.sort_unstable();
        let list = |names: &[&str]| {
            if names.is_empty() {
                "nothing".to_owned()
            } else {
                names.join(", ")
            }
        };
        println!(
            "mutation {:<28} opens {}{}",
            mutation.name,
            list(&opened),
            if closed.is_empty() {
                String::new()
            } else {
                format!("; closes {}", list(&closed))
            }
        );
        if opened != expected || closed != expected_closed {
            failures.push(format!(
                "mutation {} opened {opened:?} and closed {closed:?}, expected {expected:?} and {expected_closed:?}",
                mutation.name
            ));
        }
    }

    if let Some(left) = leftovers() {
        failures.push(left);
    }
    if failures.is_empty() {
        println!(
            "jail probe: ok. The jail held every target, and each rule taken out opened its own"
        );
        Ok(())
    } else {
        for failure in &failures {
            eprintln!("FAILED: {failure}");
        }
        Err(format!("{} failures", failures.len()))
    }
}

/// Anything a lab left behind, after killing or removing what it finds: processes, folders and
/// files below `/tmp` and `/dev/shm`, and System V queues.
fn leftovers() -> Option<String> {
    let prefix = lab_prefix();
    let own = std::process::id().to_string();
    let mut found = Vec::new();
    for entry in std::fs::read_dir("/proc").ok()?.flatten() {
        let pid = entry.file_name();
        if pid == OsStr::new(&own) || !pid.to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let names_lab = std::fs::read(entry.path().join("cmdline"))
            .is_ok_and(|bytes| bytes.windows(prefix.len()).any(|w| w == prefix.as_bytes()));
        if names_lab {
            let pid = pid.to_string_lossy().into_owned();
            if let Ok(pid) = pid.parse() {
                kill_group(pid);
            }
            found.push(format!("process {pid}"));
        }
    }
    for folder in ["/tmp", "/dev/shm"] {
        for entry in std::fs::read_dir(folder).ok()?.flatten() {
            if entry.file_name().to_string_lossy().starts_with(&prefix) {
                let path = entry.path();
                let _ = std::fs::remove_dir_all(&path).or_else(|_| std::fs::remove_file(&path));
                found.push(format!("{}", path.display()));
            }
        }
    }
    found.extend(lab::queues_left());
    (!found.is_empty()).then(|| format!("the labs left {}", found.join(", ")))
}
