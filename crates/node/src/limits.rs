//! How much of the host one exit may use, and how long it waits.
//!
//! The numbers below are picked for a provider CLI on the far side of the socket: a process that
//! builds each request in memory and sends it at once, makes a handful of calls in parallel, and
//! may leave minutes between two calls.

use std::time::Duration;

use tokio::sync::Semaphore;

use crate::error::ExitError;

/// The largest model-call body, 32 MiB. The model API caps a Messages request at 32 MB, and
/// images travel inside it as base64, so a call with several large images fits and nothing a
/// model would accept is cut.
pub const MAX_MODEL_BODY: usize = 32 * 1024 * 1024;

/// The largest tool-call body, 1 MiB. A tool call is one JSON-RPC message: a tool's name and the
/// arguments a model wrote. One model turn is at most 128k output tokens, about 512 KiB of text,
/// and 1 MiB leaves room for JSON escaping on top.
pub const MAX_TOOLS_BODY: usize = 1024 * 1024;

/// Connections an exit serves at once unless [`Limits::max_connections`] says otherwise: 32. A
/// provider CLI holds a few at a time (the main loop, subagents running in parallel, a token
/// count, an MCP session's event stream and its posts), so 32 leaves room for parallel work while
/// bounding what each connection's buffers can add up to.
pub const MAX_CONNECTIONS: usize = 32;

/// Request-body bytes an exit holds at once unless [`Limits::body_budget`] says otherwise:
/// 64 MiB, two model calls at [`MAX_MODEL_BODY`]. Typical calls are far smaller, so many go at
/// once, and two of the largest never wait for each other.
pub const BODY_BUDGET: usize = 2 * MAX_MODEL_BODY;

/// How long the upstream may send nothing before the call ends, unless
/// [`Limits::upstream_silence`] says otherwise: 10 minutes, the Anthropic SDK's own default
/// request timeout. A call that does not stream is silent until its whole answer is ready, and a
/// streaming answer sends events, pings included, far more often than that. There is no deadline
/// on a whole answer: a stream may run for as long as it keeps talking.
pub const UPSTREAM_SILENCE: Duration = Duration::from_secs(10 * 60);

/// The longest [`Limits::upstream_silence`] an exit accepts: 24 hours. A deadline this far
/// ahead cannot overflow the clock it is added to.
pub const MAX_UPSTREAM_SILENCE: Duration = Duration::from_secs(24 * 60 * 60);

/// Bytes that every exit of the process together may hold at once for judging model calls:
/// 256 MiB, one budget for the whole process, not per exit. A judgment reserves what it may hold
/// besides the body before it starts: its tree, the copied strings, and the body written anew.
/// For a body at [`MAX_MODEL_BODY`] that is 104 MiB, so two of the largest are judged at once
/// with room beside them for small ones, which reserve little. Judging runs on Tokio's blocking
/// pool, never on the threads that serve connections. Each exit queues one judgment at a time,
/// and the budget serves its queue in order, so a bot with many large calls holds one place in
/// the queue, not many: another bot's call waits for at most one judgment per other exit ahead
/// of it. A judgment that waits past [`BUDGET_WAIT`] gets 503.
///
/// It is a constant of the process, not one of [`Limits`]: it bounds what every exit holds
/// together, so there must be one number per process. A value set per exit would bound each
/// exit alone, and a host that opens more exits would hold more.
pub const JUDGING_BUDGET: usize = 256 * 1024 * 1024;

/// How long a connection may take to send a request head: 5 minutes. When it fires, hyper closes
/// the connection without an answer. hyper runs the same timer while a kept-alive connection
/// waits for its next request, so it is also the idle timeout. A client sees that close and opens a new connection for its
/// next call, so a CLI that pauses minutes between calls keeps working; one that pauses less
/// than 5 minutes keeps its connection.
pub const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// How long a request body may take to arrive once the exit starts reading it: 60 seconds. A
/// local process writes even a [`MAX_MODEL_BODY`] body in well under a second; the rest is room
/// for a loaded host. A late body gets 408 and its memory is freed.
pub const BODY_READ_TIMEOUT: Duration = Duration::from_secs(60);

/// How long a body waits for its exit's budget before the request gets 503: 60 seconds. A model
/// call holds its body's budget until the answer's head arrives, which for a call that does not
/// stream is when the answer is done.
pub const BUDGET_WAIT: Duration = Duration::from_secs(60);

/// The most an exit buffers of an unfinished request head, per connection: 16 KiB, hyper's
/// `max_buf_size`. A provider CLI's head is one to two KiB (its user agent, `anthropic-*` and
/// `x-stainless-*` headers, a beta list). hyper reads a body in pieces of at most this size too.
pub const MAX_HEAD: usize = 16 * 1024;

/// Idle upstream connections an exit keeps for reuse: 4. A call beyond them opens a new
/// connection, which on loopback or a near API costs a TLS handshake. reqwest's default keeps
/// every one, for 90 seconds.
pub const IDLE_UPSTREAM_CONNECTIONS: usize = 4;

/// How long the accept loop pauses after accepting fails, for instance when the process is out
/// of file descriptors: 100 ms. Without a pause the loop would retry at once and spin a core.
pub const ACCEPT_ERROR_PAUSE: Duration = Duration::from_millis(100);

/// One exit's share of the host. Each exit has its own: one bot cannot spend another's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Connections served at once, at least 1. A connection over the cap waits in the kernel's
    /// backlog, unaccepted, until one ends. A connection whose bot hung up still counts until
    /// the exit notices.
    pub max_connections: usize,
    /// Request-body bytes held at once, at least [`MAX_MODEL_BODY`], so the largest model call
    /// fits. A body counts from before it is read until every copy of its bytes is dropped, the
    /// tools endpoint's included.
    pub body_budget: usize,
    /// How long the upstream may send nothing before the call ends: more than zero and at most
    /// [`MAX_UPSTREAM_SILENCE`].
    pub upstream_silence: Duration,
}

impl Limits {
    /// Refuses a field outside the range the exit works with, naming the field and the range.
    pub(crate) fn check(&self) -> Result<(), ExitError> {
        let out_of_range = |field, bound| Err(ExitError::InvalidLimits { field, bound });
        let most = Semaphore::MAX_PERMITS;
        if !(1..=most).contains(&self.max_connections) {
            return out_of_range("max_connections", format!("between 1 and {most}"));
        }
        if !(MAX_MODEL_BODY..=most).contains(&self.body_budget) {
            return out_of_range(
                "body_budget",
                format!("between MAX_MODEL_BODY ({MAX_MODEL_BODY}) and {most}"),
            );
        }
        if self.upstream_silence.is_zero() || self.upstream_silence > MAX_UPSTREAM_SILENCE {
            return out_of_range(
                "upstream_silence",
                format!("more than zero and at most {MAX_UPSTREAM_SILENCE:?}"),
            );
        }
        Ok(())
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_connections: MAX_CONNECTIONS,
            body_budget: BODY_BUDGET,
            upstream_silence: UPSTREAM_SILENCE,
        }
    }
}
