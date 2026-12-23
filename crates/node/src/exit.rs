//! One bot's exit: a Unix socket on the host that forwards model calls upstream, hands tool calls
//! to the tools endpoint with the bot's identity, and refuses everything else.

use std::convert::Infallible;
use std::error::Error;
use std::fmt;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bytes::Bytes;
use http::header::{ACCEPT, CONTENT_TYPE, HeaderName};
use http::{HeaderMap, HeaderValue, Request, Response, StatusCode};
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Full};
use hyper::body::{Body as _, Frame, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::UnixListener;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::timeout;

use crate::error::ExitError;
use crate::judge::{self, LoginRefusal, ModelPolicy, Refusal, Stop};
use crate::limits::{
    ACCEPT_ERROR_PAUSE, BODY_READ_TIMEOUT, BUDGET_WAIT, HEADER_READ_TIMEOUT, JUDGING_BUDGET,
    Limits, MAX_HEAD, MAX_MODEL_BODY, MAX_TOOLS_BODY,
};
use crate::log::{Decision, DecisionLog, Entry};
use crate::route::{Route, route};
use crate::upstream::{Upstream, answer_headers};

/// The socket's file name inside the exit's directory.
pub const SOCKET_NAME: &str = "egress.sock";

/// A response body: the upstream's stream, or what the tools endpoint answers.
pub type ExitBody = UnsyncBoxBody<Bytes, Box<dyn Error + Send + Sync>>;

/// A body that holds `bytes` whole.
pub fn body(bytes: impl Into<Bytes>) -> ExitBody {
    Full::new(bytes.into())
        .map_err(|never| match never {})
        .boxed_unsync()
}

/// Which bot an exit belongs to. The host names it when it opens the exit. Nothing the bot sends
/// can name or change it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BotId(String);

impl BotId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BotId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where tool calls go. The exit calls it with the identity of the exit the call arrived on and
/// the request, its headers cut to [`TOOLS_HEADERS`].
///
/// - **Identity is the [`BotId`] argument**, and nothing in the request. The exit drops every
///   other header, but a body, a path, or a session id is still the bot's to choose.
/// - **A session id comes from the bot.** `mcp-session-id` is whatever the bot sent, so key
///   sessions by `(BotId, session id)`, never by the id alone, or one bot can name another's
///   session.
/// - **The future is dropped when the exit notices the bot hung up**, at whatever await it has
///   reached. An implementation must be safe to cancel at any await: no half-applied effect may
///   depend on running to the end. hyper notices a hang-up when it reads or writes the
///   connection, so a bot that leaves a byte unread and hangs up is noticed only when the answer
///   is written.
/// - **The exit sets no deadline on a call.** Bound your own calls, and on an event stream send
///   keep-alive events often enough that a dead bot is noticed at the next write. A call that
///   never answers holds its connection, and its place under the exit's connection cap.
/// - **The body counts against the exit's budget** until the last copy of its bytes drops. An
///   endpoint that keeps a body for later keeps that budget; copy what you keep.
pub trait ToolsEndpoint: Send + Sync + 'static {
    fn call(
        &self,
        bot: &BotId,
        request: Request<Bytes>,
    ) -> impl Future<Output = Response<ExitBody>> + Send;
}

/// The headers a tool call keeps on its way to the [`ToolsEndpoint`]: what MCP's Streamable HTTP
/// transport needs. Everything else the bot sent, `host`, `authorization` and `cookie` included,
/// stays behind.
pub const TOOLS_HEADERS: [HeaderName; 5] = [
    CONTENT_TYPE,
    ACCEPT,
    HeaderName::from_static("mcp-session-id"),
    HeaderName::from_static("mcp-protocol-version"),
    HeaderName::from_static("last-event-id"),
];

/// What an exit needs to open.
#[derive(Debug)]
pub struct ExitConfig {
    pub bot: BotId,
    /// The directory that holds the socket, one per exit. Its parent must exist. Every directory
    /// from the root down to the parent's canonical path must belong to this process's user or
    /// to root, and be closed to writes from group and others unless it is sticky. A relative
    /// path resolves against the working directory at open, and the exit keeps working after
    /// that changes. The sandbox sees this directory, read-only, and nothing else of the host.
    pub dir: PathBuf,
    pub upstream: Upstream,
    /// This exit's share of the host. [`Limits::default`] unless the host says otherwise.
    pub limits: Limits,
    /// What this bot's model calls may ask the model API to do on its side.
    /// [`ModelPolicy::default`] opens nothing.
    pub policy: ModelPolicy,
}

/// One bot's exit. Dropping it stops the exit and every connection on it, and removes its socket.
pub struct Exit {
    bot: BotId,
    socket: PathBuf,
    entry: private_socket::Entry,
    log: Arc<DecisionLog>,
    serving: JoinHandle<()>,
}

impl fmt::Debug for Exit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Exit")
            .field("bot", &self.bot)
            .field("socket", &self.socket)
            .finish_non_exhaustive()
    }
}

struct Shared<T> {
    bot: BotId,
    log: Arc<DecisionLog>,
    upstream: Upstream,
    client: reqwest::Client,
    /// Request-body bytes this exit may still hold, one permit per byte.
    budget: Arc<Semaphore>,
    policy: Arc<ModelPolicy>,
    /// One permit, held from before a model call's body waits for the process's judging budget
    /// until its judgment ends: the exit's one place in that queue.
    turn: Arc<Semaphore>,
    /// The process's [`JUDGING`]. Unit tests give an exit a budget of its own.
    judging: &'static Judging,
    tools: T,
}

impl Exit {
    /// Binds the socket and starts serving. Call it inside a Tokio runtime with I/O and time
    /// enabled. Outside any runtime it fails with [`ExitError::NoRuntime`] and changes nothing.
    pub fn open<T: ToolsEndpoint>(config: ExitConfig, tools: T) -> Result<Self, ExitError> {
        Self::open_judged_by(config, tools, &JUDGING)
    }

    fn open_judged_by<T: ToolsEndpoint>(
        config: ExitConfig,
        tools: T,
        judging: &'static Judging,
    ) -> Result<Self, ExitError> {
        tokio::runtime::Handle::try_current().map_err(|_| ExitError::NoRuntime)?;
        // The limits and the client first: both can fail on the configuration, and then no
        // socket is left behind.
        let limits = config.limits;
        limits.check()?;
        let client = config.upstream.client(limits.upstream_silence)?;
        let bound = private_socket::bind(&config.dir, SOCKET_NAME)?;
        let log = Arc::new(DecisionLog::default());
        let shared = Arc::new(Shared {
            bot: config.bot.clone(),
            log: log.clone(),
            upstream: config.upstream,
            client,
            budget: Arc::new(Semaphore::new(limits.body_budget)),
            policy: Arc::new(config.policy),
            turn: Arc::new(Semaphore::new(1)),
            judging,
            tools,
        });
        Ok(Self {
            bot: config.bot,
            socket: bound.path,
            entry: bound.entry,
            log,
            serving: tokio::spawn(serve(bound.listener, shared, limits.max_connections)),
        })
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// The decisions this exit made, oldest first.
    pub fn decisions(&self) -> Vec<Decision> {
        self.log.snapshot()
    }
}

impl Drop for Exit {
    fn drop(&mut self) {
        // The entry's own check is what keeps a newer exit's socket safe: it removes the entry
        // only while it is still the file this exit bound. It goes first so the common case
        // leaves nothing behind: once the listener is closed, on another thread, a newer exit
        // may replace the socket at any time.
        self.entry.remove();
        self.serving.abort();
    }
}

/// Accepts connections until the exit is dropped. Each connection lives in `connections`, so
/// aborting this task ends them all.
///
/// A connection is accepted only with a permit in hand, and keeps the permit until hyper is done
/// with it, the call it is serving included. Over the cap, connections wait in the kernel's
/// backlog and cost this process nothing.
async fn serve<T: ToolsEndpoint>(
    listener: UnixListener,
    shared: Arc<Shared<T>>,
    max_connections: usize,
) {
    let permits = Arc::new(Semaphore::new(max_connections));
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(HEADER_READ_TIMEOUT)
        .max_buf_size(MAX_HEAD);
    let mut connections = JoinSet::new();
    loop {
        while connections.try_join_next().is_some() {}
        // The semaphore is never closed.
        let Ok(permit) = permits.clone().acquire_owned().await else {
            return;
        };
        let stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            Err(_) => {
                // Out of descriptors, most likely. Retrying at once would spin.
                drop(permit);
                tokio::time::sleep(ACCEPT_ERROR_PAUSE).await;
                continue;
            }
        };
        let (shared, http) = (shared.clone(), http.clone());
        connections.spawn(async move {
            let _permit = permit;
            let service = service_fn(move |request| handle(shared.clone(), request));
            // A connection that breaks or speaks bad HTTP ends here. Nothing to report.
            let _ = http.serve_connection(TokioIo::new(stream), service).await;
        });
    }
}

async fn handle<T: ToolsEndpoint>(
    shared: Arc<Shared<T>>,
    request: Request<Incoming>,
) -> Result<Response<ExitBody>, Infallible> {
    let route = route(&request);
    let entry = shared.log.record(route, request.method(), request.uri());
    Ok(match route {
        Route::Refused => status(StatusCode::FORBIDDEN),
        Route::Model => forward(&shared, request, entry).await,
        Route::Tools => {
            let (mut parts, incoming) = request.into_parts();
            let bytes = match read_body(&shared, incoming, MAX_TOOLS_BODY).await {
                Ok(held) => held.into_bytes(),
                Err(refusal) => return Ok(refusal),
            };
            parts.headers = tools_headers(&parts.headers);
            shared
                .tools
                .call(&shared.bot, Request::from_parts(parts, bytes))
                .await
        }
    })
}

/// Judges a model call whole, sends what was judged upstream, and streams the answer back as it
/// arrives. A call the rule refuses gets 403 and an empty body, and its decision the reason. One
/// without the owner's current Claude login, where the bot must carry it, gets
/// [`login_refused`]'s answer.
/// Dropping the returned body, as hyper does when the bot hangs up, drops the upstream
/// connection. An upstream silent for longer than the exit's [`Limits::upstream_silence`] ends
/// the call: with 504 before the answer starts, by cutting the answer after.
async fn forward<T>(
    shared: &Shared<T>,
    request: Request<Incoming>,
    entry: Entry,
) -> Response<ExitBody> {
    let refuse = |refusal: Refusal| {
        shared.log.refuse(entry, refusal);
        status(StatusCode::FORBIDDEN)
    };
    let (parts, incoming) = request.into_parts();
    // The target and the headers first: a body that will be refused anyway is not read.
    let query = match judge::query(&parts.uri) {
        Ok(query) => query,
        Err(refusal) => return refuse(refusal),
    };
    let beta = match judge::headers(&shared.policy, shared.upstream.betas(), &parts.headers) {
        Ok(beta) => beta,
        Err(refusal) => return refuse(refusal),
    };
    if let Err(refusal) = shared.upstream.admits(&parts.headers).await {
        shared.log.refuse(entry, Refusal::Login(refusal));
        return login_refused(refusal);
    }
    let held = match read_body(shared, incoming, MAX_MODEL_BODY).await {
        Ok(held) => held,
        Err(answer) => return answer,
    };
    let bytes = match judged(shared, held).await {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(refusal)) => return refuse(refusal),
        Err(answer) => return answer,
    };
    let upstream = &shared.upstream;
    let mut headers = upstream.request_headers(&parts.headers);
    if let Some(beta) = beta {
        headers.insert("anthropic-beta", beta);
    }
    let sent = shared
        .client
        .request(parts.method, upstream.target(parts.uri.path(), query))
        .headers(headers)
        .body(bytes)
        .send()
        .await;
    let answer = match sent {
        Ok(answer) => answer,
        Err(error) if error.is_timeout() => return status(StatusCode::GATEWAY_TIMEOUT),
        Err(_) => return status(StatusCode::BAD_GATEWAY),
    };
    let mut answer: Response<reqwest::Body> = answer.into();
    answer_headers(answer.headers_mut());
    answer.map(|stream| {
        stream
            .map_frame(without_trailers)
            .map_err(Into::into)
            .boxed_unsync()
    })
}

/// Trailers are headers at the end of an answer, and pass none of the checks the head does, so
/// the bot gets none. A trailer frame becomes an empty piece of data, which hyper does not write.
fn without_trailers(frame: Frame<Bytes>) -> Frame<Bytes> {
    if frame.is_trailers() {
        Frame::data(Bytes::new())
    } else {
        frame
    }
}

/// What exits may hold at once for judging, one permit per byte, served in the order asked.
struct Judging {
    budget: Semaphore,
    #[cfg(test)]
    probe: probe::Probe,
}

/// The one judging budget of the process, shared by every exit it runs.
static JUDGING: Judging = Judging {
    budget: Semaphore::const_new(JUDGING_BUDGET),
    #[cfg(test)]
    probe: probe::Probe::open(),
};

/// Judges a model call's body on the blocking pool, and gives the bytes to send: the body itself
/// when it is the compact JSON of what was judged, or else that JSON, which takes over the
/// body's budget. When it is longer than the body, as a number written `1e5` becomes
/// `100000.0`, the difference is taken from the budget at once, or the call gets 503. Written
/// anew past [`MAX_MODEL_BODY`], it gets 413.
///
/// The judgment first takes its exit's turn, then reserves its [`judge::cost`] from the
/// process's [`JUDGING_BUDGET`], waiting at most [`BUDGET_WAIT`]. Both are held until the
/// judgment ends, even when the bot hangs up meanwhile, so an exit never has two judgments
/// running or queued for the budget. A body written anew replaces the bot's bytes before the
/// judgment ends, so after it only one of the two is held.
async fn judged<T>(
    shared: &Shared<T>,
    held: Held,
) -> Result<Result<Bytes, Refusal>, Response<ExitBody>> {
    let judging = shared.judging;
    #[cfg(test)]
    let _arrived = judging.probe.arrive();
    // The semaphore is never closed.
    let Ok(turn) = shared.turn.clone().acquire_owned().await else {
        return Err(status(StatusCode::SERVICE_UNAVAILABLE));
    };
    #[cfg(test)]
    let place = judging.probe.place(&shared.bot);
    // At most `judge::cost(MAX_MODEL_BODY)`, which a test keeps within the budget and a u32.
    let cost = u32::try_from(judge::cost(held.bytes.len())).unwrap_or(u32::MAX);
    let reserved = match timeout(BUDGET_WAIT, judging.budget.acquire_many(cost)).await {
        Ok(Ok(reserved)) => reserved,
        _ => return Err(status(StatusCode::SERVICE_UNAVAILABLE)),
    };
    let policy = shared.policy.clone();
    let task = tokio::task::spawn_blocking(move || {
        #[cfg(test)]
        let judgment = judging.probe.judgment();
        // The bot's bytes go before the judgment's share of the budget does, so they are never
        // held beside the bytes written anew outside it.
        let judged = match judge::body(&policy, &held.bytes) {
            Ok(None) => Ok(held),
            Ok(Some(written)) => {
                let Held { bytes, reservation } = held;
                drop(bytes);
                Ok(Held {
                    bytes: written,
                    reservation,
                })
            }
            Err(stop) => {
                drop(held);
                Err(stop)
            }
        };
        #[cfg(test)]
        drop((judgment, place));
        drop((reserved, turn));
        judged
    });
    let mut held = match task.await {
        Ok(Ok(held)) => held,
        Ok(Err(Stop::Refused(refusal))) => return Ok(Err(refusal)),
        Ok(Err(Stop::TooLarge)) => return Err(status(StatusCode::PAYLOAD_TOO_LARGE)),
        Err(_) => return Err(status(StatusCode::INTERNAL_SERVER_ERROR)),
    };
    // The reservation is the bot's body's length; bytes written anew may differ from it.
    let (len, have) = (held.bytes.len(), held.reservation.num_permits());
    if len < have {
        drop(held.reservation.split(have - len));
    } else if len > have {
        let more = u32::try_from(len - have)
            .ok()
            .and_then(|more| shared.budget.clone().try_acquire_many_owned(more).ok());
        match more {
            Some(more) => held.reservation.merge(more),
            None => return Err(status(StatusCode::SERVICE_UNAVAILABLE)),
        }
    }
    Ok(Ok(held.into_bytes()))
}

/// Reads the bot's whole body, up to `cap` bytes, into memory held once. A failure is the
/// answer to give.
///
/// The body first reserves its size from the exit's budget: its declared length, or the cap
/// when it has none. Past [`BUDGET_WAIT`] it gets 503 unread. Then it must arrive within
/// [`BODY_READ_TIMEOUT`], or it gets 408. Once read, the body gives back the part of the
/// reservation it did not use. The body returned carries the rest, its own length, and gives it
/// back when the last copy of its bytes drops.
async fn read_body<T>(
    shared: &Shared<T>,
    mut incoming: Incoming,
    cap: usize,
) -> Result<Held, Response<ExitBody>> {
    let hint = incoming.size_hint();
    // A declared length over the cap is refused before any of the body is read.
    if hint.lower() > cap as u64 {
        return Err(status(StatusCode::PAYLOAD_TOO_LARGE));
    }
    // A declared length is at most `cap` here, so it fits a usize.
    let declared = hint.exact().and_then(|n| usize::try_from(n).ok());
    // At most the cap, which `Limits::check` keeps within the budget.
    let reserved = declared.unwrap_or(cap);
    let Ok(permits) = u32::try_from(reserved) else {
        return Err(status(StatusCode::PAYLOAD_TOO_LARGE));
    };
    let reservation = match timeout(
        BUDGET_WAIT,
        shared.budget.clone().acquire_many_owned(permits),
    )
    .await
    {
        Ok(Ok(reservation)) => reservation,
        _ => return Err(status(StatusCode::SERVICE_UNAVAILABLE)),
    };
    let read = async {
        // Room for the whole reservation, so the bytes never move while they arrive. Memory
        // pages are taken only as bytes land in them, so a small body that reserved its route's
        // cap does not cost the cap. A host that cannot give the room answers 503: a plain
        // `with_capacity` would abort the process, and every bot's exit with it.
        let mut held = Vec::<u8>::new();
        if held.try_reserve_exact(reserved).is_err() {
            return Err(status(StatusCode::SERVICE_UNAVAILABLE));
        }
        while let Some(frame) = incoming.frame().await {
            let Ok(frame) = frame else {
                return Err(status(StatusCode::BAD_REQUEST));
            };
            if let Ok(data) = frame.into_data() {
                if data.len() > reserved - held.len() {
                    return Err(status(StatusCode::PAYLOAD_TOO_LARGE));
                }
                held.extend_from_slice(&data);
            }
        }
        Ok(held)
    };
    match timeout(BODY_READ_TIMEOUT, read).await {
        Ok(Ok(mut held)) => {
            held.shrink_to_fit();
            let mut reservation = reservation;
            drop(reservation.split(reserved - held.len()));
            Ok(Held {
                bytes: held,
                reservation,
            })
        }
        Ok(Err(refusal)) => Err(refusal),
        Err(_) => Err(status(StatusCode::REQUEST_TIMEOUT)),
    }
}

/// A body's bytes and its share of the budget, freed together.
struct Held {
    bytes: Vec<u8>,
    reservation: OwnedSemaphorePermit,
}

impl Held {
    fn into_bytes(self) -> Bytes {
        Bytes::from_owner(self)
    }
}

impl AsRef<[u8]> for Held {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

fn tools_headers(from_bot: &HeaderMap) -> HeaderMap {
    let mut kept = HeaderMap::new();
    for name in TOOLS_HEADERS {
        for value in from_bot.get_all(&name) {
            kept.append(name.clone(), value.clone());
        }
    }
    kept
}

/// The answer to a call without the owner's current Claude login: 401 and the API's own form of an
/// error, whose message the provider shows in the conversation. Measured with Claude Code 2.1.354:
/// it tries a 401 twice more, and a 403 or a 400 with other models too.
fn login_refused(why: LoginRefusal) -> Response<ExitBody> {
    let error = serde_json::json!({
        "type": "error",
        "error": { "type": "authentication_error", "message": why.sentence() },
    });
    let mut response = Response::new(body(error.to_string()));
    *response.status_mut() = StatusCode::UNAUTHORIZED;
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    response
}

fn status(code: StatusCode) -> Response<ExitBody> {
    let mut response = Response::new(body(Bytes::new()));
    *response.status_mut() = code;
    response
}

#[cfg(test)]
mod probe;
#[cfg(test)]
mod tests;
