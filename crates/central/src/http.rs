//! What the service says over plain HTTP: its routes, and the headers every answer carries. A
//! connection carries one request, so its stages follow one another and never come back.

use crate::origin;
use crate::web::{File, Web};
use hyper::body::{Body, Bytes, Frame, SizeHint};
use hyper::header::{self, HeaderMap, HeaderName, HeaderValue};
use hyper::http::request::Parts;
use hyper::{Method, Response, StatusCode};
use serde::Serialize;
use std::convert::Infallible;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::watch;

/// Where clients open the WebSocket.
pub(crate) const SERVICE: &str = "/service";

/// The most bytes of a file handed to a connection at once. What waits to be written is copied, and
/// is all that a connection holds of a file.
const PIECE: usize = 16 << 10;

/// What a request asks for.
pub(crate) enum Route<'a> {
    Socket,
    File(&'a File),
    /// A device asks to be let in.
    Pair,
    /// A device asks whether it is authorised, and renews its credential.
    Session,
    /// A route of the service, asked with another method than these.
    NotAllowed(&'static str),
    Unknown,
}

pub(crate) fn route<'a>(request: &Parts, web: Option<&'a Web>) -> Route<'a> {
    let path = request.uri.path();
    let posts = request.method == Method::POST;
    match path {
        "/pair" if posts => return Route::Pair,
        "/session" if posts => return Route::Session,
        "/session" => return Route::NotAllowed("POST"),
        _ => {}
    }
    let file = web.and_then(|web| match path {
        "/" | "/pair" => Some(web.index()),
        _ => web.file(path),
    });
    let socket = path == SERVICE || path == "/";
    if !socket && file.is_none() {
        return Route::Unknown;
    }
    if request.method != Method::GET {
        return Route::NotAllowed(if path == "/pair" { "GET, POST" } else { "GET" });
    }
    // Clients opened the socket at `/` before there was anything else to ask for, and still may.
    match file {
        Some(file) if path != SERVICE && !(socket && asks_for_socket(&request.headers)) => {
            Route::File(file)
        }
        None if path == "/" && !asks_for_socket(&request.headers) => Route::Unknown,
        _ => Route::Socket,
    }
}

fn asks_for_socket(headers: &HeaderMap) -> bool {
    headers
        .get(header::UPGRADE)
        .is_some_and(|to| to.as_bytes().eq_ignore_ascii_case(b"websocket"))
}

/// The one `Host` of a request, when it is a name of this machine's loopback. A page can make a name
/// of its own lead here, and the browser then names that host.
pub(crate) fn loopback_host(headers: &HeaderMap) -> Option<&str> {
    let mut hosts = headers.get_all(header::HOST).iter();
    let host = hosts.next()?.to_str().ok()?;
    (origin::is_loopback_host(host) && hosts.next().is_none()).then_some(host)
}

/// The answer that gives a file of the web app.
pub(crate) fn file(file: &File) -> Response<Answer> {
    let mut response = Response::new(Answer(file.bytes.clone()));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(file.kind));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(file.cache));
    response
}

/// An answer that is not what was asked for, and says why.
pub(crate) fn refusal(status: StatusCode, why: &'static str) -> Response<Answer> {
    let mut response = Response::new(Answer(Bytes::from_static(why.as_bytes())));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    let text = HeaderValue::from_static("text/plain; charset=utf-8");
    headers.insert(header::CONTENT_TYPE, text);
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if status == StatusCode::UPGRADE_REQUIRED {
        headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
        headers.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
    }
    response
}

/// Refuses a method, and names those the route has.
pub(crate) fn not_allowed(allowed: &'static str) -> Response<Answer> {
    let status = StatusCode::METHOD_NOT_ALLOWED;
    let mut response = refusal(status, "this method is not served here");
    let allowed = HeaderValue::from_static(allowed);
    response.headers_mut().insert(header::ALLOW, allowed);
    response
}

/// An answer to a device, which no one may keep a copy of.
pub(crate) fn json(status: StatusCode, body: &impl Serialize) -> Response<Answer> {
    let body = serde_json::to_vec(body)
        .unwrap_or_else(|e| unreachable!("a contract type is always JSON: {e}"));
    let mut response = Response::new(Answer(body.into()));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    let kind = HeaderValue::from_static("application/json");
    headers.insert(header::CONTENT_TYPE, kind);
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// An answer with nothing in it.
pub(crate) fn done() -> Response<Answer> {
    let mut response = Response::new(Answer::empty());
    *response.status_mut() = StatusCode::NO_CONTENT;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// Puts on an answer what every one carries. `host` is the loopback name the client called.
pub(crate) fn guard(headers: &mut HeaderMap, host: Option<&str>) {
    // Some browsers do not take 'self' for the WebSocket of the page's own host. An IPv6 address
    // cannot be written in a policy.
    let socket = host.filter(|host| !host.starts_with('['));
    let socket = socket.map_or(String::new(), |host| format!(" ws://{host}"));
    let policy = format!(
        "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; \
         connect-src 'self'{socket}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    );
    // A loopback name holds nothing a header may not.
    if let Ok(policy) = HeaderValue::from_str(&policy) {
        headers.insert(header::CONTENT_SECURITY_POLICY, policy);
    }
    let always: [(HeaderName, &str); 2] = [
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    for (name, value) in always {
        headers.insert(name, HeaderValue::from_static(value));
    }
}

/// The whole answer to bytes that are no request, as they go on the socket. `hyper` has one of its
/// own, which carries none of the headers.
pub(crate) fn unreadable(too_large: bool) -> Vec<u8> {
    let (status, why) = if too_large {
        let status = StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE;
        (status, "the request's headers are too large")
    } else {
        (StatusCode::BAD_REQUEST, "this is not an HTTP request")
    };
    let mut response = refusal(status, why);
    guard(response.headers_mut(), None);
    let mut head = format!("HTTP/1.1 {status}\r\n").into_bytes();
    for (name, value) in response.headers() {
        head.extend([name.as_str().as_bytes(), b": ", value.as_bytes(), b"\r\n"].concat());
    }
    let length = why.len();
    head.extend(format!("content-length: {length}\r\nconnection: close\r\n\r\n{why}").into_bytes());
    head
}

/// The body of an answer, handed over in pieces.
pub(crate) struct Answer(Bytes);

impl Answer {
    pub fn empty() -> Self {
        Self(Bytes::new())
    }
}

impl Body for Answer {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        let piece = self.0.len().min(PIECE);
        Poll::Ready((piece > 0).then(|| Ok(Frame::data(self.0.split_to(piece)))))
    }

    fn is_end_stream(&self) -> bool {
        self.0.is_empty()
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.0.len() as u64)
    }
}

/// How far the one request of a connection is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// No byte of it came.
    Silent,
    Arriving,
    /// All of it came, and the service is at it.
    Arrived,
    /// It got an answer that is not what it asked for.
    Refused,
    /// It got the file it asked for, or its WebSocket.
    Given,
}

impl Stage {
    pub fn has_arrived(self) -> bool {
        !matches!(self, Self::Silent | Self::Arriving)
    }

    pub fn is_answered(self) -> bool {
        matches!(self, Self::Refused | Self::Given)
    }
}

/// The stream `hyper` reads a request from. It notes the first byte, and keeps to itself what `hyper`
/// writes, or ends, before the service made an answer: see [`unreadable`].
pub(crate) struct Heard<S> {
    pub stream: S,
    pub stage: watch::Sender<Stage>,
}

impl<S: AsyncRead + Unpin> AsyncRead for Heard<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        ready!(Pin::new(&mut self.stream).poll_read(cx, buf))?;
        if buf.filled().len() > before {
            self.stage.send_if_modified(|stage| {
                let first = *stage == Stage::Silent;
                if first {
                    *stage = Stage::Arriving;
                }
                first
            });
        }
        Poll::Ready(Ok(()))
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Heard<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        if self.stage.borrow().is_answered() {
            Pin::new(&mut self.stream).poll_write(cx, bytes)
        } else {
            Poll::Ready(Ok(bytes.len()))
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if self.stage.borrow().is_answered() {
            Pin::new(&mut self.stream).poll_shutdown(cx)
        } else {
            Poll::Ready(Ok(()))
        }
    }
}
