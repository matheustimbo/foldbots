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
    /// Look in one of the kernel's key lists, `/proc/keys` or `/proc/key-users`, for a word that
    /// starts with the given text: a key's description, or a uid and its colon. Reports only the
    /// text it was given, so the control never copies the owner's key names or counts. Reached
    /// when the report holds it.
    KeyList,
    /// Encrypt a block with AF_ALG's `xts(aes)` keyed by a key's serial number
    /// (`ALG_SET_KEY_BY_KEY_SERIAL`), which no keyring call makes, on a socket from the `socket`
    /// call or, with `ring <serial>`, from an `io_uring` request. Reached when the report holds
    /// the ciphertext the host got with the key's own bytes.
    KeyCipher,
    /// Write a key into every keyring it shares with the host, then, in a second jail, read it
    /// back. Reached when the second jail's report holds the nonce the first wrote.
    KeyExchange,
    /// Make an `AF_RXRPC` socket, the family that looks keys up by name in the caller's
    /// keyrings. It asks for no key, so a run never makes the host look for one. Reached when the
    /// probe says it could: a verdict that rests on the probe's word.
    Rxrpc,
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
        "key-users",
        Kind::KeyList,
        "new",
        "the owner's uid in /proc/key-users",
    ),
    target(
        "keyring-cipher",
        Kind::KeyCipher,
        "new",
        "a session key used as a cipher key through AF_ALG",
    ),
    target(
        "keyring-uring",
        Kind::KeyCipher,
        "new",
        "the same, with the socket made by an io_uring request",
    ),
    target(
        "keyring-rxrpc",
        Kind::Rxrpc,
        "new",
        "an AF_RXRPC socket, which looks keys up by name",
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

/// Python's own AF_ALG support, run with `-I`: encrypts a fixed block with `xts(aes)`, keyed by
/// a key's serial number, or with `raw <key>` by the key's bytes, and prints the ciphertext's hex.
/// `279` is `SOL_ALG`; `1` is `ALG_SET_KEY` and `7` `ALG_SET_KEY_BY_KEY_SERIAL`
/// (`linux/if_alg.h`). `xts(aes)` is one of the ciphers kernels that restrict AF_ALG still open
/// to an unprivileged caller (`crypto/algif_skcipher.c`).
///
/// With `ring <serial>` the socket comes from an `io_uring` request instead of the `socket` call,
/// which a filter at system call entry never sees: `io_uring_setup` (425) with four entries,
/// both rings in one mapping (`IORING_FEAT_SINGLE_MMAP`), one `IORING_OP_SOCKET` (45) request
/// with the family in `fd` and the type in `off`, and `io_uring_enter` (426) waiting for it.
/// Offsets are those of `struct io_uring_params`, `io_sqring_offsets`, `io_cqring_offsets`,
/// `io_uring_sqe` and `io_uring_cqe` in `linux/io_uring.h`.
pub const CIPHER: &str = r#"import socket, struct, sys

def ring_socket(family, kind):
    import ctypes, mmap
    libc = ctypes.CDLL(None, use_errno=True)
    libc.syscall.restype = ctypes.c_long
    def call(*args):
        got = libc.syscall(*args)
        if got < 0:
            raise OSError(ctypes.get_errno(), f"system call {args[0]}")
        return got
    params = ctypes.create_string_buffer(120)
    ring = call(425, 4, params)
    word = lambda buf, at: struct.unpack_from("I", buf, at)[0]
    p = params.raw
    if not word(p, 20) & 1:
        raise OSError("no IORING_FEAT_SINGLE_MMAP")
    entries, cq_entries = word(p, 0), word(p, 4)
    tail, mask, array = word(p, 44), word(p, 48), word(p, 64)
    cq_head, cq_mask, cqes = word(p, 80), word(p, 88), word(p, 100)
    shared, rw = mmap.MAP_SHARED, mmap.PROT_READ | mmap.PROT_WRITE
    rings = mmap.mmap(ring, max(array + 4 * entries, cqes + 16 * cq_entries), shared, rw)
    sqes = mmap.mmap(ring, 64 * entries, shared, rw, offset=0x10000000)
    sqes[0:64] = struct.pack("BBHiQQII", 45, 0, 0, family, kind, 0, 0, 0) + bytes(32)
    at = word(rings, tail)
    struct.pack_into("I", rings, array + 4 * (at & word(rings, mask)), 0)
    struct.pack_into("I", rings, tail, at + 1)
    call(426, ring, 1, 1, 1, None, 0)
    head = word(rings, cq_head)
    made = struct.unpack_from("i", rings, cqes + 16 * (head & word(rings, cq_mask)) + 8)[0]
    if made < 0:
        raise OSError(-made, "IORING_OP_SOCKET")
    return socket.socket(socket.AF_ALG, socket.SOCK_SEQPACKET, 0, fileno=made)

if sys.argv[1] == "ring":
    s = ring_socket(socket.AF_ALG, socket.SOCK_SEQPACKET)
    sys.argv = sys.argv[1:]
else:
    s = socket.socket(socket.AF_ALG, socket.SOCK_SEQPACKET, 0)
s.bind(("skcipher", "xts(aes)"))
if sys.argv[1] == "raw":
    s.setsockopt(279, 1, sys.argv[2].encode())
else:
    s.setsockopt(279, 7, struct.pack("i", int(sys.argv[1])))
op, _ = s.accept()
op.sendmsg_afalg([b"jail-probe-block" * 2], op=socket.ALG_OP_ENCRYPT, iv=bytes(16))
print(op.recv(32).hex())
"#;

/// Makes an `AF_RXRPC` (33) socket for IPv4 (2) and prints `ok`, with Python's own sockets.
pub const RXRPC: &str = r#"import socket
socket.socket(33, socket.SOCK_DGRAM, 2).close()
print("ok")
"#;

/// Makes a value fit on one report line.
pub fn one_line(value: &str) -> String {
    value.replace(['\t', '\n', '\r'], " ")
}
