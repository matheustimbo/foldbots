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
//!   features the workspace turns on for reqwest, the client speaks HTTP/1 only, never retries a
//!   call on its own, and never decompresses an answer.
//! - **Model calls carry only allowed headers.** From the bot, only the names in [`FORWARDED`]
//!   and those that start with one of [`FORWARDED_PREFIXES`] go upstream, plus the bot's own key
//!   with [`UpstreamAuth::BotSupplied`]. The answer never carries `authorization` or
//!   `x-api-key`, so an upstream that echoes request headers cannot hand the credential back.
//! - **Answers stream.** The upstream's answer reaches the bot as it arrives, and a bot that
//!   hangs up drops the upstream connection.
//! - **Failures are answers.** A body over [`MAX_REQUEST_BODY`] gets 413 and goes nowhere. An
//!   upstream that cannot be reached gets 502. Bad HTTP ends that one connection. Nothing the
//!   bot sends makes the exit panic.
//! - **The socket is private, and its place cannot be redirected.** Its directory is mode 700
//!   and the socket 600. The directory must belong to this process's user, and its parent to
//!   that user or to root, closed to writes from group and others; otherwise the exit does not
//!   open and nothing changes. So only the host's own user can swap a path between two steps of
//!   [`Exit::open`], and that user is not an adversary here. The steps run on an open handle of
//!   the directory wherever `rustix` has a form that also works on macOS; binding uses the path.
//!   A socket path longer than [`MAX_SOCKET_PATH`] fails before anything is created.
//! - **One exit per directory.** At open, a leftover socket is removed only when nothing answers
//!   on it. One that answers fails with [`ExitError::SocketInUse`] and is left alone, so each
//!   exit needs its own directory. A symlink or any other file in the socket's place is left
//!   alone too, and the exit does not open. Dropping the exit removes its socket.
//! - **Every request is logged, and only its shape.** [`Exit::decisions`] holds the route, the
//!   method, and the path without its query, cut to [`LOGGED_PATH_LEN`] bytes.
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
//! - **With [`UpstreamAuth::BotSupplied`]**, the bot's own `authorization` and `x-api-key` go
//!   upstream as sent. The key then lives in the sandbox, where the model can read it and copy it
//!   anywhere it can send text, and the exit can neither see nor revoke it.
//! - **The upstream's answer is trusted.** Apart from hop-by-hop headers, `authorization` and
//!   `x-api-key`, it reaches the bot as it came.
//! - **No idle timeout.** A bot that opens connections and sends nothing holds them. Only its own
//!   exit is affected.
//! - **The sandbox is not built here.** That the sandbox sees the socket's directory, read-only,
//!   and nothing else is the launcher's job. A bot that could write there could put a symlink or
//!   a file in the socket's place for the next open. Mode 600 keeps out other users, not other
//!   processes of the same user outside the sandbox.
//! - **Checks run once, at open.** A host process that later swaps the socket's directory or the
//!   credential file is not detected.
//! - **The log lives in memory.** It keeps the newest [`DECISIONS_KEPT`] decisions and is gone
//!   when the exit drops.
//! - **HTTP/1 only, on both sides.**

pub mod error;
pub mod exit;
pub mod log;
pub mod route;
mod socket;
pub mod upstream;

pub use error::ExitError;
pub use exit::{
    BotId, Exit, ExitBody, ExitConfig, MAX_REQUEST_BODY, SOCKET_NAME, TOOLS_HEADERS, ToolsEndpoint,
    body,
};
pub use log::{DECISIONS_KEPT, Decision, LOGGED_PATH_LEN};
pub use route::{Route, route};
pub use socket::MAX_SOCKET_PATH;
pub use upstream::{
    Credential, CredentialKind, FORWARDED, FORWARDED_PREFIXES, Upstream, UpstreamAuth,
};
