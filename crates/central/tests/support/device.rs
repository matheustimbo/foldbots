//! The devices of a test: a link by the control socket, `/pair` and `/session` by hand, and a
//! connection with the credential that came.

use super::client::{Client, open_with, protocols};
use super::http::{Answered, request, say, upgrade_with};
use super::{World, soon};
use client_contract::{ClientId, EntryRefusal, EntryRefused, PairAnswer};
use serde_json::{Value, json};
use sha2::Digest;
use std::net::SocketAddr;
use std::path::Path;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpStream, UnixStream};

/// A device that was let in, as it knows itself. Its key is that of the client of its name.
#[derive(Clone)]
pub struct Machine {
    pub name: String,
    pub id: ClientId,
    pub token: String,
}

impl Machine {
    pub fn bearer(&self) -> String {
        format!("Bearer {}", self.token)
    }

    /// A connection with its credential, before its `hello`.
    pub async fn connect(&self, addr: SocketAddr) -> Client {
        Client::over(
            open_with(
                addr,
                &[
                    ("sec-websocket-protocol", &protocols(&self.name)),
                    ("authorization", &self.bearer()),
                ],
            )
            .await
            .expect("it connects"),
        )
    }

    pub async fn client(&self, addr: SocketAddr) -> Client {
        let mut client = self.connect(addr).await;
        assert_eq!(client.hello().await, self.id, "another client");
        client
    }

    /// Why the service does not know it, or none when it does.
    pub async fn refused(&self, addr: SocketAddr) -> Option<EntryRefusal> {
        let more = format!("Authorization: {}\r\n", self.bearer());
        let answer = session(addr, &self.name, &more).await;
        (answer.status != 204).then(|| {
            assert_eq!(answer.status, 401);
            refusal(&answer)
        })
    }
}

/// A browser that was let in, on the page the service serves.
pub struct Browser {
    addr: SocketAddr,
    /// As it goes back to the service.
    pub cookie: String,
}

impl Browser {
    pub async fn let_in(world: &World, name: &str) -> Self {
        let addr = world.addr();
        let (_call, code) = Call::pair(&world.socket()).await;
        let page = format!("Origin: http://{addr}\r\n");
        let answer = post(addr, "/pair", &page, &pair_body(&code, name)).await;
        assert_eq!(answer.status, 200, "{}", shown(&answer));
        Self {
            addr,
            cookie: cookie_in(&answer).expect("a cookie"),
        }
    }

    /// What it puts on whatever the page asks.
    pub fn headers(&self) -> String {
        let Self { addr, cookie } = self;
        format!("Origin: http://{addr}\r\nCookie: {cookie}\r\n")
    }

    pub fn token(&self) -> &str {
        self.cookie.split_once('=').expect("a value").1
    }
}

/// The cookie an answer sets, without its attributes.
pub fn cookie_in(answer: &Answered) -> Option<String> {
    let (cookie, _) = answer.header("set-cookie")?.split_once(';')?;
    Some(cookie.to_owned())
}

/// Asks for the WebSocket with the key of the client called `name`: the status, and why not.
pub async fn knock(addr: SocketAddr, name: &str, more: &str) -> (u16, Option<EntryRefusal>) {
    let spoken = format!("Sec-WebSocket-Protocol: {}\r\n", protocols(name));
    knock_with(addr, &spoken, more).await
}

/// The same with the subprotocols as `spoken` has them.
pub async fn knock_with(addr: SocketAddr, spoken: &str, more: &str) -> (u16, Option<EntryRefusal>) {
    let asked = request(addr, "GET", "/service", &(upgrade_with(spoken) + more));
    let mut stream = TcpStream::connect(addr).await.expect("connected");
    stream.write_all(asked.as_bytes()).await.expect("sent");
    let mut answer = super::http::head(&mut stream).await;
    if answer.status != 101 {
        let read = soon(stream.read_to_end(&mut answer.body)).await;
        read.expect("the rest of a refusal");
    }
    let why = EntryRefused::from_text(&String::from_utf8_lossy(&answer.body));
    (answer.status, why.ok().map(|refused| refused.reason))
}

/// The token of a guest: a test knows it by the name.
pub fn token_of(name: &str) -> String {
    format!("{name:-<43}")
}

/// Writes devices into the store of a service that does not run, as a link of the computer's own command
/// would have let them in long ago.
pub fn authorise(store: &Path, names: &[&str]) {
    let sql = rusqlite::Connection::open(store).expect("the store");
    let hash = |secret: String| sha2::Sha256::digest(secret).to_vec();
    let seen_at = "2026-12-21T07:45:00Z";
    for name in names {
        let id = format!("client_{name}");
        sql.execute(
            "INSERT INTO clients (client_id, key_hash) VALUES (?1, ?2)",
            rusqlite::params![id, hash(key_of(name))],
        )
        .expect("a client");
        sql.execute(
            "INSERT INTO devices (client_id, name, token, added_at, seen_at, seen, way, noticed)
             VALUES (?1, ?2, ?3, ?4, ?4, 0, 'thisComputer', 1)",
            rusqlite::params![id, name, hash(token_of(name)), seen_at],
        )
        .expect("a device");
    }
}

/// The key of the client called `name`.
pub fn key_of(name: &str) -> String {
    format!("{name:-<32}")
}

pub fn posted(addr: SocketAddr, target: &str, more: &str, body: &str) -> String {
    let more = format!("{more}Content-Length: {}\r\n", body.len());
    request(addr, "POST", target, &more) + body
}

pub async fn post(addr: SocketAddr, target: &str, more: &str, body: &str) -> Answered {
    say(addr, posted(addr, target, more, body).as_bytes()).await
}

pub fn pair_body(code: &str, name: &str) -> String {
    json!({ "code": code, "name": name, "key": key_of(name) }).to_string()
}

/// A device asks to be let in, as an app does.
pub async fn pair(addr: SocketAddr, code: &str, name: &str) -> Answered {
    post(addr, "/pair", "", &pair_body(code, name)).await
}

pub async fn session(addr: SocketAddr, name: &str, more: &str) -> Answered {
    let body = json!({ "key": key_of(name) }).to_string();
    post(addr, "/session", more, &body).await
}

/// The body, for a test that fails: one that let a device in holds its token, and is not shown.
fn shown(answer: &Answered) -> String {
    match answer.status {
        200 => "a device was let in".into(),
        _ => String::from_utf8_lossy(&answer.body).into_owned(),
    }
}

pub fn paired(answer: &Answered, name: &str) -> Machine {
    let body = String::from_utf8_lossy(&answer.body);
    assert_eq!(answer.status, 200, "{}", shown(answer));
    let PairAnswer { client_id, token } = PairAnswer::from_text(&body).expect("an answer");
    Machine {
        name: name.into(),
        id: client_id,
        token: token.expect("an app gets its token").0,
    }
}

pub fn refusal(answer: &Answered) -> EntryRefusal {
    let body = String::from_utf8_lossy(&answer.body);
    let EntryRefused { reason } = EntryRefused::from_text(&body).expect("a reason");
    reason
}

/// Refused by `/pair` with this status and reason.
pub fn assert_refused(answer: &Answered, status: u16, reason: EntryRefusal) {
    assert_eq!(answer.status, status, "{}", shown(answer));
    assert_eq!(refusal(answer), reason);
}

/// The service ended this connection because its device left.
pub async fn assert_removed(client: &mut Client) {
    let closed = client.closed().await;
    assert_eq!(closed, Some((1008, "deviceRemoved".into())));
}

/// A caller of the control socket.
pub struct Call(BufReader<UnixStream>);

impl Call {
    pub async fn silent(socket: &Path) -> Self {
        Self::connect(socket).await.expect("a socket")
    }

    /// None when no service is there.
    pub async fn connect(socket: &Path) -> Option<Self> {
        let stream = soon(UnixStream::connect(socket)).await.ok()?;
        Some(Self(BufReader::new(stream)))
    }

    pub async fn say(&mut self, bytes: &[u8]) {
        // A caller the service closed learns so when it reads.
        soon(self.0.get_mut().write_all(bytes)).await.ok();
    }

    pub async fn new(socket: &Path, order: Value) -> Self {
        let mut call = Self::silent(socket).await;
        call.say(format!("{order}\n").as_bytes()).await;
        call
    }

    /// The next thing the service says. None when it closed the call.
    pub async fn told(&mut self) -> Option<Value> {
        let mut line = String::new();
        let read = soon(self.0.read_line(&mut line)).await;
        read.is_ok_and(|n| n > 0)
            .then(|| serde_json::from_str(&line).expect("json"))
    }

    /// Asks for a link, and gives its code. The link lives as long as the call.
    pub async fn pair(socket: &Path) -> (Self, String) {
        let mut call = Self::new(socket, json!({ "order": "pair" })).await;
        let told = call.told().await.expect("an answer");
        assert_eq!(told["told"], "link", "{told}");
        let code = told["code"].as_str().expect("a code").to_owned();
        (call, code)
    }
}

pub async fn order(socket: &Path, order: Value) -> Value {
    let mut call = Call::new(socket, order).await;
    let told = call.told().await.expect("an answer");
    assert_eq!(call.told().await, None);
    told
}

/// Lets a device in by a link of the computer's own command.
pub async fn let_in(addr: SocketAddr, socket: &Path, name: &str) -> Machine {
    let (_call, code) = Call::pair(socket).await;
    paired(&pair(addr, &code, name).await, name)
}
