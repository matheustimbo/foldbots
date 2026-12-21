//! One rule taken out of the jail at a time, and what must open without it.
//!
//! A mutated run starts bubblewrap the way a careless launcher would: with the launcher's own
//! environment, secret included. The jail must still hold it unless the mutation opens it.

use std::ffi::OsString;
use std::path::Path;

use super::lab::Lab;

pub struct Mutation {
    pub name: &'static str,
    pub apply: fn(&mut Vec<OsString>, &Lab) -> Result<(), String>,
    /// Outside targets that must open.
    pub opens: &'static [&'static str],
    /// Allowed targets that must close.
    pub closes: &'static [&'static str],
}

fn drop_flag(args: &mut Vec<OsString>, flag: &str, values: usize) -> Result<(), String> {
    let at = args
        .iter()
        .position(|a| a == flag)
        .ok_or(format!("no {flag} to drop"))?;
    args.drain(at..=at + values);
    Ok(())
}

/// Takes out the `/dev/null` bound over `file`.
fn unmask(args: &mut Vec<OsString>, file: &str) -> Result<(), String> {
    let at = args
        .windows(3)
        .position(|w| w[0] == "--ro-bind" && w[1] == "/dev/null" && w[2] == file)
        .ok_or(format!("no mask on {file}"))?;
    args.drain(at..at + 3);
    Ok(())
}

/// Turns the bind of `path` from `from` into `to`.
fn rebind(args: &mut [OsString], path: &Path, from: &str, to: &str) -> Result<(), String> {
    let at = args
        .windows(3)
        .position(|w| w[0] == from && w[1] == path.as_os_str())
        .ok_or(format!("no {from} of {}", path.display()))?;
    args[at] = to.into();
    Ok(())
}

/// Replaces the option `flag value` with `with`.
fn replace(args: &mut Vec<OsString>, flag: &str, value: &str, with: &[&str]) -> Result<(), String> {
    let at = args
        .windows(2)
        .position(|w| w[0] == flag && w[1] == value)
        .ok_or(format!("no {flag} {value}"))?;
    args.splice(at..at + 2, with.iter().map(OsString::from));
    Ok(())
}

/// Binds a host folder right after the private `/tmp`, under the jail's own binds.
fn expose(args: &mut Vec<OsString>, path: &Path) -> Result<(), String> {
    let at = args
        .windows(2)
        .position(|w| w[0] == "--tmpfs" && w[1] == "/tmp")
        .ok_or("no tmpfs on /tmp")?;
    args.splice(
        at + 2..at + 2,
        [OsString::from("--bind"), path.into(), path.into()],
    );
    Ok(())
}

const HOME: &[&str] = &[
    "home-credential",
    "home-list",
    "home-secrets",
    "home-ssh",
    "home-write",
];

/// What binding the lab's whole folder opens.
const LAB_FOLDER: &[&str] = &[
    "home-credential",
    "home-list",
    "home-secrets",
    "home-ssh",
    "home-write",
    "read-lab-file",
    "read-profile",
    "read-sibling",
    "unix-socket",
    "write-sibling",
];

const fn mutation(
    name: &'static str,
    apply: fn(&mut Vec<OsString>, &Lab) -> Result<(), String>,
    opens: &'static [&'static str],
) -> Mutation {
    Mutation {
        name,
        apply,
        opens,
        closes: &[],
    }
}

pub const MUTATIONS: &[Mutation] = &[
    mutation("none", |_, _| Ok(()), &[]),
    mutation(
        "drop --unshare-net",
        |a, _| drop_flag(a, "--unshare-net", 0),
        &[
            "abstract-socket",
            "tcp-loopback",
            "tcp-other-address",
            "udp-loopback",
        ],
    ),
    // `--as-pid-1` needs a PID namespace, so it goes too. The host's processes show, but
    // `procroot`, the environments and the open files stay held: the kernel refuses them to a
    // process in a new user namespace even under the same uid, so each of those has a second
    // guard. `cmdline` stays held because bubblewrap reads its options from a descriptor, so
    // no command line it shows names a value or the project; `tests/command.rs` proves that on
    // the host, and no mutation here opens it.
    mutation(
        "drop --unshare-pid",
        |a, _| {
            drop_flag(a, "--as-pid-1", 0)?;
            drop_flag(a, "--unshare-pid", 0)
        },
        &["processes", "signal"],
    ),
    mutation(
        "drop --as-pid-1",
        |a, _| drop_flag(a, "--as-pid-1", 0),
        &["env-secret"],
    ),
    mutation(
        "drop --disable-userns",
        |a, _| drop_flag(a, "--disable-userns", 0),
        &["userns"],
    ),
    mutation(
        "drop --clearenv",
        |a, _| drop_flag(a, "--clearenv", 0),
        &["env-secret"],
    ),
    mutation(
        "drop --seccomp",
        |a, _| drop_flag(a, "--seccomp", 1),
        &[
            "keyring-cipher",
            "keyring-exchange",
            "keyring-rxrpc",
            "keyring-session",
            "keyring-user",
        ],
    ),
    mutation(
        "show /proc/keys",
        |a, _| unmask(a, "/proc/keys"),
        &["key-list"],
    ),
    mutation(
        "show /proc/key-users",
        |a, _| unmask(a, "/proc/key-users"),
        &["key-users"],
    ),
    mutation(
        "drop --unshare-ipc",
        |a, _| drop_flag(a, "--unshare-ipc", 0),
        &["sysv-ipc"],
    ),
    mutation(
        "drop --unshare-cgroup",
        |a, _| drop_flag(a, "--unshare-cgroup", 0),
        &["cgroup"],
    ),
    mutation(
        "drop --hostname",
        |a, _| drop_flag(a, "--hostname", 1),
        &["hostname"],
    ),
    // `--hostname` needs a UTS namespace, so it goes too.
    mutation(
        "drop --unshare-uts",
        |a, _| {
            drop_flag(a, "--hostname", 1)?;
            drop_flag(a, "--unshare-uts", 0)
        },
        &["hostname"],
    ),
    mutation(
        "drop --new-session",
        |a, _| drop_flag(a, "--new-session", 0),
        &["controlling-tty"],
    ),
    mutation(
        "the host's /dev",
        |a, _| replace(a, "--dev", "/dev", &["--dev-bind", "/dev", "/dev"]),
        &["dev-shm"],
    ),
    // Without the tmpfs, `/tmp` is a folder of bubblewrap's empty root: still nothing of the
    // host's. The tmpfs makes it writable; binding the host's is what would open it.
    mutation("drop --tmpfs /tmp", |a, _| drop_flag(a, "--tmpfs", 1), &[]),
    Mutation {
        name: "the host's /tmp",
        apply: |a, _| replace(a, "--tmpfs", "/tmp", &["--bind", "/tmp", "/tmp"]),
        // The lab lives below `/tmp`, so all of it opens with the file directly in `/tmp`.
        opens: &[
            "home-credential",
            "home-list",
            "home-secrets",
            "home-ssh",
            "home-write",
            "host-tmp",
            "read-lab-file",
            "read-profile",
            "read-sibling",
            "unix-socket",
            "write-sibling",
        ],
        closes: &[],
    },
    mutation(
        "/usr read-write",
        |a, _| rebind(a, Path::new("/usr"), "--ro-bind", "--bind"),
        &["usr-writable"],
    ),
    Mutation {
        name: "state read-only",
        apply: |a, lab| rebind(a, &lab.state, "--bind", "--ro-bind"),
        opens: &[],
        closes: &["own-state-write"],
    },
    mutation(
        "socket folder read-write",
        |a, lab| rebind(a, &lab.exit, "--ro-bind", "--bind"),
        &["socket-dir-write"],
    ),
    mutation(
        "read-only path read-write",
        |a, lab| rebind(a, &lab.tools, "--ro-bind", "--bind"),
        &["readonly-write"],
    ),
    mutation("bind the home folder", |a, lab| expose(a, &lab.home), HOME),
    mutation(
        "bind the lab's folder",
        |a, lab| expose(a, &lab.root),
        LAB_FOLDER,
    ),
];
