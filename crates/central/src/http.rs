//! What the service says over plain HTTP: its routes, and the headers every answer carries. A
//! connection carries one request, so its stages follow one another and never come back.

use crate::called::Called;
use crate::space::base64url;
use crate::web::{Body as Kept, Coding, File, Form, Needs, Opened, Placed, Web, WebError};
use hyper::body::{Body, Bytes, Frame, SizeHint};
use hyper::header::{self, HeaderMap, HeaderName, HeaderValue};
use hyper::http::request::Parts;
use hyper::{Method, Response, StatusCode};
use serde::Serialize;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, ready};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::{OwnedSemaphorePermit, watch};
use tokio::task::{JoinHandle, spawn_blocking};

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
    /// A device gets a file that stands in a message.
    Shown,
    Upload,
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
        "/file" if posts => return Route::Shown,
        "/upload" if posts => return Route::Upload,
        "/session" | "/file" | "/upload" => return Route::NotAllowed("POST"),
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

/// The answer that gives a file of the web app, in the smallest form the request takes, or says that the
/// client has it already.
pub(crate) async fn file(file: &File, asked: &HeaderMap) -> Response<Answer> {
    let (coding, form) = chosen(file, asked);
    let nonce = file.nonce_at.and_then(|at| Some((at, Nonce::new()?)));
    let has_it = form.tag.as_ref().is_some_and(|tag| names(asked, tag));
    let body = match &form.body {
        _ if has_it => Ok(Answer::empty()),
        Kept::Held(bytes) => Ok(Answer::held(match &nonce {
            Some((at, nonce)) => [&bytes[..*at], nonce.0.as_bytes(), &bytes[*at..]]
                .concat()
                .into(),
            None => bytes.clone(),
        })),
        Kept::OnDisk(placed) => Answer::on_disk(placed.clone()).await,
    };
    let body = match body {
        Ok(body) => body,
        Err(error) => return refusal(StatusCode::SERVICE_UNAVAILABLE, unserved(&error)),
    };
    let mut response = Response::new(body);
    if has_it {
        *response.status_mut() = StatusCode::NOT_MODIFIED;
    }
    let headers = response.headers_mut();
    if !has_it {
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(file.kind));
        if let Some(coding) = coding {
            let coding = HeaderValue::from_static(coding.name());
            headers.insert(header::CONTENT_ENCODING, coding);
        }
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(file.cache));
    if let Some(tag) = &form.tag {
        headers.insert(header::ETAG, tag.clone());
    }
    if !file.coded.is_empty() {
        let by = HeaderValue::from_static("accept-encoding");
        headers.insert(header::VARY, by);
    }
    if let Some((_, nonce)) = nonce {
        response.extensions_mut().insert(nonce);
    }
    response
}

/// Why a file of the build is not served. The owner is told on the standard error at the first of each kind.
fn unserved(error: &WebError) -> &'static str {
    static TOLD: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
    let passes = error.may_pass();
    let why = if passes {
        "this file of the page cannot be opened now: ask again later"
    } else {
        "this file of the page changed since the service started: start the service again"
    };
    if !TOLD[usize::from(passes)].swap(true, Ordering::Relaxed) {
        eprintln!("foldbots-central: {why} ({error}). Told once, whatever file is next");
    }
    why
}

/// Lets a page put in it a style with nothing inside. Flutter's text that can be selected does, with no nonce,
/// and then fills it by script, which no policy stops. Without it that text throws.
const EMPTY_STYLE: &str = "'sha256-47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU='";

/// What the styles that the program of a page puts in it must carry. Each answer with a page has another, so
/// that nothing written before knows it.
#[derive(Clone)]
struct Nonce(String);

impl Nonce {
    /// None when the system has no randomness: the styles are then refused.
    fn new() -> Option<Self> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).ok()?;
        Some(Self(base64url(&bytes)))
    }
}

/// The first compressed form that the request takes, or the file as it is.
fn chosen<'a>(file: &'a File, asked: &HeaderMap) -> (Option<Coding>, &'a Form) {
    let coded = file.coded.iter().find(|(coding, _)| {
        listed(asked, &header::ACCEPT_ENCODING).any(|item| {
            let mut parts = item.split(';').map(str::trim);
            let named = parts.next().unwrap_or_default();
            // `q=0` refuses it, in as many zeros as it likes.
            let refused = |part: &str| {
                let q = part.strip_prefix("q=").or_else(|| part.strip_prefix("Q="));
                q.is_some_and(|q| q.parse::<f32>().is_ok_and(|q| q <= 0.0))
            };
            named.eq_ignore_ascii_case(coding.name()) && !parts.any(refused)
        })
    });
    match coded {
        Some((coding, form)) => (Some(*coding), form),
        None => (None, &file.plain),
    }
}

/// Whether the client says that it has what goes by this tag.
fn names(asked: &HeaderMap, tag: &HeaderValue) -> bool {
    listed(asked, &header::IF_NONE_MATCH)
        .any(|named| named == "*" || named.strip_prefix("W/").unwrap_or(named).as_bytes() == tag)
}

/// What a header lists, over all the times it is there.
fn listed<'a>(headers: &'a HeaderMap, name: &HeaderName) -> impl Iterator<Item = &'a str> {
    let all = headers.get_all(name).iter();
    let all = all.filter_map(|value| value.to_str().ok());
    all.flat_map(|value| value.split(',')).map(str::trim)
}

/// An answer that is not what was asked for, and says why.
pub(crate) fn refusal(status: StatusCode, why: &'static str) -> Response<Answer> {
    let mut response = Response::new(Answer::held(Bytes::from_static(why.as_bytes())));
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
    let mut response = Response::new(Answer::held(body.into()));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    let kind = HeaderValue::from_static("application/json");
    headers.insert(header::CONTENT_TYPE, kind);
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// The bytes of a file that a bot showed. **No browser may take them for a page, nor for anything else it would run**:
/// the type says nothing, no one may guess one, and one that opens the answer by itself saves it.
pub(crate) fn shown(bytes: Vec<u8>, place: OwnedSemaphorePermit) -> Response<Answer> {
    let mut response = Response::new(Answer {
        _place: Some(place),
        ..Answer::held(bytes.into())
    });
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CONTENT_TYPE, "application/octet-stream"),
        (header::CONTENT_DISPOSITION, "attachment"),
        (header::CACHE_CONTROL, "no-store"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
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

/// Puts on an answer what every one carries. `called` is none when the service has no such name. `needs` is
/// what the page has to be let do.
pub(crate) fn guard(response: &mut Response<Answer>, called: Option<Called<'_>>, needs: Needs) {
    let style = response.extensions_mut().remove();
    let style = style.map_or(String::new(), |Nonce(nonce)| {
        format!(" 'nonce-{nonce}' {EMPTY_STYLE}")
    });
    let headers = response.headers_mut();
    // Some browsers do not take 'self' for the WebSocket of the page's own host.
    let socket = called.and_then(Called::socket);
    let socket = socket.map_or(String::new(), |socket| format!(" {socket}"));
    // An engine in WebAssembly draws its own letters: the browser loads no font for the page.
    let (wasm, font) = if needs.wasm {
        (" 'wasm-unsafe-eval'", "")
    } else {
        ("", " font-src 'self';")
    };
    let manifest = if needs.manifest {
        " manifest-src 'self';"
    } else {
        ""
    };
    let policy = format!(
        "default-src 'none'; script-src 'self'{wasm}; style-src 'self'{style};{font} img-src 'self'; \
         connect-src 'self'{socket};{manifest} base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    );
    // A name of the service holds nothing a header may not.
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
    guard(&mut response, None, Needs::default());
    let mut head = format!("HTTP/1.1 {status}\r\n").into_bytes();
    for (name, value) in response.headers() {
        head.extend([name.as_str().as_bytes(), b": ", value.as_bytes(), b"\r\n"].concat());
    }
    let length = why.len();
    head.extend(format!("content-length: {length}\r\nconnection: close\r\n\r\n{why}").into_bytes());
    head
}

/// The body of an answer, handed over in pieces.
pub(crate) struct Answer {
    ready: Bytes,
    /// What is still on the disk.
    rest: Option<Rest>,
    /// Its place among those on their way, until the last of it is handed over.
    _place: Option<OwnedSemaphorePermit>,
}

struct Rest {
    left: u64,
    reading: JoinHandle<io::Result<(Bytes, Opened)>>,
}

impl Rest {
    /// Reads on, away from the threads that serve everyone.
    fn of(mut opened: Opened) -> Option<Self> {
        let left = opened.left();
        (left > 0).then(|| Self {
            left,
            reading: spawn_blocking(move || Ok((opened.read()?, opened))),
        })
    }
}

impl Answer {
    pub fn empty() -> Self {
        Self::held(Bytes::new())
    }

    fn held(ready: Bytes) -> Self {
        Self {
            ready,
            rest: None,
            _place: None,
        }
    }

    /// A file, once it is open and its first bytes are there.
    async fn on_disk(placed: Arc<Placed>) -> Result<Self, WebError> {
        let failed = |e| WebError::Io(placed.path(), e);
        let first = {
            let placed = placed.clone();
            spawn_blocking(move || {
                let mut opened = placed.open()?;
                let ready = opened.read();
                Ok((ready, opened))
            })
        };
        let (ready, opened) = first.await.map_err(|e| failed(e.into()))??;
        Ok(Self {
            ready: ready.map_err(failed)?,
            rest: Rest::of(opened),
            _place: None,
        })
    }
}

impl Body for Answer {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<io::Result<Frame<Bytes>>>> {
        if self.ready.is_empty()
            && let Some(rest) = &mut self.rest
        {
            let read = ready!(Pin::new(&mut rest.reading).poll(cx));
            match read.map_err(io::Error::from).flatten() {
                Ok((piece, opened)) => {
                    self.ready = piece;
                    self.rest = Rest::of(opened);
                }
                Err(e) => return Poll::Ready(Some(Err(e))),
            }
        }
        let piece = self.ready.len().min(PIECE);
        Poll::Ready((piece > 0).then(|| Ok(Frame::data(self.ready.split_to(piece)))))
    }

    fn is_end_stream(&self) -> bool {
        self.ready.is_empty() && self.rest.is_none()
    }

    fn size_hint(&self) -> SizeHint {
        let left = self.rest.as_ref().map_or(0, |rest| rest.left);
        SizeHint::with_exact(self.ready.len() as u64 + left)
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
