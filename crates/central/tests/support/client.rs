//! A client over a real socket. It reads every frame with the contract's own decoder, and holds
//! what the contract's rules say a client holds.

use super::device::token_of;
use super::held::Held;
use super::soon;
use client_contract::*;
use futures_util::{SinkExt, StreamExt};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::Role;
use tokio_tungstenite::tungstenite::{Error, Message as Ws};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

pub struct Client {
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
    pub held: Held,
    /// Every frame of this connection, in order.
    pub frames: Vec<ServiceFrame>,
    last_seq: u64,
    floor: u64,
}

/// Every real path of the computer a test plays holds this word, and no frame may.
pub const SECRET: &str = "made-up-owner-7f3a";

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A command id no other call gives, with the length the service asks for.
pub fn new_id() -> CommandId {
    CommandId(format!(
        "test-command-{:016}",
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

pub fn envelope(command: Command) -> CommandEnvelope {
    CommandEnvelope {
        command_id: new_id(),
        command,
    }
}

/// The subprotocols of the client called `name`: the key is the same for the same name.
pub fn protocols(name: &str) -> String {
    format!("{SUBPROTOCOL}, {CLIENT_KEY_PREFIX}{name:-<32}")
}

/// The headers of an upgrade by the guest called `name`.
pub fn guest(name: &str) -> [(&'static str, String); 2] {
    [
        ("sec-websocket-protocol", protocols(name)),
        ("authorization", format!("Bearer {}", token_of(name))),
    ]
}

/// A connection of the guest called `name`.
pub async fn open(
    addr: SocketAddr,
    name: &str,
) -> Result<WebSocketStream<MaybeTlsStream<TcpStream>>, Error> {
    let headers = guest(name);
    let headers = headers.each_ref().map(|(name, value)| (*name, &value[..]));
    open_with(addr, &headers).await
}

pub async fn open_with(
    addr: SocketAddr,
    headers: &[(&'static str, &str)],
) -> Result<WebSocketStream<MaybeTlsStream<TcpStream>>, Error> {
    let mut request = format!("ws://{addr}/").into_client_request()?;
    for (name, value) in headers {
        let value = value.parse().expect("a header");
        request.headers_mut().insert(*name, value);
    }
    soon(connect_async(request)).await.map(|(socket, _)| socket)
}

/// The end of a connection: the close frame's code and reason, or none when it just broke.
pub type Closed = Option<(u16, String)>;

impl Client {
    /// A connection of the guest called `name`.
    pub async fn connect(addr: SocketAddr, name: &str) -> Self {
        Self::resume(addr, name, Held::default()).await
    }

    /// A new connection of a client that still holds what it held.
    pub async fn resume(addr: SocketAddr, name: &str, held: Held) -> Self {
        let socket = open(addr, name).await.expect("it connects");
        Self {
            held,
            ..Self::over(socket)
        }
    }

    pub fn over(socket: WebSocketStream<MaybeTlsStream<TcpStream>>) -> Self {
        Self {
            socket,
            held: Held::default(),
            frames: vec![],
            last_seq: 0,
            floor: 0,
        }
    }

    /// The socket under the frames. Nothing may be on its way when it is taken.
    pub fn raw(&mut self) -> &mut TcpStream {
        match self.socket.get_mut() {
            MaybeTlsStream::Plain(stream) => stream,
            _ => unreachable!("no test speaks TLS"),
        }
    }

    /// Takes at least `least` bytes off the socket into `taken`, and answers nothing. No byte came
    /// when the service ended the connection.
    pub async fn take_raw(&mut self, taken: &mut Vec<u8>, least: usize) -> usize {
        let before = taken.len();
        while taken.len() < before + least {
            taken.reserve(64 << 10);
            if !matches!(soon(self.raw().read_buf(taken)).await, Ok(1..)) {
                break;
            }
        }
        taken.len() - before
    }

    /// Goes on by frames, from the bytes [`Client::take_raw`] took.
    pub async fn and_read(self, taken: Vec<u8>) -> Self {
        let stream = self.socket.into_inner();
        let socket = WebSocketStream::from_partially_read(stream, taken, Role::Client, None).await;
        Self { socket, ..self }
    }

    /// Sends a text frame, or says that the connection broke.
    pub async fn try_send(&mut self, text: String) -> Result<(), Error> {
        soon(self.socket.send(Ws::text(text))).await
    }

    /// Sends a frame without a word on how that went: the other side may be gone, or not reading.
    pub async fn send_frame(&mut self, frame: Ws) {
        self.socket.send(frame).await.ok();
    }

    pub async fn send_raw(&mut self, frame: Ws) {
        soon(self.socket.send(frame)).await.expect("sent");
    }

    pub async fn send(&mut self, envelope: &CommandEnvelope) {
        self.held.sent(envelope);
        let text = serde_json::to_string(envelope).expect("json");
        self.send_raw(Ws::text(text)).await;
    }

    /// The next frame, or how the connection ended.
    pub async fn next(&mut self) -> Result<ServiceFrame, Closed> {
        loop {
            match soon(self.socket.next()).await {
                Some(Ok(Ws::Text(text))) => {
                    // On every connection of every test: where the computer has things is its own.
                    assert!(!text.contains(SECRET), "a real path is in a frame");
                    let frame = ServiceFrame::from_text(&text)
                        .unwrap_or_else(|e| panic!("a frame no client reads: {e}"));
                    check_taken(&frame);
                    assert!(
                        !holds_a_commit(&text),
                        "the name of a version is in a frame: {text}"
                    );
                    if let Some(update) = update_in(&frame) {
                        check_update(self.held.update.as_ref(), update);
                    }
                    self.check_order(&frame);
                    self.held.take(&frame);
                    self.frames.push(frame.clone());
                    return Ok(frame);
                }
                Some(Ok(Ws::Close(frame))) => {
                    return Err(frame.map(|f| (f.code.into(), f.reason.to_string())));
                }
                Some(Ok(Ws::Ping(_) | Ws::Pong(_))) => {}
                Some(Ok(other)) => panic!("not a text frame: {other:?}"),
                Some(Err(_)) | None => return Err(None),
            }
        }
    }

    /// The contract's rule on `seq` and `position`, on every connection of every test.
    fn check_order(&mut self, frame: &ServiceFrame) {
        match frame {
            ServiceFrame::Event(e) => {
                assert!(e.seq.0 > self.last_seq, "seq {} does not grow", e.seq.0);
                assert!(
                    e.seq.0 > self.floor,
                    "seq {} at or below a position",
                    e.seq.0
                );
                self.last_seq = e.seq.0;
            }
            ServiceFrame::Reply(r) => {
                let position = match &r.reply {
                    Reply::StateRead(s) => s.position.0,
                    Reply::MessagesRead(p) => p.position.0,
                    Reply::EndedRequestsRead(p) => p.position.0,
                    Reply::RemovedBotNoticesRead(p) => p.position.0,
                    Reply::TasksRead(p) => p.position.0,
                    Reply::TaskRead(p) => p.position.0,
                    Reply::RoutinesRead(p) => p.position.0,
                    Reply::RoutineRunsRead(p) => p.position.0,
                    _ => return,
                };
                assert!(
                    position >= self.last_seq,
                    "position below an event before it"
                );
                self.floor = self.floor.max(position);
            }
        }
    }

    /// Reads until the reply to `id`. The events before it are applied on the way.
    pub async fn reply_to(&mut self, id: &CommandId) -> Reply {
        loop {
            match self.next().await {
                Ok(ServiceFrame::Reply(r)) if r.command_id == *id => return r.reply,
                Ok(_) => {}
                Err(closed) => panic!("closed before the reply: {closed:?}"),
            }
        }
    }

    pub async fn ask_with(&mut self, envelope: &CommandEnvelope) -> Reply {
        self.send(envelope).await;
        self.reply_to(&envelope.command_id).await
    }

    pub async fn ask(&mut self, command: Command) -> Reply {
        self.ask_with(&envelope(command)).await
    }

    /// Reads until an event `pick` takes.
    pub async fn event<T>(&mut self, pick: impl Fn(&Event) -> Option<T>) -> T {
        loop {
            match self.next().await {
                Ok(ServiceFrame::Event(e)) => {
                    if let Some(found) = pick(&e.event) {
                        return found;
                    }
                }
                Ok(_) => {}
                Err(closed) => panic!("closed before the event: {closed:?}"),
            }
        }
    }

    /// Reads until the connection ends. One that is asked now and then whether it is there never does, so
    /// the whole wait is bounded.
    pub async fn closed(&mut self) -> Closed {
        soon(async {
            loop {
                if let Err(closed) = self.next().await {
                    return closed;
                }
            }
        })
        .await
    }

    pub async fn hello(&mut self) -> ClientId {
        let hello = Command::Hello(Hello {
            contract_version: CONTRACT_VERSION,
        });
        match self.ask(hello).await {
            Reply::Welcome(w) => w.client_id,
            other => panic!("not welcomed: {other:?}"),
        }
    }

    pub async fn state(&mut self) -> StateRead {
        match self.ask(Command::ReadState).await {
            Reply::StateRead(s) => s,
            other => panic!("not a state: {other:?}"),
        }
    }

    /// What it reads of the updates now.
    pub async fn update(&mut self) -> Update {
        *self.state().await.update.expect("an update")
    }

    /// Reads until the updates are as `is` says.
    pub async fn until(&mut self, is: impl Fn(&Update) -> bool) -> Update {
        // The service asks now and then whether the client is there, so the whole wait is bounded.
        soon(self.event(|event| match event {
            Event::UpdateChanged(changed) if is(&changed.update) => Some(*changed.update.clone()),
            _ => None,
        }))
        .await
    }

    pub async fn page(&mut self, channel: &str, before: Option<&MessageId>) -> MessagesRead {
        let read = Command::ReadMessages(ReadMessages {
            channel_id: super::ch(channel),
            before: before.cloned(),
        });
        match self.ask(read).await {
            Reply::MessagesRead(p) => p,
            other => panic!("not a page: {other:?}"),
        }
    }

    pub async fn ended(
        &mut self,
        channel: &str,
        before: Option<&BotRequestId>,
    ) -> EndedRequestsRead {
        let read = Command::ReadEndedRequests(ReadEndedRequests {
            channel_id: super::ch(channel),
            before: before.cloned(),
        });
        match self.ask(read).await {
            Reply::EndedRequestsRead(p) => p,
            other => panic!("not a page of requests: {other:?}"),
        }
    }

    /// The first open request, read whole, with its token.
    pub async fn read_request(&mut self, id: &BotRequestId) -> RequestRead {
        let read = Command::ReadRequest(ReadRequest {
            request_id: id.clone(),
        });
        match self.ask(read).await {
            Reply::RequestRead(r) => r,
            other => panic!("not a request: {other:?}"),
        }
    }

    pub async fn drop_connection(self) -> Held {
        self.held
    }
}

/// The contract's rule on a folder that a bot has, on every connection of every test: the frame says which.
fn check_taken(frame: &ServiceFrame) {
    let ServiceFrame::Reply(ReplyEnvelope { reply, .. }) = frame else {
        return;
    };
    match reply {
        Reply::FoldersRead(read) => {
            for folder in read.folders.iter() {
                let taken = folder.state == FolderState::TakenByBot;
                assert_eq!(taken, folder.bot_id.is_some(), "{folder:?}");
            }
        }
        Reply::CommandRejected(r) if r.folder_problem == Some(FolderProblem::TakenByBot) => {
            assert!(r.bot_id.is_some(), "{r:?}");
        }
        _ => {}
    }
}

/// 40 digits as git writes them, and not one letter that a test wrote 40 times. No client has a use for a
/// version's name, and none hears it.
fn holds_a_commit(text: &str) -> bool {
    let is_digit = |b: &u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
    text.as_bytes()
        .split(|b| !is_digit(b))
        .any(|digits| digits.len() >= 40 && digits.iter().any(u8::is_ascii_digit))
}

/// What a frame says of the updates.
pub fn update_in(frame: &ServiceFrame) -> Option<&Update> {
    match frame {
        ServiceFrame::Event(e) => match &e.event {
            Event::UpdateChanged(changed) => Some(&changed.update),
            _ => None,
        },
        ServiceFrame::Reply(r) => match &r.reply {
            Reply::StateRead(state) => state.update.as_deref(),
            _ => None,
        },
    }
}

/// What the contract's types cannot say of an update, on every connection of every test: the rules of
/// `every_recorded_update_agrees_with_itself` in the contract. `before` is what the client held.
fn check_update(before: Option<&Update>, update: &Update) {
    if let Some(before) = before.filter(|before| before.phase != update.phase) {
        let (before, after) = (&before.since.0, &update.since.0);
        assert!(
            before < after,
            "a phase since {after}, after {before}: {update:?}"
        );
    }
    let ends = [
        update.look.as_ref().map(|look| &look.at),
        update.last.as_ref().map(|last| &last.at),
        update.left.as_ref().map(|left| &left.at),
    ];
    let notices = update.notices.iter().map(|notice| &notice.at);
    for end in ends.into_iter().flatten().chain(notices) {
        assert!(
            end.0 <= update.since.0,
            "a phase before the end before it: {update:?}"
        );
    }
    let under_way = !matches!(update.phase, UpdatePhase::Idle | UpdatePhase::Looking);
    assert_eq!(update.run.is_some(), under_way, "who began it: {update:?}");
    assert!(
        !under_way || update.offer.is_some(),
        "what it brings: {update:?}"
    );
    if let Some(run) = &update.run {
        assert!(
            run.at.0 <= update.since.0,
            "a phase before its run: {update:?}"
        );
    }
    if let Some(last) = &update.last {
        let failed = last.result == UpdateResult::Failed;
        let known = !matches!(last.result, UpdateResult::Unknown(_));
        assert!(
            !known || last.problem.is_some() == failed,
            "why it failed: {update:?}"
        );
        assert!(
            last.run.at.0 <= last.at.0,
            "an end before its run: {update:?}"
        );
    }
    if let (Some(last), Some(left)) = (&update.last, &update.left) {
        assert!(
            last.at.0 <= left.at.0,
            "one left before the last: {update:?}"
        );
        assert!(
            last.run.run_id != left.run.run_id,
            "one run, two ends: {update:?}"
        );
    }
    if let [first, second] = &update.notices[..] {
        assert!(
            first.client_id != second.client_id,
            "two of one device: {update:?}"
        );
        assert!(first.waiting > second.waiting, "what waits: {update:?}");
    }
}

pub fn post(channel: &str, body: &str) -> Command {
    Command::PostMessage(PostMessage {
        channel_id: super::ch(channel),
        text: super::text(body),
        attachments: super::list(vec![]),
        to: None,
    })
}

pub fn mark(channel: &str, message: &MessageId) -> Command {
    Command::MarkRead(MarkRead {
        channel_id: super::ch(channel),
        up_to: message.clone(),
    })
}

pub fn answer(request: &BotRequestId, reply: RequestReply) -> Command {
    Command::AnswerBotRequest(AnswerBotRequest {
        request_id: request.clone(),
        reply,
    })
}

pub fn approve(token: &ApprovalToken) -> RequestReply {
    RequestReply::ApproveOnce(OnceApproval {
        approval_token: token.clone(),
    })
}

pub const ACCEPTED: Reply = Reply::CommandAccepted(CommandAccepted {
    already_applied: false,
});
pub const ALREADY: Reply = Reply::CommandAccepted(CommandAccepted {
    already_applied: true,
});

pub fn rejected(reason: CommandRejection) -> Reply {
    Reply::CommandRejected(CommandRejected {
        reason,
        folder_problem: None,
        bot_id: None,
    })
}
