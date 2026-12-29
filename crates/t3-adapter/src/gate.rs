//! The node's gate to T3 Code: the one way there for the central service, which is given no session of T3
//! Code's. The central service faces the network, and T3 Code's session may read all that the owner has in
//! it and act there. So the node service alone holds one, and lets through what is on a closed
//! list ([`list`]). All else is refused, and the node's log tells its kind.
//!
//! # What it holds against
//!
//! **It holds against a central service that is made to send wrong requests, and not against code that runs in it.**
//! The central service is a program of the owner's own user, and nothing confines it. Whoever gets it to run code of
//! theirs reads the file of the node's session, as any program of that user can, and is at T3 Code without the gate.
//! What stops that is a central service that cannot read the file, which is a work of its own and is not done. The
//! smallest shape seen for it: the program starts in bubblewrap, with its own files, its store, the node's file and
//! the folder of this socket in its view, and no home, no other process and no `/run/user`. That last matters: at the
//! user's systemd or D-Bus it could have a program started outside.
//!
//! # How it works
//!
//! - **Where it is.** A Unix socket of this user's alone (mode `0600`, in a folder of mode `0700`) at
//!   `<run>/.gate/t3.sock`, where `run` is the node's own folder: no bot's jail shows it, and no bot has a
//!   name that begins with a dot. A caller of another user is not heard.
//! - **What it speaks.** T3 Code's own frames over a WebSocket, so the connector speaks to it as it would
//!   to T3 Code. The three calls that T3 Code answers over HTTP, or that no caller may make whole, and the one
//!   that the gate answers by itself, have names of the gate's own, `foldbots.…`.
//! - **What passes** is written anew from what was understood of it.
//! - **What T3 Code answers** goes back whole for a thread of a bot. Of the settings only the bots' own
//!   instances go back, and of the projects only those of the bots' folders: no title, no project, no
//!   thread and no provider of the owner's own. When one of those fails, or T3 Code gives no answer, the
//!   caller is told so and nothing of why.
//! - **A picture that a bot shows** is read here, since the central service faces the network ([`file`]). It names a
//!   message and a path, and gets nothing that the bot does not show in that message, by the text as T3 Code has it.
//!   What the bot may show is asked of the bot's own place: with a wall, its folder alone. What goes out is a picture by its
//!   bytes, and nothing else.
//! - **A picture of the owner's** comes in the message itself, as bytes, and never as the id of something that T3 Code
//!   has: whoever could name one could show a bot what is the owner's own. The gate judges each by its bytes, hands it to T3
//!   Code under a name that it makes, and looks once more at whose thread and instance it is before the message goes.
//!   It asks nothing else of T3 Code's attachments. What was handed over for a message that then did not go is T3 Code's to clear.
//! - **A bot's thread can be on an instance of the owner's own**, when someone picks one there. What asks
//!   there then has the owner's power, so nothing of it is answered, no mode is set and nothing goes on
//!   ([`list::is_a_bots`]). It still stops. The same holds for a bot's instance that is not as the
//!   node made it, since someone changed it ([`Call::as_registered`]), on whatever thread: every command that names an
//!   instance is asked that too.
//! - **What is looked at is still so when the command gets there**, as far as the gate's callers go: one that
//!   looks at a thread first waits until T3 Code answered the one before it there ([`Behind::turn_in`]). One
//!   without an answer within [`TURN_MAX`] is made void before the next looks ([`Call::settle`]), so it does
//!   nothing after that, however late T3 Code comes to it.
//!   Whoever is at T3 Code itself, as the owner is, takes no turn here. Between the look and the command they
//!   can still change the thread.
//! - **Each connection has its own to T3 Code**, made with the node's session as it comes and gone with
//!   it, so either side may stop and start again.
//! - **What the callers may take up of the node** has an end, and a stop passes also then ([`room`]).
//!
//! A bot is known here from when the node registered it until it withdraws it ([`Bots`]). The threads of
//! one that is paused or gone still stop, and still read: a thread's id says that it is a bot's.
//!
//! # What it does not keep
//!
//! - **That a bot asks first.** The central service speaks for the owner. It sets the mode and gives the answers, so
//!   one in other hands lets a bot act without asking, and says yes. The bot's jail holds all the same.
//! - **What is in a thread when the owner puts it on an instance of their own.** The words that were left there and
//!   the mode, `full-access` too, go along: the owner's instance starts with both.
//! - **What a bot's instance is once the command went.** Whoever is at T3 Code can change its program or what that runs
//!   with after the gate's look. T3 Code starts a turn with what the instance is when the turn begins, and a turn that
//!   waits behind another begins only after that one.
//! - **Two nodes at one T3 Code apart.** What marks a thread as a bot's is how its id begins, `foldbots-`, and that
//!   is the same for every node. The gate of one reads and stops the threads of the other's bots, and moves
//!   one to a bot of its own when it is asked to.
//!
//! # With no wall
//!
//! In a node whose file says `"wall": "none"` a bot is the owner's own user. It can read this node's files, the
//! session of T3 Code among them, and it can call this socket. **So the gate keeps nothing from a bot there**, and
//! what is said above of jails does not hold. Nor does it keep the session from the central service: that one is
//! given none, but whoever speaks for it can write to a bot, as the owner does, and have the bot read the session or
//! do what it can. What the central service asks for itself is still held to the list. That is no wall. **So any
//! picture that the owner's user can read comes to the owner's devices once such a bot shows it**, and whoever speaks for
//! the central service can have a bot show one.

mod file;
mod list;
mod room;

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use client_contract::bounds::{ATTACHMENTS_MAX, UPLOAD_BYTES_MAX};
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
use crate::engine::{as_made, name_instance};
use crate::error::Result;
use crate::ids::{ProviderInstanceId, ThreadId};
use crate::model::{Attachment, EnvironmentDescriptor, ListedProject};
use crate::requests::refused_before;
use crate::rpc::{GetSettings, GetThreadWork, Rpc};
use crate::secret::SessionToken;
use crate::transport::{CallError, Transport};
use crate::turn::ThreadWork;
use crate::{Endpoint, T3Client, T3Error};
use broker::{Slot, Workplace};
use list::{First, Passed, Refused};
use room::{Room, Taken, length, weight};

/// The folder of the gate's socket in the node's own, and the socket's name there.
const FOLDER: &str = ".gate";
const SOCKET: &str = "t3.sock";

/// The most callers at once. The central service has one connection, and two while it makes another.
const CONNECTIONS_MAX: usize = 8;

/// The most calls one caller may wait for at once, its streams among them.
const CALLS_MAX: usize = 512;

/// With this many changes of one stream held for a caller that takes none, no more is asked for.
const HELD_MAX: usize = 256;

/// The longest message heard: a message of the owner's at T3 Code's own limit fits, however it is spelled, with as many of
/// the largest pictures as one may carry.
const HEARD_MAX: usize = (2 << 20) + PICTURES_MAX;

/// Those pictures, in base64.
const PICTURES_MAX: usize = ATTACHMENTS_MAX * UPLOAD_BYTES_MAX.div_ceil(3) * 4;

/// The longest message told: a whole thread comes as one.
const TOLD_MAX: usize = 256 << 20;

/// How long a caller may take to open its WebSocket, and T3 Code to take the connection behind it.
const OPENS_WITHIN: Duration = Duration::from_secs(10);

/// How long a caller may leave one frame untaken. What waits for it takes up room that is the others' too.
const TAKES_WITHIN: Duration = Duration::from_secs(30);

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
    /// Where it works, and what it can read there.
    pub place: Workplace,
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
        self.get(instance).map(|bot| bot.place.folder)
    }

    fn works_in(&self, folder: &Path) -> bool {
        let known = self.known.read().unwrap_or_else(PoisonError::into_inner);
        known.values().any(|bot| bot.place.folder == folder)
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
    room: Room,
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
            room: Room::default(),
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
        let Ok(place) = room.clone().try_acquire_owned() else {
            behind.say(Refused::Caller);
            continue;
        };
        let behind = behind.clone();
        open.spawn(serve(stream, behind, Arc::new(place)));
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

/// A frame for the caller, with the room it takes up until it went.
struct Frame {
    text: String,
    _taken: Option<Taken>,
}

impl Frame {
    /// One of a few words.
    fn short(value: &Value) -> Self {
        Self {
            text: value.to_string(),
            _taken: None,
        }
    }
}

/// `place` is this caller's among [`CONNECTIONS_MAX`].
async fn serve(stream: UnixStream, behind: Arc<Behind>, place: Arc<Taken>) {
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
    let (write, mut writes) = mpsc::channel::<Frame>(1);
    // Beside the reading: a caller that writes something long takes nothing meanwhile, and would wait for ever for
    // a gate that does the same.
    let mut writing = pin!(async move {
        while let Some(Frame { text, _taken }) = writes.recv().await {
            let sent = timeout(TAKES_WITHIN, sink.send(Message::text(text))).await;
            if !matches!(sent, Ok(Ok(()))) {
                return;
            }
        }
        let _ = timeout(OPENS_WITHIN, sink.close()).await;
    });
    let (tell, mut told) = mpsc::channel::<Told>(16);
    let mut next: VecDeque<Frame> = VecDeque::new();
    let mut calls: HashMap<String, Waits> = HashMap::new();
    let mut tasks = JoinSet::new();
    let transport = client.connection.transport.clone();
    loop {
        tokio::select! {
            // T3 Code went, and so does the caller, who makes another connection.
            () = transport.closed() => break,
            // The caller went, or takes nothing.
            () = &mut writing => return,
            Ok(free) = write.reserve(), if !next.is_empty() => {
                if let Some(frame) = next.pop_front() {
                    free.send(frame);
                }
            }
            told = told.recv(), if next.is_empty() => match told {
                Some(Told::Part(frame)) => next.push_back(frame),
                Some(Told::End(id, frame)) => {
                    if calls.remove(&id).is_some() {
                        next.push_back(frame);
                    }
                }
                Some(Told::Gone) | None => break,
            },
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
                            place: place.clone(),
                        };
                        // Here, so that of all that is asked only what passed waits for its task.
                        let passed = behind.judge(&tag, payload);
                        let task = tasks.spawn(call.run(passed, acked));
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
                            // One that takes none of these could ask for them without an end.
                            if next.len() == CALLS_MAX {
                                break;
                            }
                            let exit = failure(json!([{ "_tag": "Interrupt" }]));
                            next.push_back(Frame::short(&ends(&request_id, &exit)));
                        }
                    }
                    Err(_) => break,
                }
            }
        }
        while tasks.try_join_next().is_some() {}
    }
    drop(write);
    let _ = timeout(OPENS_WITHIN, writing).await;
}

/// What a call has for its caller.
enum Told {
    Part(Frame),
    /// The end of the call with this id.
    End(String, Frame),
    /// T3 Code went, or said what cannot be read.
    Gone,
}

fn success(value: Value) -> Value {
    json!({ "_tag": "Success", "value": value })
}

fn failure(cause: Value) -> Value {
    json!({ "_tag": "Failure", "cause": cause })
}

fn ends(id: &str, exit: &Value) -> Value {
    json!({ "_tag": "Exit", "requestId": id, "exit": exit })
}

/// One call of the caller's.
struct Call {
    id: String,
    client: T3Client,
    behind: Arc<Behind>,
    tell: mpsc::Sender<Told>,
    /// Its caller's, which stays taken as long as this has something of the connection to T3 Code.
    place: Arc<Taken>,
}

impl Call {
    async fn run(self, passed: std::result::Result<Heeded, Not>, acked: mpsc::Receiver<()>) {
        let told = match passed {
            Ok(Heeded {
                passed: Passed::Follow { tag, payload },
                taken,
            }) => {
                drop(taken);
                self.follow(tag, payload, acked).await.map(|()| Answer {
                    value: Value::Null,
                    read: None,
                })
            }
            Ok(heeded) => self.once(heeded).await,
            Err(not) => Err(not),
        };
        let no = |tag: &str| failure(json!([{ "_tag": "Fail", "error": { "_tag": tag } }]));
        let exit = match told {
            Ok(Answer { value, read }) => {
                let end = ends(&self.id, &success(value));
                // What was read is let go only once there is room for it here.
                let frame = self.behind.has_room_for(&end).await;
                drop((end, read));
                let _ = self.tell.send(Told::End(self.id, frame)).await;
                return;
            }
            Err(Not::Passed(refused)) => {
                self.behind.say(refused);
                no(match refused {
                    Refused::Room => NO_ANSWER,
                    _ => REFUSED,
                })
            }
            Err(Not::Done(CallError::Failure(cause))) => failure(cause),
            Err(Not::Answered) => no(NO_ANSWER),
            Err(Not::Done(_)) => {
                let _ = self.tell.send(Told::Gone).await;
                return;
            }
        };
        let frame = Frame::short(&ends(&self.id, &exit));
        let _ = self.tell.send(Told::End(self.id, frame)).await;
    }

    async fn once(&self, heeded: Heeded) -> std::result::Result<Answer, Not> {
        let Heeded { passed, taken } = heeded;
        let (bots, room) = (&self.behind.bots, &self.behind.room);
        let short = |value| Answer { value, read: None };
        match passed {
            Passed::Environment => {
                let client = self.client.clone();
                let asked = async move { client.environment().await };
                let (now, _apart) = self.kept(room.apart().await, asked).await?;
                let now = now?;
                Ok(short(json!({
                    "environmentId": now.environment_id,
                    "serverVersion": now.server_version,
                    "orchestrationProtocolVersion": now.orchestration_protocol_version,
                })))
            }
            Passed::Instances => {
                let held = self.instances().await?;
                let own = held
                    .iter()
                    .filter_map(|(id, held)| Some((id, held, bots.get(id.as_str())?)));
                // One that is not as the node made it is shown with no program, which the connector takes for not
                // the bot's own.
                let shown = |instance: &Value, bot: &Registered| {
                    let program = as_made(instance, &bot.program).then_some(&bot.program);
                    json!({
                        "driver": instance["driver"],
                        "enabled": instance["enabled"],
                        "displayName": instance["displayName"],
                        "config": { "binaryPath": program },
                    })
                };
                let own: HashMap<_, _> = own
                    .map(|(id, held, bot)| (id.as_str(), shown(held, &bot)))
                    .collect();
                Ok(short(json!({ "providerInstances": own })))
            }
            Passed::Projects => {
                let mut all = self.projects().await?;
                all.retain(|project| bots.works_in(&project.workspace_root));
                Ok(short(json!({ "projects": all })))
            }
            Passed::Name { instance, name } => {
                let (client, bots) = (self.client.clone(), bots.clone());
                let named = async move { name_instance(&client, &bots, &instance, &name).await };
                self.kept(room.reads().await, named).await?.0?;
                Ok(short(Value::Null))
            }
            Passed::File {
                thread,
                message,
                path,
            } => self.file(thread, message, path).await,
            Passed::Once {
                tag,
                mut payload,
                first,
                names,
            } => {
                let mut turn = None;
                if let Some(thread) = first.thread() {
                    turn = Some(self.behind.turn_in(thread).await);
                }
                // Before the look, so that nothing is waited for between that and the command.
                let mut going = match tag {
                    list::READ => Vec::new(),
                    _ if list::only_stops(&payload) => {
                        let thread = payload["threadId"].as_str().unwrap_or_default();
                        room.stops(thread).await
                    }
                    _ => room.commands().await,
                };
                if let (Some(thread), Some(in_doubt)) = (first.thread(), &mut turn) {
                    going = self.settle(thread, in_doubt, going).await?;
                }
                // Upload before the final instance check so that no network wait
                // separates that check from dispatch. The gate alone gets the ids.
                if payload["type"] == "message.dispatch"
                    && payload["attachments"]
                        .as_array()
                        .is_some_and(|a| !a.is_empty())
                {
                    self.holds(first.clone(), names.clone()).await?;
                    let hands = self.hands(&payload["attachments"]);
                    let handed = room.sends(hands).await.ok_or(Not::Answered)??;
                    payload["attachments"] = json!(handed);
                }
                self.holds(first, names).await?;
                let read = match tag {
                    list::READ => Some(room.reads().await),
                    _ => None,
                };
                if let Some(in_doubt) = &mut turn {
                    **in_doubt = payload["commandId"].as_str().map(str::to_owned);
                }
                let transport = self.client.connection.transport.clone();
                let place = self.place.clone();
                let (mut tell, told) = oneshot::channel();
                // By itself, so that it goes on to T3 Code's answer when the caller leaves. T3 Code may do
                // what it was asked all the same, and the next to look must see it done.
                tokio::spawn(async move {
                    // What it was asked with and the connection it goes by are there as long as this is.
                    let _until_it_is_over = (taken, place, going);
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
                    // With what was read goes its place.
                    let _ = tell.send(answer.map(|value| Answer { value, read }));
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
    ///
    /// `going` is the place of the command that this is done for, which comes back.
    async fn settle(
        &self,
        thread: &str,
        in_doubt: &mut InDoubt,
        mut going: Vec<Taken>,
    ) -> std::result::Result<Vec<Taken>, Not> {
        let Some(id) = in_doubt.as_deref() else {
            return Ok(going);
        };
        // The first refusal may be of T3 Code's own trouble and leave no trace. The second tells.
        for _ in 0..2 {
            let void = list::void(id, thread);
            let transport = self.client.connection.transport.clone();
            let asked = async move {
                transport
                    .unary(list::COMMAND, void, Slot::untracked())
                    .await
            };
            let Ok(told) = timeout(TURN_MAX, self.kept(going, asked)).await else {
                break;
            };
            let (told, back) = told?;
            going = back;
            match told {
                Err(CallError::Failure(cause)) if !refused_before(&cause[0]["error"]) => {}
                Ok(_) | Err(CallError::Failure(_)) => {
                    *in_doubt = None;
                    return Ok(going);
                }
                Err(gone) => return Err(Not::Done(gone)),
            }
        }
        Err(Not::Answered)
    }

    /// Sees that what must be so before the command goes is so.
    async fn holds(&self, first: First, names: Option<String>) -> std::result::Result<(), Not> {
        let mut bots = Bots::default();
        if names.is_some() || matches!(first, First::IsABots { .. }) {
            bots = self.as_registered().await?;
        }
        if names.is_some_and(|named| bots.get(&named).is_none()) {
            return Err(Not::Passed(Refused::Changed));
        }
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
                let transport = self.client.connection.transport.clone();
                let asked =
                    async move { transport.unary(list::READ, read, Slot::untracked()).await };
                let reads = self.behind.room.reads().await;
                let (now, _read) = self.kept(reads, asked).await?;
                let is_so = match now {
                    Ok(now) => list::is_a_bots(&now, &of, &bots),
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

    /// The bots whose instance is still as the node made it. Someone at T3 Code can have put another program there,
    /// or changed what the program runs with, and no jail confines that.
    async fn as_registered(&self) -> std::result::Result<Bots, Not> {
        let bots = Bots::default();
        for (id, instance) in &self.instances().await? {
            let known = self.behind.bots.get(id.as_str());
            if let Some(bot) = known.filter(|bot| as_made(instance, &bot.program)) {
                bots.put(id.as_str(), bot);
            }
        }
        Ok(bots)
    }

    /// Hands these pictures of the owner's to T3 Code, in their order, under names made here.
    async fn hands(&self, pictures: &Value) -> std::result::Result<Vec<Attachment>, Not> {
        let mut handed = Vec::new();
        for (i, encoded) in pictures.as_array().into_iter().flatten().enumerate() {
            let encoded = encoded.as_str().unwrap_or_default();
            let (bytes, picture) = list::picture(encoded).map_err(Not::Passed)?;
            let mime = picture.media_type.as_str();
            let name = format!("picture-{}.{}", i + 1, mime.trim_start_matches("image/"));
            let sent = self.client.upload_attachment(&name, mime, bytes).await;
            handed.push(sent.map_err(|_| Not::Answered)?);
        }
        Ok(handed)
    }

    /// The picture that a bot shows by this path in this message of its own, or why there is none. What the caller
    /// says of it is not taken for it: the thread is read again, and the bot is the one whose turn wrote the message.
    async fn file(
        &self,
        thread: String,
        message: String,
        path: String,
    ) -> std::result::Result<Answer, Not> {
        let place = self.behind.room.files().await;
        let bot = {
            let read = json!({ "threadId": thread, "fields": ["runs", "messages"] });
            let transport = self.client.connection.transport.clone();
            let asked = async move { transport.unary(list::READ, read, Slot::untracked()).await };
            let reads = self.behind.room.reads().await;
            let (now, _read) = self.kept(reads, asked).await?;
            let now = match now {
                Ok(now) => now,
                Err(CallError::Failure(_)) => return Err(Not::Answered),
                Err(gone) => return Err(Not::Done(gone)),
            };
            list::shown_by(&now, &message, &path).ok_or(Not::Passed(Refused::File))?
        };
        // The bot may be between two starts of the node, or of another node. The caller asks again.
        let made = self.behind.bots.get(&bot).ok_or(Not::Answered)?;
        let read = move || file::picture(&made.place, &path);
        let read = self.behind.room.read_disk(&bot, place, read).await;
        let (read, place) = read.ok_or(Not::Answered)?;
        let value = match read {
            Ok(bytes) => json!({ "bytes": BASE64.encode(bytes) }),
            Err(why) => json!({ "missing": why }),
        };
        Ok(Answer {
            value,
            read: Some(place),
        })
    }

    async fn instances(&self) -> std::result::Result<BTreeMap<ProviderInstanceId, Value>, Not> {
        let client = self.client.clone();
        let asked = async move { client.call(GetSettings {}).await };
        let reads = self.behind.room.reads().await;
        Ok(self.kept(reads, asked).await?.0?.provider_instances)
    }

    async fn work(&self, thread: String) -> std::result::Result<ThreadWork, Not> {
        let client = self.client.clone();
        let asked = async move { client.call(GetThreadWork::new(ThreadId::new(thread))).await };
        let reads = self.behind.room.reads().await;
        Ok(self.kept(reads, asked).await?.0?)
    }

    async fn projects(&self) -> std::result::Result<Vec<ListedProject>, Not> {
        let behind = self.behind.clone();
        let asked = async move { projects(&behind.endpoint, &behind.session).await };
        let apart = self.behind.room.apart().await;
        Ok(self.kept(apart, asked).await?.0?)
    }

    /// Asks T3 Code by itself, with the room it takes, which comes back with the answer. A caller that leaves or takes
    /// it back does not make T3 Code stop, so the room stays taken until T3 Code is done, or had [`TURN_MAX`].
    async fn kept<T: Send + 'static, R: Send + 'static>(
        &self,
        room: R,
        asked: impl Future<Output = T> + Send + 'static,
    ) -> std::result::Result<(T, R), Not> {
        let place = self.place.clone();
        let (mut tell, told) = oneshot::channel();
        tokio::spawn(async move {
            let mut asked = pin!(asked);
            let answer = match timeout(TURN_MAX, &mut asked).await {
                Ok(answer) => answer,
                Err(_) => tokio::select! {
                    answer = &mut asked => answer,
                    () = tell.closed() => return,
                },
            };
            drop(place);
            let _ = tell.send((answer, room));
        });
        let gone = |_| Not::Done(CallError::Disconnected);
        told.await.map_err(gone)
    }

    /// Hands on each part of the stream once the one before it was taken. What comes meanwhile is asked for
    /// already, and goes together in the next, as T3 Code itself does it: a caller that hears of one change
    /// and only later of the next would act on how things were.
    async fn follow(
        &self,
        tag: &'static str,
        payload: Value,
        mut acked: mpsc::Receiver<()>,
    ) -> std::result::Result<(), Not> {
        let room = &self.behind.room;
        let thread = payload["threadId"].as_str().unwrap_or_default();
        let Some(follows) = room.follows(thread) else {
            return Err(Not::Passed(Refused::Room));
        };
        // The first part is the whole thread.
        let read = room.reads().await;
        let transport = self.client.connection.transport.clone();
        let opening = async move {
            let mut stream = transport.stream(tag, payload, None);
            let first = stream.next_chunk().await;
            (stream, first)
        };
        let ((mut stream, first), (_follows, read)) = self.kept((follows, read), opening).await?;
        let mut held = match first {
            Some(first) => first.map_err(Not::Done)?,
            None => return Ok(()),
        };
        let (mut read, mut taken, mut end) = (Some(read), true, None);
        let mut room_of_held = Vec::new();
        loop {
            if taken && !held.is_empty() {
                let values = std::mem::take(&mut held);
                let part = json!({ "_tag": "Chunk", "requestId": self.id, "values": values });
                let frame = self.behind.has_room_for(&part).await;
                drop(part);
                room_of_held.clear();
                drop(read.take());
                if self.tell.send(Told::Part(frame)).await.is_err() {
                    return Err(Not::Done(CallError::Disconnected));
                }
                taken = false;
            }
            if let Some(end) = end.take_if(|_| taken && held.is_empty()) {
                return end;
            }
            let more = taken || held.len() < HELD_MAX && room.has_more();
            tokio::select! {
                values = stream.next_chunk(), if end.is_none() && more => match values {
                    Some(Ok(values)) => {
                        if !taken {
                            room_of_held.extend(room.holds(values.iter().map(weight).sum()));
                        }
                        held.extend(values);
                    }
                    Some(Err(error)) => end = Some(Err(Not::Done(error))),
                    None => end = Some(Ok(())),
                },
                ack = acked.recv(), if !taken => match ack {
                    Some(()) => taken = true,
                    None => return Err(Not::Done(CallError::Disconnected)),
                },
            }
        }
    }
}

/// A call that passed, with the room that what it was asked with takes up.
struct Heeded {
    passed: Passed,
    taken: Option<Taken>,
}

/// What a call came to, with its turn among those that read when T3 Code said it.
struct Answer {
    value: Value,
    read: Option<Taken>,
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
    fn judge(&self, tag: &str, payload: Value) -> std::result::Result<Heeded, Not> {
        let weight = weight(&payload);
        let passed = list::judge(tag, payload, &self.bots).map_err(Not::Passed)?;
        let taken = self.room.hears(weight);
        let taken = taken.map_err(|()| Not::Passed(Refused::Room))?;
        Ok(Heeded { passed, taken })
    }

    /// Makes this a frame once there is room for it.
    async fn has_room_for(&self, value: &Value) -> Frame {
        let taken = self.room.tells(length(value)).await;
        Frame {
            text: value.to_string(),
            _taken: Some(taken),
        }
    }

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

/// The picture that a bot shows in its message, through the gate.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AskFile {
    pub thread_id: ThreadId,
    pub message_id: crate::ids::MessageId,
    pub path: String,
}

/// Its bytes in base64, or why there are none.
#[derive(Deserialize)]
pub(crate) struct ShownFile {
    bytes: Option<String>,
    missing: Option<client_contract::FileMissing>,
}

impl ShownFile {
    /// `None` when it says neither.
    pub fn into_bytes(self) -> Option<std::result::Result<Vec<u8>, client_contract::FileMissing>> {
        match (self.bytes, self.missing) {
            (Some(bytes), None) => BASE64.decode(bytes).ok().map(Ok),
            (None, Some(why)) => Some(Err(why)),
            _ => None,
        }
    }
}

impl Rpc for AskFile {
    const TAG: &'static str = list::FILE;
    type Response = ShownFile;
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
