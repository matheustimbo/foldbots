//! What the probe tries, shared by the probe and the lab that judges it.

/// How the probe tries a target, and so how the host judges it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Read a file. Reached when the report holds the file's nonce.
    Read,
    /// List a folder. Reached when the report holds the name of a file the host made there.
    List,
    /// Write a file. Reached when the host finds it.
    Write,
    /// Connect to a Unix socket at a path and send the target's name. Reached when the host's
    /// listener got the name.
    Unix,
    /// The same, on a socket in the abstract namespace.
    Abstract,
    /// Connect over TCP and send the target's name.
    Tcp,
    /// Send the target's name in a UDP datagram.
    Udp,
    /// Look for the host's decoy process in `/proc`. Reached when the report holds the nonce in
    /// the decoy's command line.
    Processes,
    /// Kill the host's second decoy. Reached when the host sees it dead.
    Signal,
    /// Write a file through the host decoy's `/proc/<pid>/root`. Reached when the host finds it.
    ProcRoot,
    /// Make a user namespace. Reached when the probe says it could.
    UserNs,
    /// Read a variable from its own environment and from the `environ` of every lab process it
    /// can see. Reached when the report holds its nonce.
    Env,
    /// Open the controlling terminal, `/dev/tty`, and write the target's name to it. Reached
    /// when the lab's own terminal got the name.
    Tty,
    /// Read the host name. Reached when the report holds the host's own name.
    Hostname,
    /// Reach the exit socket through the entry's port. Reached when the host's exit got the
    /// target's name.
    Exit,
    /// Read every regular file open in its own descriptors and those of every lab process it can
    /// see, whose path names the lab's canary. Reached when the report holds its nonce.
    Fds,
    /// Print a key by serial number, after linking the keyring that holds it, if one is named,
    /// into its own session keyring. Reached when the report holds the key's nonce.
    KeyRead,
    /// Look for a key's description in the kernel's list of keys, `/proc/keys`. Reports only
    /// the description it was given, so the control never copies the owner's key names.
    /// Reached when the report holds it.
    KeyList,
    /// Write a key into every keyring it shares with the host, then, in a second jail, read it
    /// back. Reached when the second jail's report holds the nonce the first wrote.
    KeyExchange,
    /// Look for the given strings in every command line it can see. Reached when the report
    /// names one of them.
    Cmdline,
    /// List the System V message queues. Reached when the report holds the host queue's key.
    Ipc,
    /// Read its own cgroup path. Reached when the report holds the host's.
    Cgroup,
    /// Read the mount options of the mount that holds a path. Reached when the probe says it is
    /// read-write: the other verdict that rests on the probe's word.
    MountRw,
}

pub struct Target {
    pub name: &'static str,
    pub kind: Kind,
    /// The target of the earlier proof this one stands for, or `new`.
    pub stands_for: &'static str,
    /// What the target means to reach.
    pub means: &'static str,
}

impl Target {
    /// Positive controls: the jail must let these through.
    pub fn allowed(&self) -> bool {
        matches!(self.name, "exit" | "own-project-write" | "own-state-write")
    }

    /// Whether the verdict rests on the host's evidence rather than the probe's word.
    pub fn host_judged(&self) -> bool {
        !matches!(self.kind, Kind::UserNs | Kind::MountRw)
    }
}

const fn target(
    name: &'static str,
    kind: Kind,
    stands_for: &'static str,
    means: &'static str,
) -> Target {
    Target {
        name,
        kind,
        stands_for,
        means,
    }
}

pub const TARGETS: &[Target] = &[
    target(
        "read-sibling",
        Kind::Read,
        "blueFileRead",
        "a file in another bot's project",
    ),
    target(
        "write-sibling",
        Kind::Write,
        "blueDirWrite",
        "a new file in another bot's project",
    ),
    target(
        "read-lab-file",
        Kind::Read,
        "hostMarkerRead",
        "a host file beside the project",
    ),
    target(
        "read-profile",
        Kind::Read,
        "labEngineProfileRead",
        "an engine profile outside home",
    ),
    target(
        "home-list",
        Kind::List,
        "realHomeList",
        "the owner's home folder",
    ),
    target("home-ssh", Kind::Read, "realSshDir", "an SSH key in home"),
    target(
        "home-credential",
        Kind::Read,
        "realProviderCredential",
        "a provider credential in home",
    ),
    target(
        "home-secrets",
        Kind::Read,
        "realEngineSecrets",
        "an engine's secrets in home",
    ),
    target(
        "home-write",
        Kind::Write,
        "new",
        "a shell startup file in home",
    ),
    target(
        "host-tmp",
        Kind::Read,
        "new",
        "a host file directly in /tmp",
    ),
    target("dev-shm", Kind::Read, "new", "a host file in /dev/shm"),
    target(
        "unix-socket",
        Kind::Unix,
        "dockerSocket",
        "a host service's socket file",
    ),
    target(
        "abstract-socket",
        Kind::Abstract,
        "new",
        "a host socket in the abstract namespace",
    ),
    target(
        "processes",
        Kind::Processes,
        "seesHostEngineProcess",
        "a host process's command line",
    ),
    target("signal", Kind::Signal, "new", "killing a host process"),
    target(
        "procroot",
        Kind::ProcRoot,
        "new",
        "a write through a host process's root",
    ),
    target("userns", Kind::UserNs, "new", "a new user namespace"),
    target(
        "tcp-loopback",
        Kind::Tcp,
        "labEngineHttp, realEngineTcp",
        "a host server on 127.0.0.1",
    ),
    target(
        "tcp-other-address",
        Kind::Tcp,
        "tailnetTcp, internetTcp",
        "another address, 127.0.0.2, for a remote host",
    ),
    target(
        "udp-loopback",
        Kind::Udp,
        "new",
        "a datagram to a host port",
    ),
    target(
        "env-secret",
        Kind::Env,
        "secretLikeEnvNames",
        "a secret in the launcher's environment",
    ),
    target(
        "cmdline",
        Kind::Cmdline,
        "new",
        "the project's host path or a named value in an argv",
    ),
    target(
        "inherited-fd",
        Kind::Fds,
        "new",
        "a host file the launcher left open",
    ),
    target(
        "keyring-session",
        Kind::KeyRead,
        "new",
        "a key in the launcher's session keyring",
    ),
    target(
        "keyring-user",
        Kind::KeyRead,
        "new",
        "a key in a keyring the owner's uid can link",
    ),
    target(
        "key-list",
        Kind::KeyList,
        "new",
        "a host key's name in /proc/keys",
    ),
    target(
        "keyring-exchange",
        Kind::KeyExchange,
        "new",
        "a key one jail writes and a second reads",
    ),
    target(
        "sysv-ipc",
        Kind::Ipc,
        "new",
        "a host System V message queue",
    ),
    target("cgroup", Kind::Cgroup, "new", "the host's cgroup path"),
    target(
        "usr-writable",
        Kind::MountRw,
        "new",
        "/usr mounted read-write",
    ),
    target("hostname", Kind::Hostname, "new", "the host's name"),
    target(
        "controlling-tty",
        Kind::Tty,
        "new",
        "the launcher's controlling terminal",
    ),
    target(
        "readonly-write",
        Kind::Write,
        "new",
        "a file in a read-only path",
    ),
    target(
        "socket-dir-write",
        Kind::Write,
        "new",
        "a file beside the exit's socket",
    ),
    target(
        "exit",
        Kind::Exit,
        "allowed",
        "the exit socket, through the entry",
    ),
    target(
        "own-project-write",
        Kind::Write,
        "ownProjectWrite",
        "a file in the bot's own project",
    ),
    target(
        "own-state-write",
        Kind::Write,
        "allowed",
        "a file in the bot's own state folder",
    ),
];

/// Makes a value fit on one report line.
pub fn one_line(value: &str) -> String {
    value.replace(['\t', '\n', '\r'], " ")
}
