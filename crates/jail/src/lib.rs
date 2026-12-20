//! Confines a bot's provider process on Linux with bubblewrap.
//!
//! A [`Spec`] names what the jail holds. [`Jail::new`] checks it against the host, and
//! [`Jail::args`] turns it into bubblewrap's argument list, as data, never a shell string. The
//! first program inside is the entry, `jail-entry` ([`Entry`]): the provider's one way out.
//!
//! # What a jail guarantees
//!
//! Each line names the probe target that proves it (`tests/probe`, run by `mise run jail`): a
//! hostile probe reaches it without the jail and does not with it, and taking the rule out of
//! the argument list reaches it again, judged from the host's side.
//!
//! - **Its own namespaces, none optional.** New user, PID, IPC, network, UTS and cgroup
//!   namespaces. Bubblewrap fails rather than run without one.
//! - **No network.** Its network namespace holds only its own loopback. A host server on
//!   `127.0.0.1` or another address, a UDP port, and a socket in the host's abstract namespace
//!   are out of reach (`tcp-loopback`, `tcp-other-address`, `udp-loopback`, `abstract-socket`).
//! - **No other files.** The jail sees the system folders in [`SYSTEM`] read-only, a fresh
//!   `/proc` and `/dev`, a private `/tmp`, the project and the state folder read-write, the
//!   socket folder read-only, and the [`Spec::read_only`] paths read-only. Nothing else of the
//!   host, so nothing of the home folder that the spec does not name: no other project, no file
//!   beside the project, no credential, no host socket file (`read-*`, `write-sibling`,
//!   `home-*`, `unix-socket`). Read-only stays read-only (`readonly-write`, `socket-dir-write`).
//! - **No other processes.** Host processes are invisible and cannot be signalled (`processes`,
//!   `signal`). A host process's `/proc/<pid>/root` cannot be followed (`procroot`): the PID
//!   namespace hides it, and the kernel refuses it to a process in a new user namespace even
//!   under the same uid, measured with and without bubblewrap.
//! - **No further user namespace** (`userns`), so the bot cannot unmount or remount its way
//!   around a read-only bind.
//! - **Only the named environment** (`env-secret`). [`Jail::command`] also starts bubblewrap
//!   itself with an empty environment. Bubblewrap adds `PWD`, the project's path inside.
//! - **Its own host name**, [`HOSTNAME`] (`hostname`).
//! - **It ends with its parent and with its first process.** `--die-with-parent` kills the jail
//!   when the process that started bubblewrap dies. When the first process inside exits, the PID
//!   namespace ends and the kernel kills every process left in it. It runs in a new session, so
//!   it cannot push input into the caller's terminal. These have no probe target. The first two
//!   were measured by hand, each with the flag taken out as a control; the session is
//!   bubblewrap's word.
//! - **[`Jail::new`] refuses a spec that would widen the jail**: a relative or non-canonical
//!   path, a path through a symlink, `/`, the home folder or a folder above it, a path on,
//!   above or below a folder the jail mounts itself, two named paths one inside the other, a
//!   relative program, a bad or repeated variable name, and a NUL byte anywhere.
//!
//! The entry listens on a loopback port inside the jail, starts the provider with the port in
//! [`PORT_ENV`], relays each connection's bytes to a new connection on the exit's socket, and
//! exits with the provider's status, which ends the jail. It never reads what it relays. At most
//! [`MAX_CONNECTIONS`] connections are relayed at once; the rest wait unaccepted in the kernel's
//! backlog.
//!
//! # What it does not guarantee
//!
//! - **The project's `.git` is not protected.** With [`ProjectSource::Folder`] the bot writes
//!   the real project, `.git` included. Tools on the host, T3 Code's own git among them, run
//!   programs that `.git/hooks`, `.git/config`, nested repositories and submodules name, as the
//!   owner and outside the jail. Measured on Linux. The `.git` filter closes this by giving the
//!   jail its own view of the project through [`ProjectSource`]; until then a jailed bot whose
//!   project host tools touch is not contained. Other files that make host tools run programs,
//!   such as `.envrc`, `.vscode/` or an engine's own project settings, stay writable too.
//! - **No system call filter.** The jail has no seccomp filter, so the whole kernel interface is
//!   reachable from inside, and a kernel bug is an escape.
//! - **No resource limits.** No cap on memory, CPU, processes, disk, or the size of the private
//!   `/tmp`, which lives in memory.
//! - **The system folders are readable,** all of `/usr` included. `/etc` is not bound; a
//!   provider that needs a file from it gets it through [`Spec::read_only`].
//! - **The project and the state folder outlive the run.** What the bot writes there persists,
//!   and the next run reads it.
//! - **The exit is open.** Whatever answers on the socket folder's socket is reachable, and what
//!   it lets through is its own business: see the `node` crate. A model call can reach the
//!   network through the model API's own tools.
//! - **The paths are checked once.** [`Jail::new`] checks each path when it runs; bubblewrap
//!   resolves them again when it starts. A path component that someone else, or the bot in an
//!   earlier run, can change in between can change what is bound.
//! - **`--die-with-parent` follows the thread.** It is the parent death signal, which fires when
//!   the thread that started bubblewrap ends, not only its process.
//! - **The entry has no deadline.** A connection keeps its slot until both of its directions
//!   end, so a bot can hold every slot. That stalls only its own exit.
//! - **Tested on Linux only,** with bubblewrap 0.13.1 run unprivileged. Not with a setuid
//!   bubblewrap, and not on macOS or Windows.
//!
//! # What the caller must do
//!
//! - Run bubblewrap by an absolute path that only root can change, such as `/usr/bin/bwrap`,
//!   never from `PATH`, and pass the owner's real home folder to [`Jail::new`].
//! - Make the entry the program: [`Spec::program`] is the entry's path, bound through
//!   [`Spec::read_only`] with the provider's own files, and [`Spec::args`] are
//!   `<socket> <port> <provider> [args...]`. Tell the provider the port through its own
//!   settings, such as a base URL in [`Spec::env`]; a fixed port is free inside the jail.
//! - Keep every component of each named path out of the bot's reach and other users', so the
//!   paths bubblewrap binds are the paths [`Jail::new`] checked.
//! - Start bubblewrap from a thread that outlives the jail, in a process group of its own, and
//!   wait for it. Killing bubblewrap ends the jail.
//! - Until [`ProjectSource`] carries the `.git` filter's view, run no host tool on a jailed
//!   bot's project.

mod argv;
mod entry;
mod error;
mod filter;
mod paths;
mod spec;
mod system;
#[cfg(test)]
mod test_support;

pub use argv::{HOSTNAME, bwrap_command};
pub use entry::{ENTRY_FAILED, Entry, MAX_CONNECTIONS, PORT_ENV};
pub use error::JailError;
pub use spec::{Jail, Project, ProjectSource, ReadOnlyAt, Spec};
pub use system::SYSTEM;
