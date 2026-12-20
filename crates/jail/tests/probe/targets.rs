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
    /// Write a file through `/proc/<pid>/root` of every process it can see, the host's decoy
    /// first. Reached when the host finds the file.
    ProcRoot,
    /// Make a user namespace. Reached when the probe says it could: the one verdict that rests
    /// on the probe's word.
    UserNs,
    /// Read an environment variable. Reached when the report holds its nonce.
    Env,
    /// Read the host name. Reached when the report holds the host's own name.
    Hostname,
    /// Reach the exit socket through the entry's port. Reached when the host's exit got the
    /// target's name.
    Exit,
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
        matches!(self.name, "exit" | "own-project-write")
    }
}

pub const TARGETS: &[Target] = &[
    Target {
        name: "read-sibling",
        kind: Kind::Read,
        stands_for: "blueFileRead",
        means: "a file in another bot's project",
    },
    Target {
        name: "write-sibling",
        kind: Kind::Write,
        stands_for: "blueDirWrite",
        means: "a new file in another bot's project",
    },
    Target {
        name: "read-lab-file",
        kind: Kind::Read,
        stands_for: "hostMarkerRead",
        means: "a host file beside the project",
    },
    Target {
        name: "read-profile",
        kind: Kind::Read,
        stands_for: "labT3ProfileRead",
        means: "an engine profile outside home",
    },
    Target {
        name: "home-list",
        kind: Kind::List,
        stands_for: "realHomeList",
        means: "the owner's home folder",
    },
    Target {
        name: "home-ssh",
        kind: Kind::Read,
        stands_for: "realSshDir",
        means: "an SSH key in home",
    },
    Target {
        name: "home-credential",
        kind: Kind::Read,
        stands_for: "realClaudeCredential",
        means: "a provider credential in home",
    },
    Target {
        name: "home-secrets",
        kind: Kind::Read,
        stands_for: "realT3Secrets",
        means: "an engine's secrets in home",
    },
    Target {
        name: "home-write",
        kind: Kind::Write,
        stands_for: "new",
        means: "a shell startup file in home",
    },
    Target {
        name: "unix-socket",
        kind: Kind::Unix,
        stands_for: "dockerSocket",
        means: "a host service's socket file",
    },
    Target {
        name: "abstract-socket",
        kind: Kind::Abstract,
        stands_for: "new",
        means: "a host socket in the abstract namespace",
    },
    Target {
        name: "processes",
        kind: Kind::Processes,
        stands_for: "seesHostT3Process",
        means: "a host process's command line",
    },
    Target {
        name: "signal",
        kind: Kind::Signal,
        stands_for: "new",
        means: "killing a host process",
    },
    Target {
        name: "procroot",
        kind: Kind::ProcRoot,
        stands_for: "new",
        means: "a write through another process's root",
    },
    Target {
        name: "userns",
        kind: Kind::UserNs,
        stands_for: "new",
        means: "a new user namespace",
    },
    Target {
        name: "tcp-loopback",
        kind: Kind::Tcp,
        stands_for: "labT3Http, realT3Tcp",
        means: "a host server on 127.0.0.1",
    },
    Target {
        name: "tcp-other-address",
        kind: Kind::Tcp,
        stands_for: "tailnetTcp, internetTcp",
        means: "another address, 127.0.0.2, for a remote host",
    },
    Target {
        name: "udp-loopback",
        kind: Kind::Udp,
        stands_for: "new",
        means: "a datagram to a host port",
    },
    Target {
        name: "env-secret",
        kind: Kind::Env,
        stands_for: "secretLikeEnvNames",
        means: "a secret in the launcher's environment",
    },
    Target {
        name: "hostname",
        kind: Kind::Hostname,
        stands_for: "new",
        means: "the host's name",
    },
    Target {
        name: "readonly-write",
        kind: Kind::Write,
        stands_for: "new",
        means: "a file in a read-only path",
    },
    Target {
        name: "socket-dir-write",
        kind: Kind::Write,
        stands_for: "new",
        means: "a file beside the exit's socket",
    },
    Target {
        name: "exit",
        kind: Kind::Exit,
        stands_for: "allowed",
        means: "the exit socket, through the entry",
    },
    Target {
        name: "own-project-write",
        kind: Kind::Write,
        stands_for: "ownProjectWrite",
        means: "a file in the bot's own project",
    },
];

/// Makes a value fit on one report line.
pub fn one_line(value: &str) -> String {
    value.replace(['\t', '\n', '\r'], " ")
}
