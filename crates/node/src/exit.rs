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
use http::{Request, Response, StatusCode};
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use tokio::net::UnixListener;
use tokio::task::{JoinHandle, JoinSet};

use crate::error::ExitError;
use crate::route::{Route, route};
use crate::upstream::{Upstream, drop_hop_by_hop};

/// The socket's file name inside the exit's directory.
pub const SOCKET_NAME: &str = "egress.sock";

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

/// Where tool calls go. The exit calls it with the identity of the exit the call arrived on, and
/// the request as the bot sent it, minus its hop-by-hop headers.
pub trait ToolsEndpoint: Send + Sync + 'static {
    fn call(
        &self,
        bot: &BotId,
        request: Request<Bytes>,
    ) -> impl Future<Output = Response<ExitBody>> + Send;
}

/// What an exit needs to open.
#[derive(Debug)]
pub struct ExitConfig {
    pub bot: BotId,
    /// The directory that holds the socket. The sandbox sees this directory and nothing else of
    /// the host.
    pub dir: PathBuf,
    pub upstream: Upstream,
}

/// One bot's exit. Dropping it stops the exit and every connection on it.
pub struct Exit {
    bot: BotId,
    socket: PathBuf,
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
    upstream: Upstream,
    client: reqwest::Client,
    tools: T,
}

impl Exit {
    /// Binds the socket and starts serving. Call it inside a Tokio runtime.
    pub fn open<T: ToolsEndpoint>(config: ExitConfig, tools: T) -> Result<Self, ExitError> {
        std::fs::create_dir_all(&config.dir).map_err(ExitError::io("create socket directory"))?;
        let socket = config.dir.join(SOCKET_NAME);
        let listener = UnixListener::bind(&socket).map_err(ExitError::io("bind exit socket"))?;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|error| ExitError::Io {
                context: "build upstream client",
                source: std::io::Error::other(error.without_url()),
            })?;
        let shared = Arc::new(Shared {
            bot: config.bot.clone(),
            upstream: config.upstream,
            client,
            tools,
        });
        Ok(Self {
            bot: config.bot,
            socket,
            serving: tokio::spawn(serve(listener, shared)),
        })
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }
}

impl Drop for Exit {
    fn drop(&mut self) {
        self.serving.abort();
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
    Ok(match route(&request) {
        Route::Refused => status(StatusCode::FORBIDDEN),
        Route::Model => forward(&shared, request).await,
        Route::Tools => {
            let (mut parts, incoming) = request.into_parts();
            let Ok(bytes) = read_body(incoming).await else {
                return Ok(status(StatusCode::BAD_REQUEST));
            };
            drop_hop_by_hop(&mut parts.headers);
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
    let Ok(bytes) = read_body(incoming).await else {
        return status(StatusCode::BAD_REQUEST);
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
    drop_hop_by_hop(answer.headers_mut());
    answer.map(|stream| stream.map_err(Into::into).boxed_unsync())
}

async fn read_body(incoming: Incoming) -> Result<Bytes, hyper::Error> {
    Ok(incoming.collect().await?.to_bytes())
}

fn status(code: StatusCode) -> Response<ExitBody> {
    let mut response = Response::new(body(Bytes::new()));
    *response.status_mut() = code;
    response
}
