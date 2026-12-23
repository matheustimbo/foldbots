//! What stands before the service when another device calls it: a small proxy that does to a request what
//! `tailscale serve` does. It passes the `Host` of the caller on, takes out the headers it sets itself
//! when the caller sent them, and sets its own.

use super::client::{Client, open_with, protocols};
use super::device::{Call, cookie_in, key_of, pair_body};
use super::http::{Answered, head, say, upgrade_with};
use super::{World, soon};
use client_contract::{EntryRefusal, EntryRefused};
use serde_json::json;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;

/// The name of the computer on a tailnet, made up.
pub const NAME: &str = "machine.example-tailnet.ts.net";
pub const ADDRESS: &str = "https://machine.example-tailnet.ts.net";

/// How a request reached the proxy.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Road {
    /// From another device of the tailnet.
    Serve,
    /// From the internet, through Funnel.
    Funnel,
}

/// The proxy, until it drops.
pub struct Proxy {
    pub addr: SocketAddr,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Proxy {
    pub async fn before(service: SocketAddr, road: Road) -> Self {
        Self::slow(service, road, None).await
    }

    /// One whose caller takes at most this many bytes a second.
    pub async fn slow(service: SocketAddr, road: Road, rate: Option<u32>) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bound");
        let addr = listener.local_addr().expect("an address");
        let task = tokio::spawn(async move {
            let mut open = JoinSet::new();
            while let Ok((caller, _)) = listener.accept().await {
                open.spawn(pass_on(caller, service, road, rate));
            }
        });
        Self { addr, task }
    }
}

async fn pass_on(mut caller: TcpStream, service: SocketAddr, road: Road, rate: Option<u32>) {
    let mut asked = vec![];
    let end = loop {
        if let Some(at) = asked.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if !matches!(caller.read_buf(&mut asked).await, Ok(1..)) {
            return;
        }
    };
    let rest = asked.split_off(end + 4);
    let Ok(mut to) = TcpStream::connect(service).await else {
        return;
    };
    let asked = rewritten(std::str::from_utf8(&asked[..end]).expect("text"), road);
    if to
        .write_all(&[asked.as_bytes(), &rest].concat())
        .await
        .is_err()
    {
        return;
    }
    let ((mut from_caller, mut to_caller), (mut from_service, mut to_service)) =
        (caller.split(), to.split());
    let up = async {
        tokio::io::copy(&mut from_caller, &mut to_service)
            .await
            .ok();
        to_service.shutdown().await.ok();
        std::future::pending::<()>().await;
    };
    let down = async {
        let (mut piece, mut any) = (vec![0; 16 << 10], false);
        while let Ok(read @ 1..) = from_service.read(&mut piece).await {
            any = true;
            if to_caller.write_all(&piece[..read]).await.is_err() {
                return;
            }
            if let Some(rate) = rate {
                tokio::time::sleep(Duration::from_secs(1).mul_f64(read as f64 / f64::from(rate)))
                    .await;
            }
        }
        if !any {
            let lost = b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n";
            to_caller.write_all(lost).await.ok();
        }
        to_caller.shutdown().await.ok();
    };
    tokio::select! {
        () = up => {}
        () = down => {}
    }
}

fn rewritten(asked: &str, road: Road) -> String {
    let mut lines = asked.split("\r\n");
    let first = lines.next().expect("a first line");
    let name = |line: &str| {
        let name = line.split_once(':').expect("a header").0;
        name.to_ascii_lowercase()
    };
    let (host, kept): (Vec<_>, Vec<_>) = lines
        .filter(|line| {
            let name = name(line);
            !(name.starts_with("x-forwarded-")
                || name.starts_with("tailscale-")
                || name == "forwarded")
        })
        .partition(|line| name(line) == "host");
    let host = host.first().expect("a host");
    let called = host.split_once(':').expect("a header").1.trim();
    let mut sent = format!("{first}\r\n{host}\r\n");
    for line in kept {
        sent += &format!("{line}\r\n");
    }
    sent += &format!(
        "X-Forwarded-Host: {called}\r\nX-Forwarded-Proto: https\r\nX-Forwarded-For: 100.64.0.7\r\n"
    );
    sent += match road {
        Road::Serve => {
            "Tailscale-User-Login: owner@example.com\r\nTailscale-User-Name: Owner\r\n\
             Tailscale-Headers-Info: https://tailscale.com/s/serve-headers\r\n"
        }
        Road::Funnel => "Tailscale-Funnel-Request: ?1\r\n",
    };
    sent + "\r\n"
}

/// A request that calls the service `host`, to be sent to it or to the proxy before it.
pub fn called(host: &str, method: &str, target: &str, more: &str, body: &str) -> String {
    let length = body.len();
    let length = match method {
        "POST" => format!("Content-Length: {length}\r\n"),
        _ => String::new(),
    };
    format!("{method} {target} HTTP/1.1\r\nHost: {host}\r\n{more}{length}\r\n{body}")
}

/// Asks for the WebSocket by the name `host`, with the key of the client called `key`: the status, and
/// why not.
pub async fn knock_at(
    to: SocketAddr,
    host: &str,
    key: &str,
    more: &str,
) -> (u16, Option<EntryRefusal>) {
    let spoken = format!("Sec-WebSocket-Protocol: {}\r\n", protocols(key));
    let asked = called(host, "GET", "/service", &(upgrade_with(&spoken) + more), "");
    let mut stream = TcpStream::connect(to).await.expect("connected");
    stream.write_all(asked.as_bytes()).await.expect("sent");
    let mut answer = head(&mut stream).await;
    if answer.status != 101 {
        let read = soon(stream.read_to_end(&mut answer.body)).await;
        read.expect("the rest of a refusal");
    }
    let why = EntryRefused::from_text(&String::from_utf8_lossy(&answer.body));
    (answer.status, why.ok().map(|refused| refused.reason))
}

pub async fn session_at(to: SocketAddr, host: &str, key: &str, more: &str) -> Answered {
    let body = json!({ "key": key_of(key) }).to_string();
    say(to, called(host, "POST", "/session", more, &body).as_bytes()).await
}

pub async fn pair_at(to: SocketAddr, host: &str, more: &str, code: &str, name: &str) -> Answered {
    let body = pair_body(code, name);
    say(to, called(host, "POST", "/pair", more, &body).as_bytes()).await
}

/// A browser that was let in by the outside name.
pub struct Phone {
    pub cookie: String,
}

impl Phone {
    pub async fn let_in(world: &World, proxy: &Proxy, name: &str) -> Self {
        let (_call, code) = Call::pair(&world.socket()).await;
        let page = format!("Origin: {ADDRESS}\r\n");
        let answer = pair_at(proxy.addr, NAME, &page, &code, name).await;
        assert_eq!(answer.status, 200);
        Self {
            cookie: cookie_in(&answer).expect("a cookie"),
        }
    }

    pub fn token(&self) -> &str {
        self.cookie.split_once('=').expect("a value").1
    }

    pub fn headers(&self) -> String {
        format!("Origin: {ADDRESS}\r\nCookie: {}\r\n", self.cookie)
    }

    /// A connection with the key of the client called `key`, before its `hello`.
    pub async fn connect(&self, to: SocketAddr, key: &str) -> Client {
        let headers = [
            ("host", NAME),
            ("origin", ADDRESS),
            ("cookie", &self.cookie),
            ("sec-websocket-protocol", &protocols(key)),
        ];
        Client::over(open_with(to, &headers).await.expect("it connects"))
    }
}
