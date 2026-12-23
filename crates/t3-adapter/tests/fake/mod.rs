//! An in-process stand-in for a T3 Code server, for what a real server will not do on demand:
//! answer with a wrong status, never answer, send a defect or a malformed frame. It speaks just
//! enough HTTP/1.1 and runs a WebSocket handler the test supplies.

#![allow(dead_code)]

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use t3_adapter::Endpoint;
use t3_adapter::secret::SessionToken;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

pub type Socket = WebSocketStream<TcpStream>;
type SocketHandler = Arc<dyn Fn(Socket) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// How the fake answers one HTTP request.
pub enum Reply {
    /// A status and a body.
    Body(u16, Vec<u8>),
    /// Reads the request and never answers.
    Never,
    /// Accepts the WebSocket and runs the socket handler on it.
    Upgrade,
}

impl Reply {
    pub fn json(value: Value) -> Self {
        Reply::Body(200, value.to_string().into_bytes())
    }
}

/// Starts a fake server on a free loopback port. `http` answers each request by method and path
/// (with its query). `socket` runs on each accepted WebSocket.
pub async fn serve<H, S, F>(http: H, socket: S) -> Endpoint
where
    H: Fn(&str, &str) -> Reply + Send + Sync + 'static,
    S: Fn(Socket) -> F + Send + Sync + 'static,
    F: Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(accept(listener, http, socket));
    Endpoint::parse(&format!("http://127.0.0.1:{port}")).expect("endpoint")
}

/// Serves on `listener` as [`serve`] does, until it is dropped, which closes every connection.
pub async fn accept<H, S, F>(listener: TcpListener, http: H, socket: S)
where
    H: Fn(&str, &str) -> Reply + Send + Sync + 'static,
    S: Fn(Socket) -> F + Send + Sync + 'static,
    F: Future<Output = ()> + Send + 'static,
{
    let http = Arc::new(http);
    let socket: SocketHandler = Arc::new(move |ws| Box::pin(socket(ws)));
    let mut open = tokio::task::JoinSet::new();
    while let Ok((stream, _)) = listener.accept().await {
        let (http, socket) = (http.clone(), socket.clone());
        open.spawn(async move { answer(stream, &*http, socket).await });
    }
}

/// A fake whose ticket endpoint answers a ticket and whose `/ws` runs `socket`.
pub async fn with_socket<S, F>(socket: S) -> Endpoint
where
    S: Fn(Socket) -> F + Send + Sync + 'static,
    F: Future<Output = ()> + Send + 'static,
{
    serve(
        |method, path| match (method, path) {
            ("POST", "/api/auth/websocket-ticket/rpc") => {
                Reply::json(json!({ "ticket": "tic-fake" }))
            }
            ("GET", path) if path.starts_with("/ws?") => Reply::Upgrade,
            _ => Reply::Body(404, Vec::new()),
        },
        socket,
    )
    .await
}

pub fn token() -> SessionToken {
    SessionToken::new("tok-fake")
}

async fn answer(
    mut stream: TcpStream,
    http: &(dyn Fn(&str, &str) -> Reply + Send + Sync),
    socket: SocketHandler,
) {
    let Some(head) = peek_head(&stream).await else {
        return;
    };
    let mut words = head.split_whitespace();
    let (method, path) = (
        words.next().unwrap_or_default().to_owned(),
        words.next().unwrap_or_default().to_owned(),
    );
    match http(&method, &path) {
        Reply::Upgrade => {
            if let Ok(ws) = tokio_tungstenite::accept_async(stream).await {
                socket(ws).await;
            }
        }
        Reply::Never => {
            read_request(&mut stream, &head).await;
            std::future::pending::<()>().await;
        }
        Reply::Body(status, body) => {
            read_request(&mut stream, &head).await;
            let head = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes()).await;
            let _ = stream.write_all(&body).await;
            let _ = stream.shutdown().await;
        }
    }
}

/// The request head, without consuming it, so a WebSocket handshake can still read it.
async fn peek_head(stream: &TcpStream) -> Option<String> {
    let mut buffer = vec![0u8; 16 * 1024];
    for _ in 0..200 {
        let read = stream.peek(&mut buffer).await.ok()?;
        let text = String::from_utf8_lossy(&buffer[..read]);
        if let Some(end) = text.find("\r\n\r\n") {
            return Some(text[..end + 4].to_owned());
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    None
}

async fn read_request(stream: &mut TcpStream, head: &str) {
    let length = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let mut rest = vec![0u8; head.len() + length];
    let _ = stream.read_exact(&mut rest).await;
}

/// The next text frame the client sent, as JSON, skipping control frames.
pub async fn receive(ws: &mut Socket) -> Option<Value> {
    while let Some(Ok(message)) = ws.next().await {
        if let Message::Text(text) = message {
            return serde_json::from_str(&text).ok();
        }
    }
    None
}

/// The next request the client sent: its id and its tag. Acks and interrupts are skipped.
pub async fn next_request(ws: &mut Socket) -> Option<(String, String)> {
    loop {
        let frame = receive(ws).await?;
        if frame["_tag"] == "Request" {
            return Some((
                frame["id"].as_str()?.to_owned(),
                frame["tag"].as_str()?.to_owned(),
            ));
        }
    }
}

pub async fn send(ws: &mut Socket, frame: Value) {
    let _ = ws.send(Message::text(frame.to_string())).await;
}

pub async fn send_text(ws: &mut Socket, text: &str) {
    let _ = ws.send(Message::text(text.to_owned())).await;
}

pub fn success(id: &str, value: Value) -> Value {
    json!({ "_tag": "Exit", "requestId": id, "exit": { "_tag": "Success", "value": value } })
}

pub fn chunk(id: &str, values: Value) -> Value {
    json!({ "_tag": "Chunk", "requestId": id, "values": values })
}
