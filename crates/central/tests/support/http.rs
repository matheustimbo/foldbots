//! Plain HTTP by hand, so that a test sends exactly what it says.

use super::soon;
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Debug)]
pub struct Answered {
    pub status: u16,
    /// The names in small letters.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Answered {
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut found = self.headers.iter().filter(|(n, _)| n == name);
        let value = found.next().map(|(_, value)| value.as_str());
        assert!(found.next().is_none(), "two of {name}");
        value
    }

    pub fn read(bytes: &[u8]) -> Self {
        let end = bytes.windows(4).position(|w| w == b"\r\n\r\n");
        let end = end.unwrap_or_else(|| panic!("no answer: {:?}", String::from_utf8_lossy(bytes)));
        let head = std::str::from_utf8(&bytes[..end]).expect("text");
        let mut lines = head.split("\r\n");
        let status = lines.next().and_then(|line| line.split(' ').nth(1));
        Self {
            status: status.and_then(|s| s.parse().ok()).expect("a status"),
            headers: lines
                .filter_map(|line| line.split_once(": "))
                .map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned()))
                .collect(),
            body: bytes[end + 4..].to_vec(),
        }
    }
}

/// Sends `bytes` on a connection of its own, and reads until the service ends it.
pub async fn say(addr: SocketAddr, bytes: &[u8]) -> Answered {
    let mut stream = TcpStream::connect(addr).await.expect("connected");
    stream.write_all(bytes).await.expect("sent");
    let mut answer = vec![];
    soon(stream.read_to_end(&mut answer)).await.expect("read");
    Answered::read(&answer)
}

/// The same to a service that may die meanwhile: none when no whole answer came.
pub async fn try_say(addr: SocketAddr, bytes: &[u8]) -> Option<Answered> {
    let mut stream = TcpStream::connect(addr).await.ok()?;
    stream.write_all(bytes).await.ok()?;
    let mut answer = vec![];
    soon(stream.read_to_end(&mut answer)).await.ok()?;
    let headed = answer.windows(4).any(|w| w == b"\r\n\r\n");
    let answer = headed.then(|| Answered::read(&answer))?;
    let length = answer.header("content-length").unwrap_or("0");
    (length.parse() == Ok(answer.body.len())).then_some(answer)
}

pub fn request(addr: SocketAddr, method: &str, target: &str, more: &str) -> String {
    format!("{method} {target} HTTP/1.1\r\nHost: {addr}\r\n{more}\r\n")
}

pub async fn get(addr: SocketAddr, target: &str) -> Answered {
    say(addr, request(addr, "GET", target, "").as_bytes()).await
}

/// The headers of an upgrade by the guest called `name`.
pub fn upgrade(name: &str) -> String {
    let headers = super::client::guest(name);
    let headers = headers.map(|(name, value)| format!("{name}: {value}\r\n"));
    upgrade_with(&headers.concat())
}

/// The headers of an upgrade, and `more`.
pub fn upgrade_with(more: &str) -> String {
    "Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
     Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n"
        .to_owned()
        + more
}

/// The head of the answer to an upgrade: the connection stays open behind it.
pub async fn head(stream: &mut TcpStream) -> Answered {
    let mut answer = vec![];
    while !answer.ends_with(b"\r\n\r\n") {
        answer.push(soon(stream.read_u8()).await.expect("answered"));
    }
    Answered::read(&answer)
}
