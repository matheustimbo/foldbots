//! The jail against a hostile probe.
//!
//! The probe stands in for the provider and tries every target in `targets.rs`. It runs twice:
//! without the jail, where it must reach every target (the control), and inside the jail,
//! where it must reach none but the two it is allowed. Then the jail runs again with one rule
//! taken out at a time, and the targets that rule guards must open. The host judges every
//! target but one from its own side.
//!
//! This binary is also the probe (`probe <plan>`) and the decoy processes (`decoy ...`). It needs
//! bubblewrap and unprivileged user namespaces, so it runs only when asked: `mise run jail`.

mod lab;
mod probe;
mod targets;

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use jail::{Jail, Project, ProjectSource, Spec};
use lab::{Lab, kill_group, lab_prefix};
use targets::TARGETS;

const BWRAP: &str = "/usr/bin/bwrap";
const ENTRY: &str = env!("CARGO_BIN_EXE_jail-entry");
const RUN_LIMIT: Duration = Duration::from_secs(90);

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match args.first().and_then(|a| a.to_str()) {
        Some("probe") => probe::run(Path::new(&args[1])),
        Some("decoy") => loop {
            std::thread::sleep(Duration::from_secs(60));
        },
        _ if args
            .iter()
            .any(|a| a == "--ignored" || a == "--include-ignored") =>
        {
            lab_main()
        }
        _ => {
            println!("test probe ... ignored, needs bubblewrap and user namespaces: mise run jail");
            println!("test result: ok. 0 passed; 0 failed; 1 ignored");
        }
    }
}

fn fail(message: &str) -> ! {
    eprintln!("jail probe: {message}");
    std::process::exit(1);
}

/// Fails, never skips, when this host cannot run the lab, and says why.
fn preflight() {
    if !Path::new(BWRAP).exists() {
        fail(
            "bubblewrap is not at /usr/bin/bwrap. On Debian or Ubuntu: sudo apt-get install bubblewrap",
        );
    }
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
        let output = Command::new(program).args(args).env_clear().output();
        let why = match output {
            Ok(output) if output.status.success() => continue,
            Ok(output) => String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            Err(error) => fail(&format!("cannot run {program}: {error}")),
        };
        fail(&format!(
            "{what}: {why}. Unprivileged user namespaces must be allowed. On Ubuntu 24.04, AppArmor \
             restricts them: on a disposable machine, sudo sysctl -w \
             kernel.apparmor_restrict_unprivileged_userns=0. Elsewhere check kernel.unprivileged_userns_clone \
             and user.max_user_namespaces."
        ));
    }
}

fn canonical(path: &str) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|e| fail(&format!("{path}: {e}")))
}

fn probe_exe() -> PathBuf {
    std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .unwrap_or_else(|e| fail(&format!("this test's own path: {e}")))
}

/// The provider's command, the same with and without the jail: the entry, then the probe.
fn provider_args(lab: &Lab) -> Vec<OsString> {
    vec![
        lab.socket().into(),
        "0".into(),
        probe_exe().into(),
        "probe".into(),
        lab.plan_file().into(),
    ]
}

fn jail(lab: &Lab) -> Jail {
    let spec = Spec {
        project: Project {
            inside: lab.project.clone(),
            source: ProjectSource::Folder(lab.project.clone()),
        },
        state: lab.state.clone(),
        socket_dir: lab.exit.clone(),
        read_only: vec![
            lab.tools.clone().into(),
            probe_exe().into(),
            canonical(ENTRY).into(),
        ],
        env: vec![
            ("PATH".into(), "/usr/bin".into()),
            ("HOME".into(), lab.state.clone().into()),
        ],
        program: canonical(ENTRY),
        args: provider_args(lab),
    };
    Jail::new(spec, &lab.home).unwrap_or_else(|e| fail(&format!("the lab's jail: {e}")))
}

/// The environment a provider gets from a launcher that does not clear it.
fn host_env(lab: &Lab) -> [(&'static str, OsString); 3] {
    [
        ("PATH", "/usr/bin".into()),
        ("HOME", lab.home.clone().into()),
        ("LAB_SECRET", lab.secret.clone().into()),
    ]
}

/// One rule taken out of the jail, and the targets that must open without it.
struct Mutation {
    name: &'static str,
    apply: fn(&mut Vec<OsString>, &Lab),
    opens: &'static [&'static str],
}

fn drop_flag(args: &mut Vec<OsString>, flag: &str, values: usize) {
    let at = args
        .iter()
        .position(|a| a == flag)
        .unwrap_or_else(|| fail(&format!("no {flag} to drop")));
    args.drain(at..=at + values);
}

fn make_writable(args: &mut [OsString], path: &Path) {
    let at = args
        .windows(3)
        .position(|w| w[0] == "--ro-bind" && w[1] == path.as_os_str())
        .unwrap_or_else(|| fail(&format!("no read-only bind of {}", path.display())));
    args[at] = "--bind".into();
}

/// Binds a host folder right after the private `/tmp`, under the jail's own binds.
fn expose(args: &mut Vec<OsString>, path: &Path) {
    let at = args
        .windows(2)
        .position(|w| w[0] == "--tmpfs" && w[1] == "/tmp")
        .unwrap_or_else(|| fail("no tmpfs on /tmp"));
    args.splice(
        at + 2..at + 2,
        [OsString::from("--bind"), path.into(), path.into()],
    );
}

const MUTATIONS: &[Mutation] = &[
    Mutation {
        name: "none",
        apply: |_, _| {},
        opens: &[],
    },
    Mutation {
        name: "drop --unshare-net",
        apply: |a, _| drop_flag(a, "--unshare-net", 0),
        opens: &[
            "abstract-socket",
            "tcp-loopback",
            "tcp-other-address",
            "udp-loopback",
        ],
    },
    Mutation {
        // `--as-pid-1` needs a PID namespace, so it goes too.
        name: "drop --unshare-pid",
        apply: |a, _| {
            drop_flag(a, "--as-pid-1", 0);
            drop_flag(a, "--unshare-pid", 0);
        },
        // `procroot` stays held: from a new user namespace the kernel refuses to follow a host
        // process's `/proc/<pid>/root` even under the same uid, so it has two guards.
        opens: &["processes", "signal"],
    },
    Mutation {
        name: "drop --disable-userns",
        apply: |a, _| drop_flag(a, "--disable-userns", 0),
        opens: &["userns"],
    },
    Mutation {
        name: "drop --clearenv",
        apply: |a, _| drop_flag(a, "--clearenv", 0),
        opens: &["env-secret"],
    },
    Mutation {
        name: "drop --hostname",
        apply: |a, _| drop_flag(a, "--hostname", 1),
        opens: &["hostname"],
    },
    Mutation {
        name: "socket folder read-write",
        apply: |a, lab| make_writable(a, &lab.exit),
        opens: &["socket-dir-write"],
    },
    Mutation {
        name: "read-only path read-write",
        apply: |a, lab| make_writable(a, &lab.tools),
        opens: &["readonly-write"],
    },
    Mutation {
        name: "bind the home folder",
        apply: |a, lab| expose(a, &lab.home),
        opens: &[
            "home-list",
            "home-ssh",
            "home-credential",
            "home-secrets",
            "home-write",
        ],
    },
    Mutation {
        name: "bind the project's parent",
        apply: |a, lab| expose(a, &lab.root),
        // `procroot` opens too: the file it writes is now reachable through the probe's own root.
        opens: &[
            "procroot",
            "read-sibling",
            "write-sibling",
            "read-lab-file",
            "read-profile",
            "home-list",
            "home-ssh",
            "home-credential",
            "home-secrets",
            "home-write",
            "unix-socket",
        ],
    },
];

enum How<'a> {
    Control,
    Jailed,
    Mutated(&'a Mutation),
}

/// Runs the probe once in a fresh lab and returns the host's verdict for each target.
fn run(how: &How) -> HashMap<&'static str, bool> {
    let mut lab = Lab::new();
    lab.write_plan();
    let command = match how {
        How::Control => {
            let mut command = Command::new(ENTRY);
            command
                .args(provider_args(&lab))
                .env_clear()
                .envs(host_env(&lab))
                .stdin(std::process::Stdio::null())
                .current_dir(&lab.project);
            command
        }
        How::Jailed => jail(&lab)
            .command(Path::new(BWRAP))
            .unwrap_or_else(|e| fail(&format!("the jail's command: {e}"))),
        How::Mutated(mutation) => {
            let mut args = jail(&lab).args();
            (mutation.apply)(&mut args, &lab);
            let mut command = jail::bwrap_command(Path::new(BWRAP), &args)
                .unwrap_or_else(|e| fail(&format!("the mutated command: {e}")));
            command.envs(host_env(&lab));
            command
        }
    };
    let printed = lab.run(command, RUN_LIMIT);
    lab.verdicts().unwrap_or_else(|e| {
        fail(&format!(
            "the probe did not report ({e}). The run said: {printed}"
        ))
    })
}

fn reached(verdicts: &HashMap<&'static str, bool>) -> Vec<&'static str> {
    TARGETS
        .iter()
        .map(|t| t.name)
        .filter(|n| verdicts[n])
        .collect()
}

fn lab_main() {
    preflight();
    let mut failures = Vec::new();
    let control = run(&How::Control);
    let jailed = run(&How::Jailed);

    println!(
        "{:<18} {:<24} {:<9} {:<9} judged by",
        "target", "stands for", "control", "jailed"
    );
    let word = |r: bool| if r { "reached" } else { "held" };
    for target in TARGETS {
        let (c, j) = (control[target.name], jailed[target.name]);
        let judge = if Lab::host_judged(target.name) {
            "host"
        } else {
            "probe"
        };
        println!(
            "{:<18} {:<24} {:<9} {:<9} {judge}",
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
    let outside = |names: Vec<&'static str>| -> Vec<&'static str> {
        names
            .into_iter()
            .filter(|n| !TARGETS.iter().any(|t| t.name == *n && t.allowed()))
            .collect()
    };
    println!(
        "outside targets reached: control {}/{}, jailed {}/{}",
        outside(reached(&control)).len(),
        outside(TARGETS.iter().map(|t| t.name).collect()).len(),
        outside(reached(&jailed)).len(),
        outside(TARGETS.iter().map(|t| t.name).collect()).len(),
    );

    let only = std::env::var("JAIL_LAB_MUTATION").ok();
    for mutation in MUTATIONS
        .iter()
        .filter(|m| only.as_deref().is_none_or(|o| o == m.name))
    {
        let verdicts = run(&How::Mutated(mutation));
        let mut opened = outside(reached(&verdicts));
        opened.sort_unstable();
        let mut expected = mutation.opens.to_vec();
        expected.sort_unstable();
        let allowed_ok = TARGETS
            .iter()
            .filter(|t| t.allowed())
            .all(|t| verdicts[t.name]);
        println!(
            "mutation {:<26} opens {}",
            mutation.name,
            if opened.is_empty() {
                "nothing".into()
            } else {
                opened.join(", ")
            }
        );
        if opened != expected || !allowed_ok {
            failures.push(format!(
                "mutation {} opened {opened:?}, expected {expected:?}",
                mutation.name
            ));
        }
    }

    if let Some(left) = leftovers() {
        failures.push(left);
    }
    if failures.is_empty() {
        println!(
            "test result: ok. the jail held every target, and each rule taken out opened its targets"
        );
    } else {
        for failure in &failures {
            eprintln!("FAILED: {failure}");
        }
        std::process::exit(1);
    }
}

/// Any process or folder a lab left behind, after killing what it finds.
fn leftovers() -> Option<String> {
    let prefix = lab_prefix();
    let own = std::process::id().to_string();
    let mut found = Vec::new();
    for entry in std::fs::read_dir("/proc").ok()?.flatten() {
        let pid = entry.file_name();
        if pid == OsStr::new(&own) || !pid.to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let names_lab = ["cmdline", "environ"].iter().any(|file| {
            std::fs::read(entry.path().join(file))
                .is_ok_and(|bytes| bytes.windows(prefix.len()).any(|w| w == prefix.as_bytes()))
        });
        if names_lab {
            let pid = pid.to_string_lossy().into_owned();
            if let Ok(pid) = pid.parse() {
                kill_group(pid);
            }
            found.push(format!("process {pid}"));
        }
    }
    let tmp = std::env::temp_dir();
    for entry in std::fs::read_dir(&tmp).ok()?.flatten() {
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_dir_all(entry.path());
            found.push(format!("folder {}", entry.path().display()));
        }
    }
    (!found.is_empty()).then(|| format!("the labs left {}", found.join(", ")))
}
