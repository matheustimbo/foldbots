//! The node's gate to T3 Code: the one way there for the central service, which holds no session of T3
//! Code's. The central service faces the network, and T3 Code's session may read all that the owner has in
//! it and change its settings. So the node service alone holds one, and lets through what is on a closed
//! list ([`list`]). All else is refused, and the node's log tells its kind.
//!
//! - **Where it is.** A Unix socket of this user's alone (mode `0600`, in a folder of mode `0700`) at
//!   `<run>/.gate/t3.sock`, where `run` is the node's own folder: no bot's jail shows it, and no bot has a
//!   name that begins with a dot. A caller of another user is not heard.
//! - **What it speaks.** T3 Code's own frames over a WebSocket, so the connector speaks to it as it would
//!   to T3 Code. The three calls that T3 Code answers over HTTP, or that no caller may make whole, have
//!   names of the gate's own, `foldbots.…`.
//! - **What passes** is written anew from what was understood of it.
//! - **What T3 Code answers** goes back whole for a thread of a bot. Of the settings only the bots' own
//!   instances go back, and of the projects only those of the bots' folders: no title, no project, no
//!   thread and no provider of the owner's own. When one of those fails, or T3 Code gives no answer, the
//!   caller is told so and nothing of why.
//! - **A bot's thread can be on an instance of the owner's own**, when someone picks one there. What asks
//!   there then has the owner's power, so nothing of it is answered, no mode is set and nothing goes on
//!   ([`list::is_a_bots`]). It still stops.
//! - **What is looked at is still so when the command gets there**, as far as the gate's callers go: one that
//!   looks at a thread first waits until T3 Code answered the one before it there ([`Behind::turn_in`]). One
//!   without an answer within [`TURN_MAX`] is made void before the next looks ([`Call::settle`]), so it does
//!   nothing after that, however late T3 Code comes to it.
//!   Whoever is at T3 Code itself, as the owner is, takes no turn here. Between the look and the command they
//!   can still change the thread.
//! - **Each connection has its own to T3 Code**, made with the node's session as it comes and gone with
//!   it, so either side may stop and start again.
//!
//! A bot is known here from when the node registered it until it withdraws it ([`Bots`]). The threads of
//! one that is paused or gone still stop, and still read: a thread's id says that it is a bot's.
//!
//! # With no wall
//!
//! In a node whose file says `"wall": "none"` a bot is the owner's own user. It can read this node's files, the
//! session of T3 Code among them, and it can call this socket. **So the gate keeps nothing from a bot there**, and
//! what is said above of jails does not hold. What still holds is that the central service has no session, and that
//! what it asks for itself is held to the list. But whoever speaks for the central service can write to a bot, as
//! the owner does, and such a bot can do what the session can and more. The gate is no wall against that.

mod list;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use private_socket::{Entry, SocketError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{OwnedMutexGuard, Semaphore, mpsc, oneshot};
use tokio::task::{AbortHandle, JoinHandle, JoinSet};
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::client::{Connection, projects};
use crate::engine::name_instance;
use crate::error::Result;
use crate::ids::ThreadId;
use crate::model::{EnvironmentDescriptor, ListedProject};
use crate::requests::refused_before;
use crate::rpc::{GetSettings, GetThreadWork, Rpc};
use crate::secret::SessionToken;
use crate::transport::{CallError, Transport};
use crate::turn::ThreadWork;
use crate::{Endpoint, T3Client, T3Error};
use broker::Slot;
use list::{First, Passed, Refused};

/// The folder of the gate's socket in the node's own, and the socket's name there.
const FOLDER: &str = ".gate";
const SOCKET: &str = "t3.sock";

/// The most callers at once. The central service has one connection, and two while it makes another.
const CONNECTIONS_MAX: usize = 8;

/// The most calls one caller may wait for at once, its streams among them.
const CALLS_MAX: usize = 512;

/// With this many changes of one stream held for a caller that takes none, no more is asked for.
const HELD_MAX: usize = 256;

/// The longest message heard: a message of the owner's at T3 Code's own limit fits, however it is spelled.
const HEARD_MAX: usize = 2 << 20;

/// The longest message told: a whole thread comes as one.
const TOLD_MAX: usize = 256 << 20;

/// How long a caller may take to open its WebSocket, and T3 Code to take the connection behind it.
const OPENS_WITHIN: Duration = Duration::from_secs(10);

/// How long the commands behind one in its thread wait for T3 Code's answer to it. The next then has T3 Code say
/// what became of it. The connector waits as long, and then sends the command again.
const TURN_MAX: Duration = Duration::from_secs(10);

/// How long one kind of refusal is not said again.
const SAID_ONCE_IN: Duration = Duration::from_secs(60);

/// Where the gate of the node with this `run` folder is.
pub(crate) fn socket_in(run: &Path) -> PathBuf {
    run.join(FOLDER).join(SOCKET)
}

// ---------- the bots ----------

/// A bot as the node registered it.
#[derive(Clone, Debug)]
pub(crate) struct Registered {
    /// The folder it works in.
    pub folder: PathBuf,
    /// The program its instance starts.
    pub program: PathBuf,
}

/// The bots the node has registered now, by the instance of each.
#[derive(Clone, Debug, Default)]
pub(crate) struct Bots {
    known: Arc<RwLock<HashMap<String, Registered>>>,
    /// Held by whoever changes an instance, so that none brings back what another took away.
    pub changes: Arc<tokio::sync::Mutex<()>>,
}

impl Bots {
    pub fn put(&self, instance: &str, bot: Registered) {
        let mut known = self.known.write().unwrap_or_else(PoisonError::into_inner);
        known.insert(instance.to_owned(), bot);
    }

    pub fn take(&self, instance: &str) {
        let mut known = self.known.write().unwrap_or_else(PoisonError::into_inner);
        known.remove(instance);
    }

    pub fn get(&self, instance: &str) -> Option<Registered> {
        let known = self.known.read().unwrap_or_else(PoisonError::into_inner);
        known.get(instance).cloned()
    }

    fn folder(&self, instance: &str) -> Option<PathBuf> {
        self.get(instance).map(|bot| bot.folder)
    }

    fn works_in(&self, folder: &Path) -> bool {
        let known = self.known.read().unwrap_or_else(PoisonError::into_inner);
        known.values().any(|bot| bot.folder == folder)
    }
}

// ---------- the gate ----------

/// The gate while the node runs. Its socket and all who came through go with it.
pub(crate) struct Gate {
    entry: Entry,
    accepting: JoinHandle<()>,
}

impl Drop for Gate {
    fn drop(&mut self) {
        self.accepting.abort();
        self.entry.remove();
    }
}

/// What every connection has.
struct Behind {
    endpoint: Endpoint,
    session: SessionToken,
    bots: Bots,
    said: Mutex<HashMap<Refused, Instant>>,
    /// The threads in which a command that looks first is under way or in doubt, for every caller.
    turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<InDoubt>>>>,
}

/// The id of the last command that looked at a thread, while T3 Code has not answered it.
type InDoubt = Option<String>;

impl Gate {
    /// Opens the gate of the node whose own folder is `run`. Another node that has it is an error.
    pub fn open(
        run: &Path,
        endpoint: Endpoint,
        session: SessionToken,
        bots: Bots,
    ) -> std::result::Result<Self, SocketError> {
        let bound = private_socket::bind(&run.join(FOLDER), SOCKET)?;
        let behind = Behind {
            endpoint,
            session,
            bots,
            said: Mutex::default(),
            turns: Mutex::default(),
        };
        Ok(Self {
            entry: bound.entry,
            accepting: tokio::spawn(accept(bound.listener, Arc::new(behind))),
        })
    }
}

/// Hears the callers of this process's user alone.
async fn accept(listener: UnixListener, behind: Arc<Behind>) {
    let me = rustix::process::geteuid().as_raw();
    let room = Arc::new(Semaphore::new(CONNECTIONS_MAX));
    // With this they all end.
    let mut open = JoinSet::new();
    loop {
        while open.try_join_next().is_some() {}
        let Ok((stream, _)) = listener.accept().await else {
            // Out of descriptors, most likely. It passes, and the loop must not spin on it.
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        if !stream.peer_cred().is_ok_and(|peer| peer.uid() == me) {
            continue;
        }
        let Ok(turn) = room.clone().try_acquire_owned() else {
            behind.say(Refused::Caller);
            continue;
        };
        let behind = behind.clone();
        open.spawn(async move {
            let _turn = turn;
            serve(stream, behind).await;
        });
    }
}

fn frames() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(HEARD_MAX))
        .max_frame_size(Some(HEARD_MAX))
}

/// A frame of the caller's. One of another shape ends its connection.
#[derive(Deserialize)]
#[serde(tag = "_tag")]
enum Heard {
    Request {
        id: String,
        tag: String,
        payload: Value,
    },
    #[serde(rename_all = "camelCase")]
    Ack { request_id: String },
    #[serde(rename_all = "camelCase")]
    Interrupt { request_id: String },
}

/// A call that has no answer yet. A stream waits for a caller that took what it has.
struct Waits {
    task: AbortHandle,
    acks: mpsc::Sender<()>,
}

async fn serve(stream: UnixStream, behind: Arc<Behind>) {
    let accepted = tokio_tungstenite::accept_async_with_config(stream, Some(frames()));
    let Ok(Ok(mut socket)) = timeout(OPENS_WITHIN, accepted).await else {
        return;
    };
    let connecting = timeout(
        OPENS_WITHIN,
        T3Client::connect(&behind.endpoint, &behind.session),
    );
    let client = match connecting.await {
        Ok(Ok(client)) => client,
        failed => {
            let session = matches!(failed, Ok(Err(T3Error::Auth { .. })));
            let why = NoEngine { session };
            let defect = json!({ "_tag": "Defect", "defect": why });
            let _ = socket.send(Message::text(defect.to_string())).await;
            let _ = socket.close(None).await;
            return;
        }
    };
    let (mut sink, mut source) = socket.split();
    let (tell, mut told) = mpsc::channel::<Told>(16);
    let mut calls: HashMap<String, Waits> = HashMap::new();
    let mut tasks = JoinSet::new();
    let transport = client.connection.transport.clone();
    loop {
        tokio::select! {
            // T3 Code went, and so does the caller, who makes another connection.
            () = transport.closed() => break,
            told = told.recv() => {
                let frame = match told {
                    Some(Told::Part(frame)) => frame,
                    Some(Told::End(id, exit)) => {
                        if calls.remove(&id).is_none() {
                            continue;
                        }
                        json!({ "_tag": "Exit", "requestId": id, "exit": exit })
                    }
                    Some(Told::Gone) | None => break,
                };
                if sink.send(Message::text(frame.to_string())).await.is_err() {
                    break;
                }
            }
            heard = source.next() => {
                let frame = match heard {
                    Some(Ok(Message::Text(text))) => serde_json::from_str::<Heard>(&text),
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    _ => break,
                };
                match frame {
                    Ok(Heard::Request { id, tag, payload }) => {
                        if calls.len() == CALLS_MAX || id.len() > 32 || calls.contains_key(&id) {
                            break;
                        }
                        let (acks, acked) = mpsc::channel(1);
                        let call = Call {
                            id: id.clone(),
                            client: client.clone(),
                            behind: behind.clone(),
                            tell: tell.clone(),
                        };
                        let task = tasks.spawn(call.run(tag, payload, acked));
                        calls.insert(id, Waits { task, acks });
                    }
                    Ok(Heard::Ack { request_id }) => {
                        if let Some(call) = calls.get(&request_id) {
                            // One that is there already says the same.
                            let _ = call.acks.try_send(());
                        }
                    }
                    Ok(Heard::Interrupt { request_id }) => {
                        if let Some(call) = calls.remove(&request_id) {
                            // It interrupts what it asked of T3 Code as it goes.
                            call.task.abort();
                            let exit = failure(json!([{ "_tag": "Interrupt" }]));
                            let frame =
                                json!({ "_tag": "Exit", "requestId": request_id, "exit": exit });
                            if sink.send(Message::text(frame.to_string())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
        }
        while tasks.try_join_next().is_some() {}
    }
    let _ = timeout(OPENS_WITHIN, sink.close()).await;
}

/// What a call has for its caller.
enum Told {
    Part(Value),
    End(String, Value),
    /// T3 Code went, or said what cannot be read.
    Gone,
}

fn success(value: &Value) -> Value {
    json!({ "_tag": "Success", "value": value })
}

fn failure(cause: Value) -> Value {
    json!({ "_tag": "Failure", "cause": cause })
}

/// One call of the caller's.
struct Call {
    id: String,
    client: T3Client,
    behind: Arc<Behind>,
    tell: mpsc::Sender<Told>,
}

impl Call {
    async fn run(self, tag: String, payload: Value, acked: mpsc::Receiver<()>) {
        let told = match list::judge(&tag, payload, &self.behind.bots) {
            Ok(Passed::Follow { tag, payload }) => self.follow(tag, payload, acked).await,
            Ok(passed) => self.once(passed).await,
            Err(refused) => Err(Not::Passed(refused)),
        };
        let told = match told {
            Ok(value) => Told::End(self.id, success(&value)),
            Err(Not::Passed(refused)) => {
                self.behind.say(refused);
                let error = json!({ "_tag": REFUSED });
                Told::End(
                    self.id,
                    failure(json!([{ "_tag": "Fail", "error": error }])),
                )
            }
            Err(Not::Done(CallError::Failure(cause))) => Told::End(self.id, failure(cause)),
            Err(Not::Answered) => {
                let error = json!({ "_tag": NO_ANSWER });
                Told::End(
                    self.id,
                    failure(json!([{ "_tag": "Fail", "error": error }])),
                )
            }
            Err(Not::Done(_)) => Told::Gone,
        };
        let _ = self.tell.send(told).await;
    }

    async fn once(&self, passed: Passed) -> std::result::Result<Value, Not> {
        let bots = &self.behind.bots;
        match passed {
            Passed::Environment => {
                let now = self.client.environment().await?;
                Ok(json!({
                    "environmentId": now.environment_id,
                    "serverVersion": now.server_version,
                    "orchestrationProtocolVersion": now.orchestration_protocol_version,
                }))
            }
            Passed::Instances => {
                let held = self.client.call(GetSettings {}).await?.provider_instances;
                let own = held
                    .iter()
                    .filter(|(id, _)| bots.get(id.as_str()).is_some());
                let shown = |instance: &Value| {
                    json!({
                        "driver": instance["driver"],
                        "enabled": instance["enabled"],
                        "displayName": instance["displayName"],
                        "config": { "binaryPath": instance["config"]["binaryPath"] },
                    })
                };
                let own: HashMap<_, _> = own.map(|(id, i)| (id.as_str(), shown(i))).collect();
                Ok(json!({ "providerInstances": own }))
            }
            Passed::Projects => {
                let mut all = self.projects().await?;
                all.retain(|project| bots.works_in(&project.workspace_root));
                Ok(json!({ "projects": all }))
            }
            Passed::Name { instance, name } => {
                name_instance(&self.client, bots, &instance, &name).await?;
                Ok(Value::Null)
            }
            Passed::Once {
                tag,
                payload,
                first,
            } => {
                let mut turn = None;
                if let Some(thread) = first.thread() {
                    let mut in_doubt = self.behind.turn_in(thread).await;
                    self.settle(thread, &mut in_doubt).await?;
                    turn = Some(in_doubt);
                }
                self.holds(first).await?;
                if let Some(in_doubt) = &mut turn {
                    **in_doubt = payload["commandId"].as_str().map(str::to_owned);
                }
                let transport = self.client.connection.transport.clone();
                let (mut tell, told) = oneshot::channel();
                // By itself, so that it goes on to T3 Code's answer when the caller leaves. T3 Code may do
                // what it was asked all the same, and the next to look must see it done.
                tokio::spawn(async move {
                    let mut asked = pin!(transport.unary(tag, payload, Slot::untracked()));
                    let answer = match timeout(TURN_MAX, &mut asked).await {
                        Ok(answer) => {
                            if let (Some(in_doubt), Ok(_) | Err(CallError::Failure(_))) =
                                (&mut turn, &answer)
                            {
                                **in_doubt = None;
                            }
                            answer
                        }
                        Err(_) => {
                            drop(turn);
                            tokio::select! {
                                answer = &mut asked => answer,
                                () = tell.closed() => return,
                            }
                        }
                    };
                    let _ = tell.send(answer);
                });
                let answer = told.await.unwrap_or(Err(CallError::Disconnected));
                answer.map_err(Not::Done)
            }
            Passed::Follow { .. } => unreachable!("a stream is followed"),
        }
    }

    /// Has T3 Code say what became of the command in doubt in this thread, and leaves it undone when it was not
    /// done yet. T3 Code does one command under an id, and keeps for ever what it answered. So the id goes once
    /// more, on a command that can do nothing: to take back a turn that is none. Either T3 Code did the first
    /// and says so, or it refuses this one and with it the first, whenever that comes.
    async fn settle(&self, thread: &str, in_doubt: &mut InDoubt) -> std::result::Result<(), Not> {
        let Some(id) = in_doubt.as_deref() else {
            return Ok(());
        };
        let transport = &self.client.connection.transport;
        // The first refusal may be of T3 Code's own trouble and leave no trace. The second tells.
        for _ in 0..2 {
            let void = list::void(id, thread);
            let asked = transport.unary(list::COMMAND, void, Slot::untracked());
            match timeout(TURN_MAX, asked).await {
                Ok(Err(CallError::Failure(cause))) if !refused_before(&cause[0]["error"]) => {}
                Ok(Ok(_) | Err(CallError::Failure(_))) => {
                    *in_doubt = None;
                    return Ok(());
                }
                Ok(Err(gone)) => return Err(Not::Done(gone)),
                Err(_) => break,
            }
        }
        Err(Not::Answered)
    }

    /// Sees that what must be so before the command goes is so.
    async fn holds(&self, first: First) -> std::result::Result<(), Not> {
        let (is_so, else_) = match first {
            First::Nothing => return Ok(()),
            First::ProjectIsOf { project, folder } => {
                let mut all = self.projects().await?.into_iter();
                let is_so = all.any(|p| p.id.as_str() == project && p.workspace_root == folder);
                (is_so, Refused::Place)
            }
            First::IsOver { thread } => {
                let work = self.work(thread).await?;
                let is_over = work.runs.iter().all(|run| run.status.ended());
                (is_over, Refused::AtWork)
            }
            First::SessionIsOf { session, thread } => {
                let work = self.work(thread).await?;
                let mut open = work.provider_sessions.iter();
                let is_so = open.any(|open| open.id.as_str() == session);
                (is_so, Refused::Place)
            }
            First::IsABots { thread, of } => {
                let fields = ["runs", "providerSessions", "runtimeRequests"];
                let read = json!({ "threadId": thread, "fields": fields });
                let transport = &self.client.connection.transport;
                let now = transport.unary(list::READ, read, Slot::untracked()).await;
                let is_so = match now {
                    Ok(now) => list::is_a_bots(&now, &of, &self.behind.bots),
                    Err(CallError::Failure(_)) => false,
                    Err(gone) => return Err(Not::Done(gone)),
                };
                (is_so, Refused::Elsewhere)
            }
        };
        match is_so {
            true => Ok(()),
            false => Err(Not::Passed(else_)),
        }
    }

    async fn work(&self, thread: String) -> Result<ThreadWork> {
        let asked = GetThreadWork::new(ThreadId::new(thread));
        self.client.call(asked).await
    }

    async fn projects(&self) -> Result<Vec<ListedProject>> {
        projects(&self.behind.endpoint, &self.behind.session).await
    }

    /// Hands on each part of the stream once the one before it was taken. What comes meanwhile is asked for
    /// already, and goes together in the next, as T3 Code itself does it: a caller that hears of one change
    /// and only later of the next would act on how things were.
    async fn follow(
        &self,
        tag: &'static str,
        payload: Value,
        mut acked: mpsc::Receiver<()>,
    ) -> std::result::Result<Value, Not> {
        let mut stream = self.client.connection.transport.stream(tag, payload, None);
        let (mut held, mut taken, mut end) = (Vec::new(), true, None);
        loop {
            if taken && !held.is_empty() {
                let values = std::mem::take(&mut held);
                let part = json!({ "_tag": "Chunk", "requestId": self.id, "values": values });
                if self.tell.send(Told::Part(part)).await.is_err() {
                    return Err(Not::Done(CallError::Disconnected));
                }
                taken = false;
            }
            if let Some(end) = end.take_if(|_| taken && held.is_empty()) {
                return end;
            }
            tokio::select! {
                values = stream.next_chunk(), if end.is_none() && held.len() < HELD_MAX => match values {
                    Some(Ok(values)) => held.extend(values),
                    Some(Err(error)) => end = Some(Err(Not::Done(error))),
                    None => end = Some(Ok(Value::Null)),
                },
                ack = acked.recv(), if !taken => match ack {
                    Some(()) => taken = true,
                    None => return Err(Not::Done(CallError::Disconnected)),
                },
            }
        }
    }
}

/// Why a call has no value.
enum Not {
    Passed(Refused),
    /// T3 Code's own failure, of a call that goes there as it was asked.
    Done(CallError),
    /// What the gate itself asked of T3 Code failed. Why can hold what is not the caller's to know.
    Answered,
}

impl From<T3Error> for Not {
    fn from(error: T3Error) -> Self {
        match error {
            // The caller makes another connection, and hears then that the session is not taken.
            T3Error::Auth { .. } => Self::Done(CallError::Disconnected),
            _ => Self::Answered,
        }
    }
}

impl Behind {
    /// Waits for the commands before it in this thread. Those that only stop do not come here: they wait for
    /// nothing, and make nothing begin that a look had not counted.
    async fn turn_in(&self, thread: &str) -> OwnedMutexGuard<InDoubt> {
        let turn = {
            let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
            turns.retain(|_, turn| {
                Arc::strong_count(turn) > 1 || turn.try_lock().is_ok_and(|doubt| doubt.is_some())
            });
            turns.entry(thread.to_owned()).or_default().clone()
        };
        turn.lock_owned().await
    }

    fn say(&self, refused: Refused) {
        let now = Instant::now();
        let mut said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        let last = said.get(&refused);
        if last.is_none_or(|last| now.duration_since(*last) >= SAID_ONCE_IN) {
            said.insert(refused, now);
            eprintln!("foldbots-node: the gate to the engine refused {refused}");
        }
    }
}

// ---------- the other side ----------

/// The error of a call that did not pass.
const REFUSED: &str = "FoldbotsGateRefused";

/// The error of a call that T3 Code did not do for the gate.
const NO_ANSWER: &str = "FoldbotsGateNoAnswer";

/// Why there is nothing behind the gate, told in place of all else.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct NoEngine {
    /// T3 Code does not take the node's session.
    session: bool,
}

/// Whether the gate, and not T3 Code, refused the call.
pub(crate) fn refused(cause: &Value) -> bool {
    cause[0]["error"]["_tag"] == REFUSED
}

/// Whether T3 Code did not do for the gate what the call needs.
pub(crate) fn no_answer(cause: &Value) -> bool {
    cause[0]["error"]["_tag"] == NO_ANSWER
}

/// Whether T3 Code took no session of the node's, by what a connection ended with.
pub(crate) fn no_session(defect: &Value) -> bool {
    NoEngine::deserialize(defect).is_ok_and(|why| why.session)
}

/// Whether nothing is behind the gate now.
pub(crate) fn no_engine(defect: &Value) -> bool {
    NoEngine::deserialize(defect).is_ok()
}

/// A connection to the gate at `socket`. `within` is how long it, and then each call, may take.
pub(crate) async fn connect(socket: &Path, within: Duration) -> Result<Connection> {
    let failed = |detail: String| T3Error::Connection {
        context: "the node service's gate",
        detail,
    };
    let opening = async {
        let stream = UnixStream::connect(socket)
            .await
            .map_err(|e| failed(e.kind().to_string()))?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(TOLD_MAX))
            .max_frame_size(Some(TOLD_MAX));
        let opened: std::result::Result<(WebSocketStream<_>, _), _> =
            tokio_tungstenite::client_async_with_config("ws://gate/", stream, Some(config)).await;
        opened.map_err(|_| failed("it does not open".into()))
    };
    let (socket, _) = timeout(within, opening)
        .await
        .map_err(|_| failed("it does not answer".into()))??;
    Ok(Connection::new(Transport::spawn(socket), within))
}

/// T3 Code's version, through the gate.
#[derive(Debug, Serialize)]
pub(crate) struct AskEnvironment {}

impl Rpc for AskEnvironment {
    const TAG: &'static str = list::ENVIRONMENT;
    type Response = EnvironmentDescriptor;
}

/// The projects of the bots' folders, through the gate.
#[derive(Debug, Serialize)]
pub(crate) struct AskProjects {}

#[derive(Debug, Deserialize)]
pub(crate) struct Projects {
    pub projects: Vec<ListedProject>,
}

impl Rpc for AskProjects {
    const TAG: &'static str = list::PROJECTS;
    type Response = Projects;
}

/// Has the instance of a bot show under the bot's name in T3 Code ([`crate::engine::shown_as`]).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NameInstance {
    pub instance_id: crate::ids::ProviderInstanceId,
    pub name: String,
}

impl Rpc for NameInstance {
    const TAG: &'static str = list::NAME;
    type Response = ();
}
