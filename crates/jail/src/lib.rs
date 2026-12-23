//! Confines a bot's provider process on Linux with bubblewrap.
//!
//! A [`Spec`] names what the jail holds. [`Jail::new`] checks it against the host, and
//! [`Jail::args`] turns it into bubblewrap's argument list, as data, never a shell string;
//! [`Jail::command`] builds the one way to start bubblewrap with it, a [`JailCommand`]. The
//! first program inside is the entry, `jail-entry` ([`Entry`]): the provider's one way out.
//!
//! # What a jail guarantees
//!
//! Each line names the probe target that proves it (`tests/probe`, run by `mise run jail`): a
//! hostile probe reaches it without the jail and does not with it, and taking the rule out of
//! the argument list reaches it again. The host judges every target from its own side, except
//! `userns`, `usr-writable` and `keyring-rxrpc`, which rest on the probe's word.
//!
//! - **Its own namespaces, none optional.** New user, PID, IPC, network, UTS and cgroup
//!   namespaces. Bubblewrap fails rather than run without one. System V queues and the host's
//!   cgroup path are out of sight (`sysv-ipc`, `cgroup`). `--unshare-user` has no mutation:
//!   unprivileged bubblewrap makes a user namespace without it, and `--disable-userns` needs it.
//! - **No network.** Its network namespace holds only its own loopback. A host server on
//!   `127.0.0.1` or another address, a UDP port, and a socket in the host's abstract namespace
//!   are out of reach (`tcp-loopback`, `tcp-other-address`, `udp-loopback`, `abstract-socket`).
//! - **No other files.** The jail sees the system folders in [`SYSTEM`] read-only, those that
//!   are symlinks on the host recreated as symlinks to the canonical path they lead to
//!   (`usr-writable`); a fresh `/proc`; its own `/dev`, without the host's `/dev/shm`
//!   (`dev-shm`); a private `/tmp` (`host-tmp`); the project and the state folder read-write
//!   (`own-project-write`, `own-state-write`); the socket folder read-only; and the
//!   [`Spec::read_only`] paths read-only. Nothing else of the host, so nothing of the home
//!   folder that the spec does not name: no other project, no file beside the project, no
//!   credential, no host socket file (`read-*`, `write-sibling`, `home-*`, `unix-socket`).
//!   Read-only stays read-only (`readonly-write`, `socket-dir-write`). A system symlink that
//!   leads nowhere is left out; [`Jail::new`] refuses a `/usr` that is not a folder of its own
//!   and a system symlink that leads outside the system folders the jail binds.
//! - **No other processes, and no bubblewrap process.** Host processes are invisible and cannot
//!   be signalled (`processes`, `signal`). The entry is the jail's first process
//!   (`--as-pid-1`), so no bubblewrap process inside shows the environment bubblewrap was
//!   started with (`env-secret`). Bubblewrap reads its options from a descriptor, so its own
//!   command line names only that descriptor and the entry's command, on the host as inside
//!   (`cmdline`; no mutation opens it, `tests/command.rs` proves it on the host). A host process's
//!   `/proc/<pid>/root` cannot be followed (`procroot`). It has two guards, so no single
//!   mutation opens it: the PID namespace hides the process, and the kernel refuses its root,
//!   its `environ` and its open files to a process in a new user namespace, even under the same
//!   uid.
//! - **No kernel keyrings.** A system call filter (`filter.rs`) refuses `add_key`,
//!   `request_key` and `keyctl` with `ENOSYS`, as a kernel without keys does. It refuses a socket
//!   of the two families that reach keys without those calls with `EAFNOSUPPORT`: `AF_ALG`,
//!   which takes a cipher key by serial number, and `AF_RXRPC`, which looks keys up by name and
//!   can make the host run `/sbin/request-key`; 32-bit `socketcall`'s `SYS_SOCKET` fails with
//!   `ENOSYS`, since it hides the family from the filter, and glibc uses the direct `socket`
//!   call instead (measured with glibc 2.44). It refuses `io_uring_setup`, `io_uring_enter` and
//!   `io_uring_register` with `ENOSYS`, because a ring's requests never pass a filter: a ring
//!   made an `AF_ALG` socket that `socket` refused (measured). It refuses `ioctl` with
//!   `FS_IOC_ADD_ENCRYPTION_KEY` with `ENOTTY`, since that request takes a key by serial number.
//!   These hold for x86_64 and 32-bit x86 calls, and on aarch64, whose block is tested only
//!   through the unit tests' interpreter; every x32 call fails with `ENOSYS`, whatever it is,
//!   and a call from any other architecture kills the process. The launcher's session keyring,
//!   a keyring the owner's uid can link, a session key used as a cipher key on a socket from
//!   `socket` or from a ring, and a key one jail leaves for the next are out of reach
//!   (`keyring-session`, `keyring-user`, `keyring-cipher`, `keyring-uring`, `keyring-rxrpc`,
//!   `keyring-exchange`). `/proc/keys` and `/proc/key-users` are covered with `/dev/null` on a
//!   `nodev` mount, so opening them fails with `EACCES` and neither the names of the keys it
//!   could see nor the owner's key counts show (`key-list`, `key-users`). The fscrypt ioctl has
//!   no probe target: this machine's filesystems are btrfs, which answers `ENOTTY` either way.
//!   The unit tests, and a call by hand on a descriptor that is not open, `EBADF` without the
//!   filter and `ENOTTY` with it, show the filter answers before the kernel looks.
//!
//!   One way to a key stays open, by description, not by serial: fscrypt v1. On a filesystem
//!   with encryption on (ext4 or f2fs with the feature, UBIFS, Ceph), the bot can give an empty
//!   folder it owns a v1 policy naming any descriptor, without privilege, and the kernel then
//!   looks up the `logon` key `fscrypt:<descriptor>` in the jail's keyrings, the launcher's
//!   session keyring among them, to encrypt the folder's files; it does the same when the bot
//!   opens a file in a bound folder already encrypted with v1. The bot can use such a key that
//!   way, and tell whether it exists, but never read it. Untested: this machine has no such
//!   filesystem. Every other key lookup in the kernel's source (7.3.6) the jail cannot start: it
//!   comes from mounting a filesystem (Ceph, CIFS, NFS, AFS, eCryptfs, UBIFS, and the DNS
//!   resolver they call), from a device or root's own setup (dm-crypt, dm-verity, NVMe,
//!   integrity, crash dumps), from the TLS handshake's netlink family, which needs
//!   `CAP_NET_ADMIN`, or from a privileged BPF program. `socketpair` makes no socket of the
//!   refused families: neither has pairs (`sock_no_socketpair`), and both fail (measured).
//! - **A crash hands nothing to a crash handler that is a program, and leaves no core file.** A
//!   program in `kernel.core_pattern` gets a crashed process whole, outside the jail, unless its
//!   core limit is exactly 1 byte. [`bwrap_command`] gives this process that limit, soft and hard,
//!   so bubblewrap and everything inside inherit it, and the entry sets it again before it starts
//!   the provider (`tests/entry.rs`). It does not hold for a crash handler on a socket, which gets
//!   the process at any limit, nor where the hard limit was 0 already and the handler is a
//!   program: [`crashes_leave_nothing`] says whether it holds on this host now, and a jail starts
//!   either way.
//!   Root inside is no root outside, so nothing raises it; the filter answers `setrlimit` and
//!   `prlimit64` of `RLIMIT_CORE` with success and changes nothing, so nothing lowers it to 0
//!   either, after which a program would get the crash again (measured). It says success because
//!   programs that turn their own cores off, as gpg does, end when they cannot. Reading the limit
//!   and setting any other pass (`no_process_inside_can_change_its_core_limit` in
//!   `tests/command.rs`; the launcher's suite crashes programs and looks in the journal).
//! - **No further user namespace** (`userns`), so the bot cannot unmount or remount its way
//!   around a read-only bind.
//! - **Only the named environment** (`env-secret`), checked in its own environment and in every
//!   `environ` it can read. [`JailCommand`] also starts bubblewrap with an empty environment.
//!   Bubblewrap adds `PWD`, the project's path inside.
//! - **Nothing inherited.** The entry marks every descriptor above 2 close-on-exec before the
//!   provider starts, so a file the launcher left open does not reach it (`inherited-fd`; no
//!   mutation opens it, since taking that out of the entry is a code change, not a list
//!   change).
//! - **No terminal.** The jail runs in a new session, so it has no controlling terminal and
//!   cannot write to or push input into the launcher's (`controlling-tty`). The entry refuses
//!   to start when its standard input, output or error is a terminal, which `--dev` would show
//!   as `/dev/console`; [`JailCommand`] gives it `/dev/null` for all three until the caller
//!   sets them.
//! - **The entry is out of the provider's reach.** It makes itself non-dumpable before the
//!   provider starts, so the provider can neither trace it nor read its memory, `environ` or
//!   descriptors, whatever the host's `kernel.yama.ptrace_scope` (`tests/entry.rs`). As the
//!   jail's first process it adopts and reaps every process the provider orphans, and the
//!   provider cannot end the jail by signalling it: the kernel drops a signal sent from inside
//!   to a namespace's first process unless it has a handler (`kernel/signal.c`), `SIGKILL`
//!   included, and the Rust runtime's handlers for `SIGSEGV` and `SIGBUS` put the default back
//!   and return (`tests/command.rs`, every signal from 1 to 64, twice).
//! - **Its own host name**, [`HOSTNAME`] (`hostname`).
//! - **It ends with its parent and with its first process.** `--die-with-parent` kills the jail
//!   when the process that started bubblewrap dies, `--as-pid-1` included. When the first
//!   process inside exits, the PID namespace ends and the kernel kills every process left in
//!   it. These have no probe target; both were measured by hand, each with the flag taken out
//!   as a control.
//! - **[`Jail::new`] refuses a spec that would widen the jail**, on both sides of every bind,
//!   the project's host source included: a relative path or one that is not its own canonical
//!   form byte for byte (a symlink, `.` or `..` anywhere, a doubled or trailing slash), a path
//!   that is not a folder where a folder is needed, `/`, the home folder or a folder above it,
//!   a path on, above or below a folder the jail mounts itself (below `/tmp` is the exception:
//!   the jail's binds there come after its private `/tmp`), `/var/tmp` itself, two named paths
//!   one inside the other, a writable host folder that host programs trust (the list is on
//!   [`Jail::new`]: the system and configuration folders and those below them, `/mnt`, `/media`
//!   and `/run/media` down to the folder a disk is mounted on, and the places in the home folder
//!   where a write is a known way to run code as the owner or take the owner's credentials,
//!   what is below them and what holds them), a project source, state folder or read-only path
//!   that is a socket or holds one at its top level, through a symlink or not, a relative
//!   program, a bad or repeated variable name, and a NUL byte anywhere. These have no probe
//!   target: they are checks before bubblewrap runs, proved by the crate's unit tests.
//!
//!   **The path rules are a deny list of known places, and it is not complete.** The jail
//!   refuses the places where a write is a known way to run code or take credentials as the
//!   owner, and allows the rest: a project below a dot folder of the home that the list does not
//!   name, such as the engine's `~/.t3/worktrees`, and a project on a disk mounted in `/mnt`,
//!   `/media/<user>` or `/run/media/<user>`. A program on the host that reads its settings or
//!   code from an unlisted place still runs what the bot writes there. Choosing the project, and
//!   keeping it out of such places, is the caller's duty.
//!
//! The entry listens on `127.0.0.1` inside the jail, IPv4 only, starts the provider with the
//! port in [`PORT_ENV`], relays each connection's bytes to a new connection on the exit's
//! socket, and exits with the provider's status, which ends the jail. It never reads what it
//! relays. At most [`MAX_CONNECTIONS`] connections are relayed at once; the rest wait
//! unaccepted in the kernel's backlog.
//!
//! # What it does not guarantee
//!
//! - **The project's `.git` is not protected.** With [`ProjectSource::Folder`] the bot writes
//!   the real project, `.git` included. Tools on the host, the engine's own git among them, run
//!   programs that `.git/hooks`, `.git/config`, nested repositories and submodules name, as the
//!   owner and outside the jail. Measured on Linux. [`ProjectSource::View`] binds the `.git`
//!   filter's mount instead, and the `launch` crate starts the filter and says what that holds;
//!   with [`ProjectSource::Folder`] a jailed bot whose project host tools touch is not
//!   contained. Other files that make host tools run programs, such as `.envrc`, `.vscode/` or
//!   an engine's own project settings, stay writable unless the filter protects them.
//! - **The system call filter covers only the keyrings and the core limit.** It refuses the calls
//!   above, and `io_uring` with them. Every other call, socket family and `ioctl` is allowed, so
//!   the rest of the kernel interface is reachable from inside, and a kernel bug is an escape.
//! - **What a crashed program is called gets out.** The kernel notes a crash in its own log with
//!   the process's ID and 15 bytes of the program's name, and nothing of its environment. The bot
//!   chooses the name, whatever the core limit: it can write what it knows there in pieces. Who
//!   reads the kernel's log reads it, the journal too where it keeps that log. A crash by a bad
//!   memory access adds the name of the mapped file, and a host that audits adds the program's path
//!   (both read in the kernel's source, not run).
//! - **The host is not anonymous.** The kernel's command line, version and boot ID are
//!   readable inside, and so is `/proc/self/mountinfo`, which shows for each bind the source's
//!   device, filesystem and path within that filesystem: the project's host source shows as
//!   its path from its filesystem's root (a folder `/tmp/a/src` on a tmpfs shows as `/a/src`),
//!   and a btrfs subvolume by name. A filter's backing folder is not hidden by its mount point.
//! - **`--cap-drop ALL` changes nothing here.** Measured: run unprivileged, the jail's
//!   effective, permitted and bounding capability sets are empty with and without it. It is kept
//!   for a bubblewrap installed setuid, which this crate is not tested with.
//! - **No resource limits.** No cap on memory, CPU, processes, disk, or the size of the private
//!   `/tmp`, which lives in memory.
//! - **The system folders are readable,** all of `/usr` included. `/etc` is not bound, so
//!   `localhost` does not resolve inside: use `127.0.0.1`. A provider that needs a file from
//!   `/etc` gets it through [`Spec::read_only`].
//! - **The project and the state folder outlive the run.** What the bot writes there persists,
//!   and the next run reads it.
//! - **The exit is open.** Whatever answers on the socket folder's socket is reachable, and what
//!   it lets through is its own business: see the `node` crate. A model call can reach the
//!   network through the model API's own tools.
//! - **The paths are checked once.** [`Jail::new`] checks each path when it runs; bubblewrap
//!   resolves them again when it starts. A path component that someone else, or the bot in an
//!   earlier run, can change in between can change what is bound. A socket that appears in a
//!   bound path later, or deeper than its top level, accepts connections from inside: a mount,
//!   read-only or not, does not stop `connect`. A socket the bot leaves at the top of its project
//!   or state folder stops the next [`Jail::new`] until someone removes it; a link there that
//!   does not resolve does not.
//! - **`--die-with-parent` follows the thread.** It is the parent death signal, which fires when
//!   the thread that started bubblewrap ends, not only its process.
//! - **The entry has no deadline.** A connection keeps its slot until both of its directions
//!   end, so a bot can hold every slot. That stalls only its own exit.
//! - **Tested on Linux only,** on x86_64 with bubblewrap 0.13.1 run unprivileged, on this
//!   project's development machine. CI runs Ubuntu 24.04's bubblewrap, 0.9.0 when this was
//!   written, and prints its version; every flag the jail uses is in 0.9.0's source. The man
//!   page dates none of `--as-pid-1`, `--seccomp`, `--disable-userns`, `--unshare-cgroup` and
//!   `--hostname`, so the probe fails first, saying which, when `bwrap --help` does not list
//!   one of them or `--args`. Bubblewrap 0.12.0 fixed symlinks followed out of the sandbox
//!   during setup (GHSA-pxhw-h44j-8pfx); an older one is safe only with that fix backported.
//!   Not with a setuid bubblewrap, not on aarch64, and not on macOS or Windows.
//!
//! # What the caller must do
//!
//! - Run bubblewrap by an absolute path that only root can change, such as `/usr/bin/bwrap`,
//!   never from `PATH`, and pass the owner's real home folder to [`Jail::new`].
//! - Start it only through a [`JailCommand`], from [`Jail::command`], or from [`bwrap_command`]
//!   when the list must change. It hands bubblewrap the system call filter and the options on
//!   descriptors of their own, which bubblewrap reads once, so it starts once: `spawn` takes it
//!   by value. It clears bubblewrap's environment and gives it `/dev/null` for standard input,
//!   output and error until the caller sets them; set them to pipes, never to a terminal.
//!   [`Jail::args`] is data for [`bwrap_command`]: run another way, its `--seccomp 3` names a
//!   descriptor that holds no filter.
//! - Read bubblewrap's standard error: a bubblewrap that fails before the entry starts says why
//!   there, as `bwrap: ...`.
//! - Expect its own core limit at 1 byte once it built a command, or at 0 if its hard limit was:
//!   [`bwrap_command`] sets it. A caller that holds a secret before that calls [`lower_core_limit`]
//!   first, and one that gives the jail a secret asks [`crashes_leave_nothing`] before each.
//! - Put no secret in [`Spec::args`] or [`Spec::program`]: they stay on bubblewrap's command
//!   line, which any host process can read unless `/proc` hides it. Values go in [`Spec::env`].
//! - Leave open only what bubblewrap may hold. Descriptors the launcher does not mark
//!   close-on-exec reach bubblewrap, outside the jail, and the entry; the entry marks them
//!   close-on-exec before the provider starts, so they end at the provider's `exec`.
//! - Make the entry the program: [`Spec::program`] is the entry's path, bound through
//!   [`Spec::read_only`] with the provider's own files, and [`Spec::args`] are
//!   `<socket> <port> <provider> [args...]`. Tell the provider the port through its own
//!   settings, such as a base URL on `127.0.0.1` in [`Spec::env`]; a fixed port is free inside
//!   the jail.
//! - Keep every component of each named path out of the bot's reach and other users', so the
//!   paths bubblewrap binds are the paths [`Jail::new`] checked, and put no socket in a bound
//!   path while a jail runs.
//! - Show no read-only folder from below the project's host source: [`Jail::new`] refuses it,
//!   since a plain folder project shows it writable. [`View`] allows it in or below the
//!   project's own `.git` only, and says why.
//! - Start bubblewrap from a thread that outlives the jail, in a process group of its own, and
//!   wait for it. Killing bubblewrap ends the jail.
//! - With [`ProjectSource::Folder`], run no host tool on a jailed bot's project. With
//!   [`ProjectSource::View`], start bubblewrap in the mount namespace that holds the filter's
//!   mount, as the `launch` crate does.

mod argv;
mod command;
mod core_limit;
mod entry;
mod error;
mod filter;
mod paths;
mod spec;
mod system;
#[cfg(test)]
mod test_support;

pub use argv::HOSTNAME;
pub use command::{JailCommand, bwrap_command};
pub use core_limit::{crashes_leave_nothing, lower_core_limit};
pub use entry::{ENTRY_FAILED, Entry, MAX_CONNECTIONS, PORT_ENV};
pub use error::JailError;
pub use paths::{canonical, lexically_normal};
pub use spec::{Jail, Project, ProjectSource, ReadOnlyAt, Spec, View, check_env};
pub use system::SYSTEM;
