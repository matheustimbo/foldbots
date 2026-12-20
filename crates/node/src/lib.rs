//! The node service: the host side of each bot's sandbox.
//!
//! A bot's provider process runs inside a sandbox whose only way out is one Unix socket. An
//! [`Exit`] is the host side of that socket. It lets model calls and tool calls through and
//! refuses everything else.
//!
//! # What an exit guarantees
//!
//! - **Identity comes from the exit.** A tool call reaches the [`ToolsEndpoint`] with the
//!   [`BotId`] of the exit it arrived on. No header, path, or body can name or change it, and of
//!   the bot's headers the endpoint gets only [`TOOLS_HEADERS`]. Two exits share no mutable
//!   state: each has its own socket, upstream client, budgets, and log.
//! - **Three routes, decided by [`route()`].** `POST /v1/messages` and
//!   `POST /v1/messages/count_tokens` go to the model upstream with their query. The query keeps
//!   its bytes, except that `'` and bytes above 0x7F are percent-encoded on the way. `POST`, `GET`
//!   and `DELETE /mcp` with no query go to the tools endpoint. Everything else gets 403 and an empty body. Paths
//!   compare byte for byte, so a path that only decodes or normalizes to an allowed one is
//!   refused, as are absolute-form and `CONNECT` targets and upgrade requests.
//! - **The credential stays on the host.** With [`UpstreamAuth::HostCredential`], the exit removes the
//!   bot's `authorization` and `x-api-key` and sets its own. The credential is read from a
//!   regular file that belongs to this process's user and allows no access to group or others,
//!   opened without following a symlink and without blocking on a FIFO or acting on a device,
//!   and its `Debug` shows only the header name. It is never logged or put in a response.
//! - **Model calls go to one origin.** The exit sends them to the [`Upstream`] origin and nowhere
//!   else: no redirect is followed (a redirect answer reaches the bot as it came), and no proxy
//!   from the environment is used. HTTPS is required unless the origin is a loopback address.
//!   Hop-by-hop headers are dropped both ways, and `host` is set from the origin. Whatever
//!   features the workspace turns on for reqwest, the client uses rustls, speaks HTTP/1 only,
//!   never retries a call on its own, and never decompresses an answer.
//! - **Model calls carry only allowed headers.** From the bot, only the names in [`FORWARDED`]
//!   and those that start with one of [`FORWARDED_PREFIXES`] go upstream, plus the bot's own key
//!   with [`UpstreamAuth::BotSupplied`]. The answer never carries `authorization` or
//!   `x-api-key`, and never a trailer, so an upstream that echoes request headers cannot hand
//!   the credential back.
//! - **Answers stream.** The upstream's answer reaches the bot as it arrives, and a bot that
//!   hangs up drops the upstream connection once the exit notices, with the exceptions below.
//! - **Failures are answers.** A body over its route's cap, [`MAX_MODEL_BODY`] for a model call
//!   or [`MAX_TOOLS_BODY`] for a tool call, gets 413 and goes nowhere. A body that waits past
//!   [`BUDGET_WAIT`] for its exit's budget gets 503, one that arrives late 408. An upstream that
//!   cannot be reached gets 502, and one silent before its answer starts 504. Bad HTTP ends that
//!   one connection. Nothing the bot sends makes the exit panic.
//! - **The socket is private, and its place cannot be redirected.** Its directory is mode 700
//!   and the socket 600. The directory's parent is resolved to its canonical path, and every
//!   directory from the root down to that parent must belong to this process's user or to root
//!   and be closed to writes from group and others unless its sticky bit is set, like `/tmp`.
//!   The directory itself must belong to this process's user. Otherwise the exit does not open
//!   and nothing changes. So no other user can rename or replace any component of the socket's
//!   path between two steps of [`Exit::open`]. The steps on the directory run on an open handle
//!   of it wherever `rustix` has a form that also works on macOS; binding and the probe for a
//!   live socket use the canonical path, which [`Exit::socket`] returns. A socket path longer
//!   than [`MAX_SOCKET_PATH`] fails before anything is created.
//! - **One exit per directory.** At open, a leftover socket is removed only when nothing answers
//!   on it. One that answers fails with [`ExitError::SocketInUse`] and is left alone, so each
//!   exit needs its own directory. A symlink or any other file in the socket's place is left
//!   alone too, and the exit does not open. Dropping the exit removes its socket, through a
//!   handle of the directory and only while the entry is still the socket it bound, so a newer
//!   socket in the same place is left alone.
//! - **Every request is logged, and only its shape.** [`Exit::decisions`] holds the route, the
//!   method, and the path without its query, cut to [`LOGGED_PATH_LEN`] bytes.
//!
//! # Limits
//!
//! Each exit has its own [`Limits`], so one bot cannot spend another's share. [`Exit::open`]
//! refuses a field out of range with [`ExitError::InvalidLimits`] before anything is created: no
//! connections, a budget under [`MAX_MODEL_BODY`], or a silence of zero or over
//! [`MAX_UPSTREAM_SILENCE`].
//!
//! - **Connections.** At most [`Limits::max_connections`] are served at once. The rest wait in
//!   the kernel's backlog, unaccepted, with no task and no buffer in this process. A connection
//!   keeps its place until hyper is done with it, the call it carries included.
//! - **Bodies.** A request body reserves its size from [`Limits::body_budget`] before it is
//!   read, its declared length or, for a chunked body, its route's cap. It is read once, into
//!   one buffer the size of its reservation that takes memory only as bytes arrive, and that
//!   the tools endpoint or the upstream call then shares; the exit does not copy it again. Once
//!   read, the body gives back the part of its reservation it did not use. The rest, its own
//!   length, lasts until the last copy of the bytes drops: for a model call, until the answer's
//!   head arrives; for a tool call, until the endpoint drops the request, so an endpoint that
//!   keeps a body keeps its budget.
//! - **Deadlines.** A request head must arrive within [`HEADER_READ_TIMEOUT`], and the same
//!   timer closes a kept-alive connection that idles that long, both without an answer. A body
//!   must arrive within [`BODY_READ_TIMEOUT`] once its read starts. An upstream silent for
//!   [`Limits::upstream_silence`] ends the call while the exit is passing its answer on. There is
//!   no deadline on a whole answer, on the bot reading its answer, or on a tool call.
//! - **Buffers.** hyper keeps at most [`MAX_HEAD`] of a request head, and a longer head gets
//!   431. At most [`IDLE_UPSTREAM_CONNECTIONS`] upstream connections stay open idle.
//! - **The accept loop** pauses [`ACCEPT_ERROR_PAUSE`] after an error, such as running out of
//!   descriptors, rather than spin.
//!
//! The worst case for one exit with the defaults, estimated from these limits and not measured:
//! 64 MiB of bodies, plus about 0.5 MiB per connection (16 KiB of head buffer, up to 16 KiB
//! queued for the bot, hyper's default 408 KiB read buffer on the upstream side, and TLS
//! buffers), so about 16 MiB for 32 connections, plus about 2 MiB for the idle upstream
//! connections: about 82 MiB in all. In descriptors, at most 32 for the bot, 36 upstream and
//! the listener.
//!
//! # TLS
//!
//! Model calls over HTTPS use rustls with the aws-lc-rs provider, through reqwest's `rustls`
//! feature. aws-lc-rs builds `aws-lc-sys` from C sources, so building this crate needs a C
//! toolchain. The client trusts the platform's roots, read through `rustls-platform-verifier`
//! when the exit opens, plus the extra root of [`Upstream::with_extra_root`] if one is set. An
//! HTTPS upstream on a host with no usable root fails to open with [`ExitError::UpstreamTls`].
//! An `http` upstream on loopback reads no certificate store and cannot fail because of one.
//!
//! # What it does not guarantee
//!
//! - **Tool calls are not judged here.** The exit hands every `/mcp` request it routes to the
//!   tools endpoint, batches and malformed JSON included. Policy is the broker's job.
//! - **Model calls are not judged either.** No model allow-list, token budget, rate limit, cap on
//!   the answer's size, or deadline on a long answer.
//! - **A model call can reach the network.** The exit does not read a model call's body, so a
//!   bot can ask the model API to reach the network on its behalf, on the host's credential: the
//!   API's server-side tools (web fetch, web search, code execution, an MCP connector with any
//!   URL) are named in the body. Which tools a call may name is policy, the broker's job.
//! - **With [`UpstreamAuth::BotSupplied`]**, the bot's own `authorization` and `x-api-key` go
//!   upstream as sent. The key then lives in the sandbox, where the model can read it and copy it
//!   anywhere it can send text, and the exit can neither see nor revoke it.
//! - **Cancel on hang-up has an exception.** hyper does not see a hang-up while bytes the bot
//!   sent after its request sit unread in its buffer, until it next writes to the connection. A
//!   bot that pipelines a second request, or sends a single byte more, and then hangs up leaves
//!   its model call running until the exit writes its answer, at the latest when the answer
//!   ends, or until the upstream is silent for [`Limits::upstream_silence`], and its tool call
//!   running until the endpoint writes. The call keeps its connection's place under the cap
//!   meanwhile, so the cap bounds how many a bot can leave.
//! - **A bot that stops reading its answer** keeps its connection, its place under the cap and
//!   the upstream connection for as long as its process stays alive. hyper has no deadline on a
//!   write, and reqwest's silence timer runs only while hyper asks for more of the answer. The
//!   connection cap bounds it, and it ends when the bot's process dies.
//! - **The tools endpoint has no deadline in the exit.** A call that never answers, or an event
//!   stream that stays quiet, holds its connection for as long as the endpoint lets it, and a
//!   bot that leaves one byte unread and hangs up is noticed only when the endpoint writes. The
//!   endpoint must bound its own calls, and send keep-alive events on a stream, so a dead bot is
//!   noticed at the next write.
//! - **The budget is first come, first served.** A large body waiting for budget holds back
//!   smaller ones that arrive after it, for up to [`BUDGET_WAIT`].
//! - **The upstream's answer is trusted.** Apart from hop-by-hop headers, `authorization`,
//!   `x-api-key` and trailers, it reaches the bot as it came.
//! - **A bot can stall itself.** A bot that opens [`Limits::max_connections`] connections and
//!   sends nothing holds them until [`HEADER_READ_TIMEOUT`], and its next connection waits
//!   until then. Only its own exit is affected. A client that keeps more idle connections open
//!   than the cap waits the same way.
//! - **The sandbox is not built here.** That the sandbox sees the socket's directory, read-only,
//!   and nothing else is the launcher's job. A bot that could write there could put a symlink or
//!   a file in the socket's place for the next open. Mode 600 keeps out other users, not other
//!   processes of the same user outside the sandbox.
//! - **File descriptors are not summed across exits.** Each exit bounds its own, as the worst
//!   case under Limits counts them, and the host must size its descriptor limit for the number
//!   of bots it runs.
//! - **Checks run once, at open.** A host process that later swaps the socket's directory or the
//!   credential file is not detected.
//! - **The checks on the socket's place read owner and mode bits only.** An access control list
//!   that lets another user write a directory is not seen, and neither is a filesystem whose
//!   owner and mode are made up at mount, such as FAT, exFAT, 9p or NFS with squashed ids. Keep
//!   the socket's directory on a local filesystem with plain permissions.
//! - **The log lives in memory.** It keeps the newest [`DECISIONS_KEPT`] decisions and is gone
//!   when the exit drops.
//! - **HTTP/1 only, on both sides.**
//! - **The credential is not zeroized.** The secret stays in memory as a plain header value
//!   until it is freed, and [`Credential`] is `Clone`, so a copy can outlive the exit.
//! - **The socket starts with the umask's mode.** Between binding the socket and setting it to
//!   600, it has the mode the umask gives. The directory's mode 700 keeps others out meanwhile.
//! - **reqwest adds `accept: */*`** to a model call whose bot sent no `accept`.
//! - **The lock file lists crates never compiled here**: those for other platforms, and optional
//!   ones such as rcgen's `x509-parser`.

pub mod error;
pub mod exit;
pub mod limits;
pub mod log;
pub mod route;
mod socket;
pub mod upstream;

pub use error::ExitError;
pub use exit::{
    BotId, Exit, ExitBody, ExitConfig, SOCKET_NAME, TOOLS_HEADERS, ToolsEndpoint, body,
};
pub use limits::{
    ACCEPT_ERROR_PAUSE, BODY_BUDGET, BODY_READ_TIMEOUT, BUDGET_WAIT, HEADER_READ_TIMEOUT,
    IDLE_UPSTREAM_CONNECTIONS, Limits, MAX_CONNECTIONS, MAX_HEAD, MAX_MODEL_BODY, MAX_TOOLS_BODY,
    MAX_UPSTREAM_SILENCE, UPSTREAM_SILENCE,
};
pub use log::{DECISIONS_KEPT, Decision, LOGGED_PATH_LEN};
pub use route::{Route, route};
pub use socket::MAX_SOCKET_PATH;
pub use upstream::{
    Credential, CredentialKind, FORWARDED, FORWARDED_PREFIXES, Upstream, UpstreamAuth,
};
