//! One bot's exit: a Unix socket on the host that forwards model calls upstream, hands tool calls
//! to the tools endpoint with the bot's identity, and refuses everything else.

use std::convert::Infallible;
use std::error::Error;
use std::fmt;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http::header::{ACCEPT, CONTENT_TYPE, HeaderName};
use http::{HeaderMap, Request, Response, StatusCode};
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Full, LengthLimitError, Limited};
use hyper::body::{Body as _, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use tokio::net::UnixListener;
use tokio::task::{JoinHandle, JoinSet};

use crate::error::ExitError;
use crate::log::{Decision, DecisionLog};
use crate::route::{Route, route};
use crate::socket;
use crate::upstream::{Upstream, answer_headers};

/// The socket's file name inside the exit's directory.
pub const SOCKET_NAME: &str = "egress.sock";

/// The largest request body an exit accepts, 32 MiB. The model API caps a Messages request at
/// 32 MB, and images travel inside it as base64, so a call with several large images fits and
/// nothing a model would accept is cut. Each request in flight holds its body in memory once.
pub const MAX_REQUEST_BODY: usize = 32 * 1024 * 1024;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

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
/// - **The future is dropped when the bot hangs up**, at whatever await it has reached. An
///   implementation must be safe to cancel at any await: no half-applied effect may depend on
///   running to the end.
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
    /// The directory that holds the socket, one per exit. Its parent must exist, belong to this
    /// process's user or to root, and be closed to writes from group and others. The sandbox
    /// sees this directory, read-only, and nothing else of the host.
    pub dir: PathBuf,
    pub upstream: Upstream,
}

/// One bot's exit. Dropping it stops the exit and every connection on it, and removes its socket.
pub struct Exit {
    bot: BotId,
    socket: PathBuf,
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
    tools: T,
}

impl Exit {
    /// Binds the socket and starts serving. Call it inside a Tokio runtime with I/O and time
    /// enabled. Outside any runtime it fails with [`ExitError::NoRuntime`] and changes nothing.
    pub fn open<T: ToolsEndpoint>(config: ExitConfig, tools: T) -> Result<Self, ExitError> {
        tokio::runtime::Handle::try_current().map_err(|_| ExitError::NoRuntime)?;
        let (listener, socket) = socket::bind(&config.dir, SOCKET_NAME)?;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            // Ignores `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` and the system's proxy settings,
            // so the environment cannot send model calls and the credential through another
            // host. No test covers it: setting a proxy variable in a test needs `unsafe`, which
            // the workspace forbids. Checked by reading `ClientBuilder::no_proxy` in reqwest.
            .no_proxy()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|error| ExitError::Io {
                context: "build upstream client",
                source: std::io::Error::other(error.without_url()),
            })?;
        let log = Arc::new(DecisionLog::default());
        let shared = Arc::new(Shared {
            bot: config.bot.clone(),
            log: log.clone(),
            upstream: config.upstream,
            client,
            tools,
        });
        Ok(Self {
            bot: config.bot,
            socket,
            log,
            serving: tokio::spawn(serve(listener, shared)),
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
        self.serving.abort();
        // Best effort. No other exit can own this path while this one is open: `open` refuses a
        // socket that answers.
        let _ = std::fs::remove_file(&self.socket);
    }
}

/// Accepts connections until the exit is dropped. Each connection lives in `connections`, so
/// aborting this task ends them all.
async fn serve<T: ToolsEndpoint>(listener: UnixListener, shared: Arc<Shared<T>>) {
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else { continue };
                let shared = shared.clone();
                connections.spawn(async move {
                    let service = service_fn(move |request| handle(shared.clone(), request));
                    // A connection that breaks or speaks bad HTTP ends here. Nothing to report.
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }
}

async fn handle<T: ToolsEndpoint>(
    shared: Arc<Shared<T>>,
    request: Request<Incoming>,
) -> Result<Response<ExitBody>, Infallible> {
    let route = route(&request);
    shared.log.record(route, request.method(), request.uri());
    Ok(match route {
        Route::Refused => status(StatusCode::FORBIDDEN),
        Route::Model => forward(&shared, request).await,
        Route::Tools => {
            let (mut parts, incoming) = request.into_parts();
            let bytes = match read_body(incoming).await {
                Ok(bytes) => bytes,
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

/// Sends a model call upstream and streams the answer back as it arrives. Dropping the returned
/// body, as hyper does when the bot hangs up, drops the upstream connection.
async fn forward<T>(shared: &Shared<T>, request: Request<Incoming>) -> Response<ExitBody> {
    let (parts, incoming) = request.into_parts();
    let bytes = match read_body(incoming).await {
        Ok(bytes) => bytes,
        Err(refusal) => return refusal,
    };
    let upstream = &shared.upstream;
    let sent = shared
        .client
        .request(parts.method, upstream.target(&parts.uri))
        .headers(upstream.request_headers(&parts.headers))
        .body(bytes)
        .send()
        .await;
    let Ok(answer) = sent else {
        return status(StatusCode::BAD_GATEWAY);
    };
    let mut answer: Response<reqwest::Body> = answer.into();
    answer_headers(answer.headers_mut());
    answer.map(|stream| stream.map_err(Into::into).boxed_unsync())
}

/// Reads the bot's whole body, up to [`MAX_REQUEST_BODY`]. A failure is the answer to give.
async fn read_body(incoming: Incoming) -> Result<Bytes, Response<ExitBody>> {
    // A declared length over the cap is refused before any of the body is read.
    if incoming.size_hint().lower() > MAX_REQUEST_BODY as u64 {
        return Err(status(StatusCode::PAYLOAD_TOO_LARGE));
    }
    match Limited::new(incoming, MAX_REQUEST_BODY).collect().await {
        Ok(collected) => Ok(collected.to_bytes()),
        Err(error) if error.is::<LengthLimitError>() => Err(status(StatusCode::PAYLOAD_TOO_LARGE)),
        Err(_) => Err(status(StatusCode::BAD_REQUEST)),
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

fn status(code: StatusCode) -> Response<ExitBody> {
    let mut response = Response::new(body(Bytes::new()));
    *response.status_mut() = code;
    response
}
