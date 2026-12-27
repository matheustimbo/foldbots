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
//!   `POST /v1/messages/count_tokens` go to the model upstream. A model call carries no query or
//!   exactly [`QUERY`], and any other is refused as [`Refusal::Query`]; the upstream gets the
//!   path and that query as the exit's own constants, and nothing else of the bot's target.
//!   `POST`, `GET` and `DELETE /mcp` with no query go to the tools endpoint. Everything else gets
//!   403 and an empty body. Paths
//!   compare byte for byte, so a path that only decodes or normalizes to an allowed one is
//!   refused, as are absolute-form and `CONNECT` targets and upgrade requests.
//! - **The credential stays on the host.** With [`UpstreamAuth::HostCredential`], the exit removes the
//!   bot's `authorization` and `x-api-key` and sets its own. The credential is read from a
//!   regular file that belongs to this process's user and allows no access to group or others,
//!   opened without following a symlink and without blocking on a FIFO or acting on a device,
//!   and its `Debug` shows only the header name. It is never logged or put in a response.
//! - **A bot with the owner's Claude login uses that login alone.** With
//!   [`UpstreamAuth::ClaudeLogin`] the bot holds the login's access token, and the exit adds
//!   nothing. Each model call must carry exactly one `authorization`, `Bearer` and the token the
//!   login's file holds at that moment, not expired by what the file says. Any other call goes
//!   nowhere and gets 401 with the API's own error form and [`LoginRefusal::sentence`], which the
//!   provider shows in the conversation. The bot's `x-api-key` stays behind. The file is read anew
//!   at each call, only for the access token, by the rules of [`claude_login`], and never written.
//!   Such an exit's origin is [`MODEL_API`] or a loopback address, or it does not open. The beta
//!   `oauth-2025-04-20`, which goes with such a token, passes on such an exit alone
//!   (`tests/integration/claude_login.rs`).
//! - **Model calls go to one origin.** The exit sends them to the [`Upstream`] origin and nowhere
//!   else: no redirect is followed (a redirect answer reaches the bot as it came), and no proxy
//!   from the environment is used. HTTPS is required unless the origin is a loopback address.
//!   Hop-by-hop headers are dropped both ways, and `host` is set from the origin. Whatever
//!   features the workspace turns on for reqwest, the client uses rustls, speaks HTTP/1 only,
//!   never retries a call on its own, and never decompresses an answer.
//! - **Model calls carry only allowed headers.** From the bot, only the names in [`FORWARDED`]
//!   go upstream as sent, plus the bot's own key with [`UpstreamAuth::BotSupplied`] and the
//!   judged `authorization` with [`UpstreamAuth::ClaudeLogin`]. The exit
//!   sets `content-type: application/json` itself, and `anthropic-beta` as one value holding the
//!   items it judged, in the order sent. The answer never carries `authorization` or
//!   `x-api-key`, and never a trailer, so an upstream that echoes request headers cannot hand
//!   the credential back.
//! - **A model call cannot make the model API reach the network or name a resource on its
//!   side**, unless the bot's [`ModelPolicy`] opens a server tool that does. Each call, on both
//!   model paths, is judged whole before its first byte goes upstream; a call that fails gets
//!   403, an empty body, and its [`Refusal`] in the log. The rule is an allow-list, read from
//!   the Messages API reference of 2026-12-21 and from what Claude Code 2.1.347 sends:
//!   - *Headers.* No `content-encoding`. `anthropic-version`, if sent, once and
//!     [`API_VERSION`]. Every `anthropic-beta` item, across repeated headers, exactly one of
//!     [`BETAS`] or of an opened tool's [`ServerTool::betas`]; anything else, a list item in
//!     another case or an empty one included, refuses the call rather than being dropped. A
//!     beta and the field it turns on are allowed together or not at all; [`BETAS`] lists each
//!     pair. The betas only Claude Code's binary names, with no reference saying what they do on
//!     the API's side, are refused until a real session shows the provider needs them.
//!   - *JSON.* One strict JSON object: UTF-8 without a byte-order mark, no comment, `NaN` or
//!     lone surrogate, nothing but whitespace after it, no key twice in any object, at most
//!     [`MAX_JSON_DEPTH`] deep and [`MAX_JSON_VALUES`] values. What goes upstream is the compact
//!     JSON of the tree judged: the body itself when it is that already, as a provider SDK's
//!     is, or else that JSON written anew, so the upstream cannot read the body another way.
//!   - *Fields.* Every object the API acts on has a closed set of fields and of `type`s, with
//!     the right JSON kind in each place. `null` passes only in a field the reference marks "or
//!     null", and nowhere else: not as a list item, a block, a tool or a name. The body's own
//!     fields leave out `mcp_servers` (remote tool servers by address), `container`, `thread`,
//!     `compaction`, `fallbacks`, `fallback_credit_token`, `billing_policy` and `diagnostics`.
//!     No setting opens a remote tool server.
//!   - *Tools.* A tool is the client's: no type or `custom` with an `input_schema`, or a type
//!     the client runs (`bash_*`, `text_editor_*`, `computer_*`, `memory_20250818`), called
//!     only directly. A server tool (web search, web fetch, code execution, tool search) passes
//!     only while the policy opens it; the MCP toolset, the advisor and the toolsets of 2026-08
//!     never. A tool added mid-conversation is named, never defined (`tool_definition` is
//!     refused). `tool_choice`, an addition and a web fetch's `url_sources` name a tool the
//!     body declares. A tool reference and a removal, which can outlive their tool in the
//!     history, may also name an undeclared tool by the reference's own pattern,
//!     `^[a-zA-Z0-9_-]{1,256}$`, when the name is neither a server tool's nor one followed by
//!     `_` and a digit. This allowance rests on the reference saying names resolve only against
//!     the tools declared in the request, and a new server tool name the table does not know
//!     would pass here.
//!   - *Opened server tools.* Opening a tool allows its entries in `tools`, its
//!     `server_tool_use` calls and its result blocks, each judged against its own table of
//!     fields and types from the reference. Whatever is opened, a file id, a container, and a
//!     `file` or `url` source stay refused. A caller and `allowed_callers` may name code
//!     execution only while it is opened, and a web tool from `20260209` on, which the API makes
//!     filter its results by running code, must then have exactly `["direct"]` as its callers.
//!     A tool reference in a tool search result follows the rule for names above.
//!   - *Content.* Text, thinking, tool calls and results, and images and documents as inline
//!     data, nested ones included. `system` is text only. An image or document by `url` or
//!     `file` is refused, as are `container_upload`, MCP blocks, compaction and fallback
//!     blocks.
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
//!   method, the path without its query, cut to [`LOGGED_PATH_LEN`] bytes, and for a refused
//!   model call the [`Refusal`]: a rule and names from the exit's own tables, `"unknown"` for
//!   any other, never a byte of a header or a body.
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
//!   the tools endpoint or the upstream call then shares; the exit does not copy it again unless
//!   a model call's body must be written anew, and then the new bytes take over its
//!   reservation, plus at once whatever they need beyond it, or the call gets 503. Once read,
//!   the body gives back the part of its reservation it did not use. The rest, its own length,
//!   lasts until the last copy of the bytes drops: for a model call, until the answer's head
//!   arrives; for a tool call, until the endpoint drops the request, so an endpoint that keeps a
//!   body keeps its budget.
//! - **Judging.** A model call's body is judged on Tokio's blocking pool, never on the threads
//!   that serve connections. Every exit of the process shares one [`JUDGING_BUDGET`]: before it
//!   starts, a judgment reserves the most it may hold besides the body, its tree at 160 bytes a
//!   value, the strings it copies and the body written anew, 104 MiB for a body at
//!   [`MAX_MODEL_BODY`]; one waiting past [`BUDGET_WAIT`] gets 503. An exit judges one body at a
//!   time and holds one place in the budget's queue, which serves in order, so another bot's
//!   call waits for at most one judgment of each exit ahead of it. The place is held until the
//!   judgment ends, even when the bot hangs up meanwhile. A body written anew longer than
//!   [`MAX_MODEL_BODY`] gets 413 and goes nowhere. The budget is a constant of the process,
//!   not one of an exit's [`Limits`]: it bounds every exit together, which a value set per exit
//!   cannot do.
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
//! connections: about 82 MiB. Judging adds at most [`JUDGING_BUDGET`], 256 MiB, for the whole
//! process however many exits it runs. Measured in a release build: a compact body at the cap
//! grows the process's peak by 32 MiB, so it is held once, and text blocks at the cap written
//! anew, the costliest judgment, by 87 MiB. In descriptors, at most 32 for the bot, 36
//! upstream and the listener.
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
//! - **Model calls are judged for reach, not for cost.** No model allow-list, token budget, rate
//!   limit, cap on the answer's size, or deadline on a long answer.
//! - **What the model's text makes the provider do is not judged here.** A model call that
//!   passes still carries whatever text the bot put in it, and the answer may lead the provider
//!   to run its own tools inside the jail. Keeping those in is the jail's and the broker's job.
//! - **A feature the allow-list does not know is refused, not judged.** When the API adds a
//!   field, a block, a tool type or a beta value, a call that uses it gets 403 until the tables
//!   learn it: the cost is a broken feature, never a leak. The tables follow the reference as
//!   read on 2026-12-21; where it was unclear, the closed side was taken.
//! - **Opening web search or web fetch gives up containment.** A bot can put the owner's data in
//!   a search query or a URL, and the API sends it out; the exit judges the shape of the call,
//!   not what it carries. Opening code execution allows no container or file id, so each call
//!   starts a fresh container, but the code runs on the API's servers.
//! - **Data the model reads is not judged.** A tool's input and schema, `input_examples`, an
//!   output format's schema and text anywhere are data; only the places the API acts on are
//!   judged.
//! - **A body written anew is the same JSON, not the same bytes.** Numbers go through serde_json:
//!   `1e3` becomes `1000.0`, an integer beyond 64 bits becomes a float, and a float can come out
//!   as a neighbour of the one written, `10e24` as `9.999999999999999e+24`. The upstream reads
//!   the number the exit judged, not the one the bot wrote.
//! - **Judging costs time.** Measured in a release build at 12 to 35 ms, median by shape, and
//!   up to 68 ms for a body at [`MAX_MODEL_BODY`], before the call goes upstream. The exit's
//!   other model calls wait for it, and every bot's calls wait for the budget when it is spent.
//! - **With [`UpstreamAuth::BotSupplied`]**, the bot's own `authorization` and `x-api-key` go
//!   upstream as sent. The key then lives in the sandbox, where the model can read it and copy it
//!   anywhere it can send text, and the exit can neither see nor revoke it.
//! - **With [`UpstreamAuth::ClaudeLogin`]**, the owner's access token lives in the sandbox, where
//!   the bot can read it and put it in any text it sends: a model call's body, a tool call, a file
//!   of its project. The exit keeps it from no text, and whoever gets it has what the owner's whole
//!   login has, not model calls alone, until the token expires. The exit renews nothing: once the
//!   owner's Claude Code has renewed the login, the token a running session holds is refused, and a
//!   new session takes the new one.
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
//!   credential file is not detected. A Claude login is the exception, checked at each call.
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
pub mod judge;
pub mod limits;
pub mod log;
pub mod route;
pub mod upstream;

pub use error::ExitError;
pub use exit::{
    BotId, Exit, ExitBody, ExitConfig, SOCKET_NAME, TOOLS_HEADERS, ToolsEndpoint, body,
};
pub use judge::{
    API_VERSION, BETAS, LoginRefusal, MAX_JSON_DEPTH, MAX_JSON_VALUES, ModelPolicy, QUERY, Refusal,
    ServerTool,
};
pub use limits::{
    ACCEPT_ERROR_PAUSE, BODY_BUDGET, BODY_READ_TIMEOUT, BUDGET_WAIT, HEADER_READ_TIMEOUT,
    IDLE_UPSTREAM_CONNECTIONS, JUDGING_BUDGET, Limits, MAX_CONNECTIONS, MAX_HEAD, MAX_MODEL_BODY,
    MAX_TOOLS_BODY, MAX_UPSTREAM_SILENCE, UPSTREAM_SILENCE,
};
pub use log::{DECISIONS_KEPT, Decision, LOGGED_PATH_LEN};
pub use private_socket::MAX_SOCKET_PATH;
pub use route::{Route, TOOLS_PATH, route};
pub use upstream::{Credential, CredentialKind, FORWARDED, MODEL_API, Upstream, UpstreamAuth};
