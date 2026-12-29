//! A T3 Code that keeps what it is told, for what the real one does not do on demand: refuse a
//! command, never answer one, change a text, or name an instance wrongly. It answers the calls
//! the connector makes, in the shapes the contract suite pins against the real one. How it ends
//! turns, holds messages, moves a thread and knows a command again is pinned there by
//! `an_interrupt_ends_one_turn_and_a_stop_holds_what_waits`,
//! `what_a_stop_held_goes_on_in_order_once_the_queue_is_resumed` and
//! `a_command_id_is_of_the_thread_it_was_used_in`. What a session of the provider is to a thread is pinned by
//! `a_bot_in_two_channels_is_at_work_in_one_at_a_time`.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::broadcast;

use crate::fake::{self, Reply, Socket, chunk, receive, send, success};

pub struct T3 {
    pub port: u16,
    shared: Arc<Shared>,
    runs: Option<tokio::task::JoinHandle<()>>,
}

struct Shared {
    state: Mutex<State>,
    news: broadcast::Sender<News>,
}

/// Stands for the thread in the news that what was held is answered.
const HELD: &str = "what was held";

/// An event of a thread, and its place among all.
#[derive(Clone)]
struct News {
    at: u64,
    thread: String,
    item: Value,
}

#[derive(Default)]
pub struct State {
    /// The session of whoever connects is not taken.
    pub no_session: bool,
    /// How many times someone asked to connect.
    pub knocks: usize,
    pub instances: serde_json::Map<String, Value>,
    pub projects: Vec<Value>,
    pub threads: BTreeMap<String, Thread>,
    /// Every command that changed something, in order.
    pub done: Vec<Value>,
    /// Every command that was refused under an id T3 Code did not know.
    pub refused: Vec<Value>,
    /// What each command id got, and in which thread: its outcome is the same for ever.
    receipts: HashMap<String, (String, Result<(), String>)>,
    /// The next commands of this type to refuse, and T3 Code's words for it.
    pub refuse: HashMap<String, Vec<String>>,
    /// The next commands of this type to take without doing them, as when someone undoes them at
    /// once.
    pub undo: HashMap<String, u32>,
    /// The commands of this type get an answer that does not read, and are not done.
    pub garbled: Option<String>,
    /// The settings are neither read nor changed: each call for them fails.
    pub no_settings: bool,
    /// How many times a thread was read.
    pub reads: usize,
    /// The calls of this name and the commands of this type are taken and get no answer.
    pub mute: Vec<&'static str>,
    /// How many of those came.
    pub muted: usize,
    /// How many parts of streams were taken.
    pub acks: usize,
    /// The list of projects fails.
    pub no_projects: bool,
    /// The turn whose tool was cancelled goes on.
    pub goes_on: bool,
    /// A thread that was deleted still reads, with the time of it.
    pub shows_deleted: bool,
    /// The turns that began while a session of another thread was open on the same instance. The real
    /// launcher refuses a bot a second session.
    pub clashes: Vec<String>,
    /// Whoever follows a thread is shown it only once a turn there is over.
    pub shows_late: bool,
    hold: Option<Hold>,
    pub holds: bool,
    /// The command that was held before it took effect.
    pub held: Option<Value>,
    at: u64,
    /// The last moment it wrote.
    last: u64,
}

/// The next command of this type is never answered.
struct Hold {
    kind: String,
    /// Whether it took effect.
    applied: bool,
    /// How many of them are answered before.
    after: usize,
}

#[derive(Default)]
pub struct Thread {
    pub about: Value,
    pub runs: Vec<Value>,
    pub messages: Vec<Value>,
    /// A command or an agent of the bot runs in the background.
    pub background: bool,
    pub requests: Vec<Value>,
    pub items: Vec<Value>,
    deleted: bool,
    /// The provider has a session open for it, the `n`th.
    session: Option<u32>,
    sessions: u32,
    /// The selection each queued turn moves the thread to when it begins.
    moves: HashMap<String, Value>,
}

impl State {
    /// Whether a command came that is not answered.
    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }
}

impl Thread {
    /// Why T3 Code does not change the mode or the provider of the thread now.
    fn busy(&self) -> Option<&'static str> {
        if self.under_way().is_some() {
            return Some(
                "Thread t has an active turn. Stop the current turn to change the runtime mode.",
            );
        }
        self.background.then_some(
            "The current session is still running background agents or commands, and this change \
             would end them. Wait for them to finish, or press Stop, then try again.",
        )
    }

    /// The turn that began and is not over.
    fn under_way(&self) -> Option<&Value> {
        self.runs.iter().find(|run| began(run) && !ended(run))
    }

    /// The last turn that ran met the usage limit, and what waits behind it stays held.
    fn is_limited(&self) -> bool {
        let last = match self.under_way() {
            Some(_) => None,
            None => {
                let over = self.runs.iter().filter(|run| ended(run));
                over.max_by_key(|run| run["completedAt"].as_str().map(str::to_owned))
            }
        };
        last.is_some_and(|run| {
            let met = |item: &Value| {
                item["runId"] == run["id"] && item["failure"]["class"] == "usage_limit"
            };
            run["status"] == "failed" && self.items.iter().any(met)
        })
    }

    /// The turn an interrupt can end: one under way, or the last with something of it in the
    /// background. For the real one too, a turn taken back from the queue is then the last.
    fn interruptible(&self, id: &Value) -> bool {
        let last = self.runs.iter().rfind(|run| began(run));
        self.under_way().is_some_and(|run| run["id"] == *id)
            || self.background && last.is_some_and(|run| run["id"] == *id)
    }
}

/// It waits no longer. Its provider may still have got nothing: `startedAt` says when it did.
fn began(run: &Value) -> bool {
    run["status"] != "queued"
}

/// Whether a turn that stands so had its provider begin. The real one writes `startedAt` with
/// `running`, just before the provider gets anything, and never for a turn that ended before.
fn at_the_provider(run: &Value) -> bool {
    let before = ["queued", "preparing", "starting"];
    let may_be = ["interrupted", "failed", "cancelled", "rolled_back"];
    !before
        .iter()
        .chain(&may_be)
        .any(|status| run["status"] == *status)
}

/// The id of what T3 Code keeps of a stop at this turn.
fn stop_of(run: &Value) -> Value {
    json!(format!("stop-{}", run["id"].as_str().unwrap_or("none")))
}

fn ended(run: &Value) -> bool {
    let over = [
        "completed",
        "interrupted",
        "failed",
        "cancelled",
        "rolled_back",
    ];
    over.iter().any(|status| run["status"] == *status)
}

/// A moment, in milliseconds since 1970, as the real one writes it.
fn moment(ms: u64) -> Value {
    let at = time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000);
    let at = at.expect("a time");
    json!(format!(
        "{}T{:02}:{:02}:{:02}.{:03}Z",
        at.date(),
        at.hour(),
        at.minute(),
        at.second(),
        at.millisecond()
    ))
}

impl State {
    /// The time now, later than each one before.
    fn now(&mut self) -> Value {
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let ms = u64::try_from(since.expect("after 1970").as_millis()).expect("this age");
        self.last = ms.max(self.last + 1);
        moment(self.last)
    }
}

impl T3 {
    pub async fn start() -> Self {
        let (news, _) = broadcast::channel(4096);
        let state = State { ..State::default() };
        let mut t3 = Self {
            port: 0,
            shared: Arc::new(Shared {
                state: Mutex::new(state),
                news,
            }),
            runs: None,
        };
        t3.again().await;
        t3
    }

    /// Serves, on the port it had before.
    pub async fn again(&mut self) {
        let listener = loop {
            match TcpListener::bind(("127.0.0.1", self.port)).await {
                Ok(listener) => break listener,
                Err(_) if self.port != 0 => tokio::time::sleep(Duration::from_millis(20)).await,
                Err(e) => panic!("no port: {e}"),
            }
        };
        self.port = listener.local_addr().expect("an address").port();
        let (http, socket) = (self.shared.clone(), self.shared.clone());
        self.runs = Some(tokio::spawn(fake::accept(
            listener,
            move |method, path| http.answer(method, path),
            move |ws| speak(socket.clone(), ws),
        )));
    }

    /// Stops it where it is. What it was told stays.
    pub async fn stop(&mut self) {
        if let Some(runs) = self.runs.take() {
            runs.abort();
            runs.await.ok();
        }
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.shared.state()
    }

    /// The next command of `kind` is never answered, after it took effect or before.
    pub fn hold(&self, kind: &str, applied: bool) {
        self.hold_after(0, kind, applied);
    }

    /// The same for the one after so many.
    pub fn hold_after(&self, after: usize, kind: &str, applied: bool) {
        let mut state = self.state();
        state.holds = false;
        state.hold = Some(Hold {
            kind: kind.into(),
            applied,
            after,
        });
    }

    /// What was held before it took effect takes effect now.
    pub fn does_held(&self) {
        self.tries_held().expect("taken");
    }

    /// The same, a second later: time for what this program was asked meanwhile to come to the gate, where it waits
    /// behind this one. The gate tells nobody what waits there, so a test that uses this does not prove that
    /// it did wait. What it proves holds also if that came only after. That one does wait is proven in
    /// `gate.rs`, `no_command_acts_on_what_was_so_before_another`. The second is well within the time the gate gives
    /// T3 Code to answer: after that the gate makes the command void, and it takes no effect any more.
    pub async fn does_held_in_time(&self) {
        tokio::time::sleep(Duration::from_secs(1)).await;
        self.does_held();
    }

    /// The same as [`Self::does_held`], when T3 Code may refuse it by now.
    pub fn tries_held(&self) -> Result<Value, String> {
        let mut state = self.state();
        let held = state.held.take().expect("a command is held");
        self.shared.command(&mut state, &held)
    }

    /// Answers what was held and took effect, late.
    pub fn answers_held(&self) {
        let (thread, item) = (HELD.to_owned(), Value::Null);
        let at = self.state().at;
        self.shared.news.send(News { at, thread, item }).ok();
    }

    /// The commands of `kind` that took effect.
    pub fn done(&self, kind: &str) -> Vec<Value> {
        let state = self.state();
        let of_kind = state.done.iter().filter(|c| c["type"] == kind);
        of_kind.cloned().collect()
    }

    /// The one thread there is.
    pub fn thread(&self) -> String {
        let state = self.state();
        let mut threads = state.threads.keys();
        let thread = threads.next().expect("a thread").clone();
        assert_eq!(threads.next(), None, "more than one thread");
        thread
    }

    /// The thread the bot is in now, when others before it were deleted.
    pub fn last_thread(&self) -> String {
        let made = self.done("thread.create");
        let thread = made.last().expect("a thread")["threadId"].as_str();
        thread.expect("an id").to_owned()
    }

    /// Someone set a field of the one thread in T3 Code itself.
    pub fn set(&self, field: &str, value: Value) {
        let thread = self.thread();
        self.shared
            .set(&mut self.state(), &thread, |about| about[field] = value);
    }

    /// Someone deleted the thread in T3 Code itself.
    pub fn delete(&self, thread: &str) {
        let mut state = self.state();
        state.threads.get_mut(thread).expect("a thread").deleted = true;
        let deleted = |about: &mut Value| about["deletedAt"] = moment(0);
        self.shared.set(&mut state, thread, deleted);
    }

    /// The commands of `kind` that were refused.
    pub fn refused(&self, kind: &str) -> usize {
        let state = self.state();
        state.refused.iter().filter(|c| c["type"] == kind).count()
    }

    /// The turn `n` that someone else began, or that T3 Code did, on this instance.
    pub fn foreign(&self, n: usize, status: &str, instance: &str) {
        self.foreign_run(n, status, json!({ "providerInstanceId": instance }));
    }

    /// The same with these fields over the usual ones.
    pub fn foreign_run(&self, n: usize, status: &str, over: Value) {
        let mut run = json!({
            "id": format!("run-{n}"), "threadId": self.thread(), "status": status,
            "userMessageId": format!("foreign-{n}")
        });
        for (field, value) in over.as_object().expect("fields") {
            run[field] = value.clone();
        }
        self.tell("run.updated", run);
    }

    /// Another client of T3 Code sends this command to the one thread.
    pub fn other(&self, id: &str, mut command: Value) -> Result<Value, String> {
        command["threadId"] = json!(self.thread());
        command["commandId"] = json!(id);
        self.shared.command(&mut self.state(), &command)
    }

    /// What a restart does to the one thread: its turn is over, what a tool asked is too, and a
    /// question waits on for no turn.
    pub fn cut(&self, status: &str) {
        let thread = self.thread();
        let mut state = self.state();
        let requests = state.threads[&thread].requests.clone();
        for mut asked in requests {
            if asked["kind"] == "user_input" && asked["status"] == "pending" {
                asked["responseCapability"] = json!({ "type": "message" });
                let kind = "runtime-request.updated";
                self.shared.tell(&mut state, &thread, kind, asked);
            }
        }
        self.shared.end_requests(&mut state, &thread, status);
        if let Some(mut run) = state.threads[&thread].under_way().cloned() {
            run["status"] = json!("cancelled");
            self.shared.tell(&mut state, &thread, "run.updated", run);
        }
    }

    /// Something of the one thread changed.
    pub fn tell(&self, kind: &str, record: Value) {
        self.tell_in(&self.thread(), kind, record);
    }

    pub fn tell_in(&self, thread: &str, kind: &str, record: Value) {
        self.shared.tell(&mut self.state(), thread, kind, record);
    }

    /// The `n`th turn, from 1, stands so now.
    pub fn run(&self, n: usize, status: &str) {
        let thread = self.thread();
        let mut run = self.state().threads[&thread].runs[n - 1].clone();
        run["status"] = json!(status);
        self.tell("run.updated", run);
    }

    /// The bot's message in the `n`th turn, as long as it is now.
    pub fn say(&self, n: usize, message: &str, text: &str, streaming: bool) {
        let said = json!({
            "id": message, "threadId": self.thread(), "runId": format!("run-{n}"),
            "role": "assistant", "text": text, "createdBy": "agent",
            "creationSource": "provider", "attachments": [], "streaming": streaming
        });
        self.tell("message.updated", said);
    }

    /// The threads whose bot runs on `instance`, with what they are.
    pub fn threads_on(&self, instance: &str) -> Vec<(String, Value)> {
        let state = self.state();
        let on = |thread: &(&String, &Thread)| {
            thread.1.about["modelSelection"]["instanceId"] == instance
        };
        let threads = state.threads.iter().filter(on);
        threads
            .map(|(id, thread)| (id.clone(), thread.about.clone()))
            .collect()
    }

    /// The bot on `instance` answers the owner's message `words` with `text`, once it is here.
    pub async fn answers(&self, instance: &str, words: &str, text: &str) {
        let asked = |state: &State| {
            state.threads.iter().find_map(|(id, thread)| {
                let mut messages = thread.messages.iter();
                let message = messages.find(|m| m["role"] == "user" && m["text"] == words)?;
                let run = thread
                    .runs
                    .iter()
                    .find(|run| run["id"] == message["runId"])?;
                (run["providerInstanceId"] == instance).then(|| (id.clone(), run.clone()))
            })
        };
        self.until(|state| asked(state).is_some()).await;
        let (thread, mut run) = asked(&self.state()).expect("it was asked");
        run["status"] = json!("running");
        self.tell_in(&thread, "run.updated", run.clone());
        let said = json!({
            "id": format!("said-{text}"), "threadId": thread, "runId": run["id"],
            "role": "assistant", "text": text, "createdBy": "agent",
            "creationSource": "provider", "attachments": [], "streaming": false
        });
        self.tell_in(&thread, "message.updated", said);
        run["status"] = json!("completed");
        self.tell_in(&thread, "run.updated", run);
    }

    /// Waits until `n` messages of the owner are here, and gives back the words of all.
    pub async fn until_asked(&self, n: usize) -> Vec<String> {
        let asked = || {
            let sent = self.done("message.dispatch");
            let words = sent.iter().map(|c| c["text"].as_str().unwrap_or_default());
            words.map(str::to_owned).collect::<Vec<_>>()
        };
        crate::owner::soon(async {
            while asked().len() < n {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        asked()
    }

    pub async fn until(&self, what: impl Fn(&State) -> bool) {
        crate::owner::soon(async {
            while !what(&self.state()) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("not poisoned")
    }

    fn answer(&self, method: &str, path: &str) -> Reply {
        let mut state = self.state();
        match (method, path) {
            ("GET", "/.well-known/t3/environment") => Reply::json(json!({
                "environmentId": "e", "serverVersion": "0.1.17",
                "orchestrationProtocolVersion": 2
            })),
            ("GET", "/api/projects") if state.no_projects => Reply::Body(500, Vec::new()),
            ("GET", "/api/projects") => Reply::json(json!({ "projects": state.projects })),
            ("POST", "/api/auth/websocket-ticket/rpc") if state.no_session => {
                state.knocks += 1;
                Reply::Body(401, Vec::new())
            }
            ("POST", "/api/auth/websocket-ticket/rpc") => {
                Reply::json(json!({ "ticket": "tic-fake" }))
            }
            ("GET", path) if path.starts_with("/ws?") => Reply::Upgrade,
            _ => Reply::Body(404, Vec::new()),
        }
    }

    /// Changes the thread itself, which every one that follows it hears.
    fn set(&self, state: &mut State, thread: &str, change: impl FnOnce(&mut Value)) {
        let now = state.now();
        let held = state.threads.get_mut(thread).expect("a thread");
        change(&mut held.about);
        held.about["updatedAt"] = now;
        let about = held.about.clone();
        self.publish(state, thread, "thread.metadata-updated", about);
    }

    fn publish(&self, state: &mut State, thread: &str, kind: &str, payload: Value) {
        state.at += 1;
        let at = state.at;
        let item = json!({ "kind": "event", "sequence": at, "event": {
            "id": format!("e{at}"), "threadId": thread, "type": kind, "payload": payload
        }});
        let thread = thread.to_owned();
        self.news.send(News { at, thread, item }).ok();
    }

    /// Keeps the record and tells of it. When a request was raised, when a turn was asked for, when its provider
    /// began and when it ended is written on it, and the thread moves to the selection of one that waits
    /// no longer.
    fn tell(&self, state: &mut State, thread: &str, kind: &str, mut record: Value) {
        let now = state.now();
        let held = state.threads.get_mut(thread).expect("a thread");
        let records = match kind {
            "run.updated" => &mut held.runs,
            "message.updated" => &mut held.messages,
            "turn-item.updated" => &mut held.items,
            "runtime-request.updated" => &mut held.requests,
            _ => panic!("no such event: {kind}"),
        };
        let mut moves = None;
        let mut opens = false;
        if kind == "run.updated" {
            let known = records.iter().find(|r| r["id"] == record["id"]);
            for field in ["requestedAt", "startedAt", "completedAt"] {
                if record[field].is_null() {
                    record[field] = known.map_or(Value::Null, |known| known[field].clone());
                }
            }
            if record["requestedAt"].is_null() {
                record["requestedAt"] = now.clone();
            }
            if at_the_provider(&record) && record["startedAt"].is_null() {
                record["startedAt"] = now.clone();
            }
            if began(&record) && !ended(&record) && held.session.is_none() {
                held.sessions += 1;
                held.session = Some(held.sessions);
                opens = true;
            }
            if began(&record) && record["status"] != "cancelled" {
                moves = held.moves.remove(record["id"].as_str().unwrap_or_default());
            }
            if ended(&record) && record["completedAt"].is_null() {
                record["completedAt"] = now.clone();
            }
        }
        if kind == "runtime-request.updated" {
            let known = records.iter().find(|r| r["id"] == record["id"]);
            record["createdAt"] = known.map_or(now, |known| known["createdAt"].clone());
        }
        match records.iter_mut().find(|r| r["id"] == record["id"]) {
            Some(known) => *known = record.clone(),
            None => records.push(record.clone()),
        }
        if opens {
            let on = |thread: &Thread| thread.about["modelSelection"]["instanceId"].clone();
            let own = on(&state.threads[thread]);
            let others = state.threads.iter().filter(|(id, _)| *id != thread);
            let clash = others.filter(|(_, other)| other.session.is_some() && on(other) == own);
            let clash: Vec<_> = clash.map(|(id, _)| format!("{thread} and {id}")).collect();
            state.clashes.extend(clash);
        }
        self.publish(state, thread, kind, record);
        if let Some(selection) = moves {
            self.set(state, thread, |about| about["modelSelection"] = selection);
        }
    }

    /// The answer to a call, or `None` for one that never gets any.
    fn call(&self, frame: &Value) -> Option<Result<Value, Value>> {
        let payload = &frame["payload"];
        let mut state = self.state();
        if [&frame["tag"], &payload["type"]]
            .iter()
            .any(|name| state.mute.iter().any(|mute| **name == *mute))
        {
            state.muted += 1;
            return None;
        }
        match frame["tag"].as_str().expect("a tag") {
            "server.getSettings" | "server.updateSettings" if state.no_settings => {
                Some(Err(json!({ "_tag": "ServerSettingsError" })))
            }
            "server.getSettings" => Some(Ok(json!({ "providerInstances": state.instances }))),
            "server.updateSettings" => {
                let change = &payload["providerInstanceMutation"];
                let id = change["instanceId"].as_str().expect("an instance");
                let there = state.instances.contains_key(id);
                match change["operation"].as_str().expect("an operation") {
                    "create" if there => {
                        return Some(Err(json!({ "_tag": "ServerSettingsError" })));
                    }
                    "create" | "upsert" => {
                        let instance = change["instance"].clone();
                        state.instances.insert(id.to_owned(), instance);
                    }
                    "remove" => drop(state.instances.remove(id)),
                    other => panic!("no such change: {other}"),
                }
                Some(Ok(json!({ "providerInstances": state.instances })))
            }
            "orchestration.getThreadProjection" => {
                let thread = payload["threadId"].as_str().expect("a thread");
                state.reads += 1;
                Some(match state.threads.get(thread) {
                    Some(thread) if !thread.deleted || state.shows_deleted => {
                        // A session is of the instance whose turn began last.
                        let last = thread.runs.iter().rfind(|run| began(run));
                        let of =
                            last.map_or(&thread.about["modelSelection"]["instanceId"], |run| {
                                &run["providerInstanceId"]
                            });
                        let session = |id: Value, status: &str| json!({ "id": id, "status": status, "providerInstanceId": of });
                        let own = thread.session.iter();
                        let own = own.map(|n| session(json!(format!("session-{n}")), "ready"));
                        // The tests name one of their own for what asks. Nothing of it is left to end.
                        let ways = thread
                            .requests
                            .iter()
                            .map(|asked| &asked["responseCapability"]);
                        let asking = ways.map(|way| way["providerSessionId"].clone());
                        let asking = asking.filter(|id| !id.is_null());
                        let sessions = own.chain(asking.map(|id| session(id, "stopped")));
                        Ok(json!({
                            "thread": thread.about, "runs": thread.runs,
                            "messages": thread.messages,
                            "providerSessions": sessions.collect::<Vec<_>>(),
                            "runtimeRequests": thread.requests
                        }))
                    }
                    held => {
                        let why = json!({ "name": "ProjectionStoreThreadNotFoundError" });
                        // The real one tells the two apart so.
                        let cause = match held {
                            Some(_) => why,
                            None => json!({ "cause": why }),
                        };
                        let tag = "OrchestrationV2GetThreadProjectionError";
                        Err(json!({ "_tag": tag, "cause": cause }))
                    }
                })
            }
            "projects.mutate" | "orchestration.dispatchCommand" => {
                let kind = payload["type"].as_str().expect("a type");
                let hold = state.hold.take_if(|hold| {
                    let left = hold.after;
                    hold.after = left.saturating_sub(usize::from(hold.kind == kind));
                    hold.kind == kind && left == 0
                });
                if hold.as_ref().is_some_and(|hold| !hold.applied) {
                    state.holds = true;
                    state.held = Some(payload.clone());
                    return None;
                }
                if state.garbled.as_deref() == Some(kind) {
                    return Some(Ok(json!({ "sequence": "none" })));
                }
                let done = self.command(&mut state, payload);
                if hold.is_some() {
                    state.holds = true;
                    return None;
                }
                Some(done.map_err(|detail| {
                    json!({
                        "_tag": "OrchestrationV2DispatchCommandError",
                        "commandType": kind, "detail": detail
                    })
                }))
            }
            tag => panic!("no such call: {tag}"),
        }
    }

    fn command(&self, state: &mut State, command: &Value) -> Result<Value, String> {
        let text = |field: &str| command[field].as_str().unwrap_or_default().to_owned();
        let (id, kind) = (text("commandId"), text("type"));
        let answer = json!({ "sequence": 1, "id": command["projectId"] });
        let thread = text("threadId");
        match state.receipts.get(&id) {
            Some((_, Err(why))) => {
                return Err(format!("Command {id} was previously rejected: {why}"));
            }
            Some((first, Ok(()))) if *first != thread => {
                return Err(format!(
                    "Command {id} was already handled for thread {first} and cannot be replayed for \
                     {thread}."
                ));
            }
            Some(_) => return Ok(answer),
            None => {}
        }
        if !["project.create", "thread.create"].contains(&&*kind)
            && !state.threads.contains_key(&thread)
        {
            let why = format!("No orchestration projection exists for thread {thread}.");
            state.receipts.insert(id, (thread, Err(why.clone())));
            return Err(why);
        }
        let refusals = state.refuse.get_mut(&kind);
        if let Some(why) = refusals.and_then(|why| (!why.is_empty()).then(|| why.remove(0))) {
            state.refused.push(command.clone());
            state.receipts.insert(id, (thread, Err(why.clone())));
            return Err(why);
        }
        let held = state.threads.get(&thread);
        let own = held.map(|held| held.about["modelSelection"]["instanceId"].clone());
        let moves = match kind.as_str() {
            "thread.runtime-mode.set" => true,
            "thread.model-selection.set" => {
                own.as_ref() != Some(&command["modelSelection"]["instanceId"])
            }
            _ => false,
        };
        let run = &command["runId"];
        let waits = |held: &Thread| {
            let mut runs = held.runs.iter();
            runs.any(|known| known["id"] == *run && known["status"] == "queued")
        };
        let why = match kind.as_str() {
            _ if moves => held.and_then(Thread::busy).map(str::to_owned),
            "run.interrupt" if !held.is_some_and(|held| held.interruptible(run)) => {
                Some(format!("Run {} is not interruptible.", text("runId")))
            }
            // The contract suite pins it in `what_waits_behind_the_usage_limit_is_answered_once`.
            "queue.resume" if held.is_some_and(Thread::is_limited) => {
                Some("Continue the limited thread before resuming its queue.".into())
            }
            "queued-run.cancel" if !held.is_some_and(waits) => {
                Some(format!("Run {} is not queued.", text("runId")))
            }
            "runtime-request.respond" | "thread.user-input.dismiss" => {
                held.and_then(|held| held.takes_no(command))
            }
            _ => None,
        };
        if let Some(why) = why {
            state.refused.push(command.clone());
            state.receipts.insert(id, (thread, Err(why.clone())));
            return Err(why);
        }
        state.receipts.insert(id, (thread.clone(), Ok(())));
        state.done.push(command.clone());
        if let Some(left @ 1..) = state.undo.get_mut(&kind) {
            *left -= 1;
            return Ok(answer);
        }
        match kind.as_str() {
            "project.create" => state.projects.push(json!({
                "id": command["projectId"], "workspaceRoot": command["workspaceRoot"],
                "title": command["title"], "deletedAt": null
            })),
            "thread.create" => {
                let about = json!({
                    "id": thread, "projectId": command["projectId"], "title": command["title"],
                    "titleRenamed": command["titleRenamed"], "worktreePath": null,
                    "modelSelection": command["modelSelection"], "updatedAt": "2026",
                    "runtimeMode": command["runtimeMode"], "archivedAt": null, "settledAt": null
                });
                let made = Thread {
                    about,
                    ..Thread::default()
                };
                let was = state.threads.insert(thread, made);
                assert!(was.is_none(), "a thread was made twice");
            }
            "thread.runtime-mode.set" => {
                let mode = command["runtimeMode"].clone();
                self.set(state, &thread, |about| about["runtimeMode"] = mode);
            }
            "thread.model-selection.set" => {
                let selection = command["modelSelection"].clone();
                self.set(state, &thread, |about| about["modelSelection"] = selection);
            }
            "thread.metadata.update" if !command["limitRecovery"].is_null() => {
                let plan = command["limitRecovery"].clone();
                self.set(state, &thread, |about| about["limitRecovery"] = plan);
            }
            "thread.metadata.update" => {
                let title = command["title"].clone();
                self.set(state, &thread, |about| {
                    about["title"] = title;
                    about["titleRenamed"] = json!(true);
                });
            }
            "queued-run.cancel" => {
                let runs = &state.threads[&thread].runs;
                let run = runs.iter().find(|run| run["id"] == command["runId"]);
                let mut run = run.expect("a run").clone();
                run["status"] = json!("cancelled");
                // Its message goes too. The contract suite pins that in
                // `a_bot_in_another_folder_knows_no_word_of_before`.
                let held = state.threads.get_mut(&thread).expect("a thread");
                held.messages
                    .retain(|message| message["id"] != run["userMessageId"]);
                self.tell(state, &thread, "run.updated", run);
            }
            "message.dispatch" => {
                let held = state.threads.get_mut(&thread).expect("a thread");
                let n = held.runs.len() + 1;
                let selection = &command["modelSelection"];
                // What names none begins where the thread is by then. Its record says where that was.
                let follows = selection.is_null();
                let instance = if follows {
                    held.about["modelSelection"]["instanceId"].clone()
                } else {
                    held.moves.insert(format!("run-{n}"), selection.clone());
                    selection["instanceId"].clone()
                };
                let run = json!({
                    "id": format!("run-{n}"), "threadId": thread, "status": "queued",
                    "userMessageId": command["messageId"],
                    "providerInstanceId": instance
                });
                self.tell(state, &thread, "run.updated", run);
                // What a stop held goes on behind it. The contract suite pins that in
                // `a_message_after_a_stop_goes_before_what_the_stop_held`.
                let runs = state.threads[&thread].runs.clone();
                for mut run in runs.into_iter().filter(|run| run["queueHeld"] == true) {
                    run["queueHeld"] = json!(false);
                    self.tell(state, &thread, "run.updated", run);
                }
                let mut message = json!({
                    "id": command["messageId"], "threadId": thread, "runId": format!("run-{n}"),
                    "role": "user", "text": command["text"], "createdBy": "user",
                    "creationSource": "web", "attachments": [], "streaming": false
                });
                if follows {
                    message["followsThreadSelection"] = json!(true);
                }
                self.tell(state, &thread, "message.updated", message);
            }
            "thread.stop" => {
                if !state.threads[&thread].about["limitRecovery"].is_null() {
                    self.set(state, &thread, |about| {
                        about["limitRecovery"]["autoResume"] = json!(false);
                    });
                }
                if state.threads[&thread].under_way().is_none() {
                    self.stopped_late(state, &thread, &command["reason"]);
                }
                self.end_turn(state, &thread, None, &command["reason"]);
                let runs = state.threads[&thread].runs.clone();
                for mut run in runs.into_iter().filter(|run| run["status"] == "queued") {
                    run["queueHeld"] = json!(true);
                    self.tell(state, &thread, "run.updated", run);
                }
            }
            "queue.resume" => {
                let runs = state.threads[&thread].runs.clone();
                for mut run in runs.into_iter().filter(|run| run["queueHeld"] == true) {
                    run["queueHeld"] = json!(false);
                    self.tell(state, &thread, "run.updated", run);
                }
                self.begin_next(state, &thread);
            }
            "thread.archive" => {
                let now = state.now();
                self.set(state, &thread, |about| about["archivedAt"] = now);
            }
            "provider-session.detach" => {
                let held = state.threads.get_mut(&thread).expect("a thread");
                let own = held.session.map(|n| format!("session-{n}"));
                assert_eq!(own, Some(text("providerSessionId")), "no such session");
                held.session = None;
                self.end_turn(state, &thread, None, &Value::Null);
            }
            "run.interrupt" => {
                self.end_turn(state, &thread, Some(&command["runId"]), &command["reason"]);
                self.begin_next(state, &thread);
            }
            "runtime-request.respond" | "thread.user-input.dismiss" => {
                self.answered(state, &thread, command);
            }
            kind => panic!("no such command: {kind}"),
        }
        Ok(answer)
    }
}

impl Shared {
    /// The reason of a stop stands at the turn it ended. With none under way it stands at the last, unless
    /// somebody ended that. The contract suite pins it in
    /// `the_reason_of_a_stop_stands_at_the_turn_it_ended`.
    fn stopped(&self, state: &mut State, thread: &str, run: &Value, reason: &Value) {
        let reason = reason.as_str().unwrap_or("Stopped by user");
        let item = json!({
            "id": stop_of(run), "threadId": thread, "runId": run["id"], "status": "completed",
            "type": "run_interrupt_request", "title": "Interrupt requested", "message": reason
        });
        self.tell(state, thread, "turn-item.updated", item);
    }

    fn stopped_late(&self, state: &mut State, thread: &str, reason: &Value) {
        let held = &state.threads[thread];
        let over = held.runs.iter().filter(|run| ended(run));
        let last = over.max_by_key(|run| run["completedAt"].as_str().map(str::to_owned));
        let told = |run: &&Value| held.items.iter().any(|item| item["id"] == stop_of(run));
        if let Some(run) = last.filter(|run| !told(run)).cloned() {
            self.stopped(state, thread, &run, reason);
        }
    }

    /// The turn under way is over, and so is what runs in the background.
    fn end_turn(&self, state: &mut State, thread: &str, run: Option<&Value>, reason: &Value) {
        let held = state.threads.get_mut(thread).expect("a thread");
        held.background = false;
        let of = |under_way: &&Value| run.is_none_or(|run| under_way["id"] == *run);
        let under_way = held.under_way().filter(of).cloned();
        if let Some(run) = &under_way {
            self.stopped(state, thread, run, reason);
        }
        let Some(mut run) = under_way else {
            return;
        };
        run["status"] = json!("interrupted");
        self.tell(state, thread, "run.updated", run);
        self.end_requests(state, thread, "cancelled");
    }
}

impl Thread {
    /// Why T3 Code takes no such answer, in its words.
    fn takes_no(&self, command: &Value) -> Option<String> {
        let dismiss = command["type"] == "thread.user-input.dismiss";
        let id = command["requestId"].as_str().expect("an id");
        let asked = self.requests.iter().find(|r| r["id"] == id);
        let status = asked.map(|asked| asked["status"].as_str().expect("a status"));
        let can = |what: &str| asked.map(|asked| asked["responseCapability"][what].clone());
        match status {
            Some("pending") if dismiss && can("type") != Some(json!("message")) => {
                Some("This question needs an answer. Answer it or stop the turn.".into())
            }
            Some("pending")
                if !command["feedback"].is_null()
                    && can("supportsFeedback") != Some(json!(true)) =>
            {
                Some(
                    "Feedback requires a live approval that supports it and a decline decision."
                        .into(),
                )
            }
            Some("pending") => None,
            _ if dismiss => Some("This question has already been answered.".into()),
            Some(status) => Some(format!("Runtime request {id} is {status}.")),
            None => Some(format!("Runtime request {id} was not found.")),
        }
    }
}

/// What the contract suite pins of requests against the real one, in `contract/requests.rs`.
impl Shared {
    /// The request ends with the answer. A tool that is cancelled ends its turn, and the answers to
    /// a question that waits for no turn begin one on the thread's own instance.
    fn answered(&self, state: &mut State, thread: &str, command: &Value) {
        let requests = &state.threads[thread].requests;
        let asked = requests.iter().find(|r| r["id"] == command["requestId"]);
        let mut asked = asked.expect("a request").clone();
        asked["status"] = json!("resolved");
        let dismiss = command["type"] == "thread.user-input.dismiss";
        if dismiss {
            asked["decision"] = json!("cancel");
        }
        for field in ["decision", "feedback", "answers"] {
            if !command[field].is_null() {
                asked[field] = command[field].clone();
            }
        }
        let of_a_tool =
            !["user_input", "mcp-elicitation"].contains(&asked["kind"].as_str().expect("a kind"));
        let begins = !dismiss && asked["responseCapability"]["type"] == "message";
        self.tell(state, thread, "runtime-request.updated", asked);
        if of_a_tool && command["decision"] == "cancel" && !state.goes_on {
            self.end_turn(state, thread, None, &Value::Null);
        }
        if begins {
            // T3 Code 0.1.17, Orchestrator.dispatchRuntimeRequestRespond.
            let message = format!(
                "async-answer:{}",
                command["requestId"].as_str().expect("a request")
            );
            let held = &state.threads[thread];
            let n = held.runs.len() + 1;
            let run = json!({
                "id": format!("run-{n}"), "threadId": thread, "status": "running",
                "userMessageId": message,
                "providerInstanceId": held.about["modelSelection"]["instanceId"]
            });
            self.tell(state, thread, "run.updated", run);
            let words = json!({
                "id": message, "threadId": thread, "runId": format!("run-{n}"),
                "role": "user", "text": "the answers", "createdBy": "user",
                "creationSource": "server", "attachments": [], "streaming": false
            });
            self.tell(state, thread, "message.updated", words);
        }
    }

    /// The requests that wait for the turn end with it.
    fn end_requests(&self, state: &mut State, thread: &str, status: &str) {
        let requests = state.threads[thread].requests.clone();
        for mut asked in requests {
            let live = asked["responseCapability"]["type"] == "live";
            if live && asked["status"] == "pending" {
                asked["status"] = json!(status);
                self.tell(state, thread, "runtime-request.updated", asked);
            }
        }
    }

    /// The first turn that waits and is not held begins by itself.
    fn begin_next(&self, state: &mut State, thread: &str) {
        let held = &state.threads[thread];
        let waits = |run: &&Value| run["status"] == "queued" && run["queueHeld"] != true;
        let next = held.runs.iter().find(waits).cloned();
        if let (None, Some(mut run)) = (held.under_way(), next) {
            run["status"] = json!("starting");
            let mut asks = held
                .messages
                .iter()
                .filter(|m| m["id"] == run["userMessageId"]);
            if asks.any(|m| m["followsThreadSelection"] == true) {
                run["providerInstanceId"] = held.about["modelSelection"]["instanceId"].clone();
            }
            self.tell(state, thread, "run.updated", run);
        }
    }
}

/// Shows the threads of `late` to who follows them from here on, but for those to be shown later.
async fn show(
    shared: &Shared,
    ws: &mut Socket,
    late: &mut Vec<(String, String)>,
    follows: &mut Vec<(String, String, u64)>,
) {
    for (id, thread) in std::mem::take(late) {
        let shown = {
            let state = shared.state();
            let held = &state.threads[&thread];
            let snapshot = json!({ "kind": "snapshot", "projection": {
                "thread": held.about, "runs": held.runs, "messages": held.messages,
                "runtimeRequests": held.requests, "turnItems": held.items
            }});
            let shows = !state.shows_late || held.runs.iter().any(ended);
            shows.then_some((snapshot, state.at))
        };
        let Some((snapshot, at)) = shown else {
            late.push((id, thread));
            continue;
        };
        send(ws, chunk(&id, json!([snapshot]))).await;
        follows.push((id, thread, at));
    }
}

async fn speak(shared: Arc<Shared>, mut ws: Socket) {
    let mut news = shared.news.subscribe();
    // The request that follows each thread, and the last event it knows.
    let mut follows: Vec<(String, String, u64)> = Vec::new();
    // The requests that follow a thread that is not shown yet.
    let mut late: Vec<(String, String)> = Vec::new();
    let mut held = Vec::new();
    loop {
        tokio::select! {
            frame = receive(&mut ws) => {
                let Some(frame) = frame else { return };
                if frame["_tag"] != "Request" {
                    shared.state().acks += usize::from(frame["_tag"] == "Ack");
                    continue;
                }
                let id = frame["id"].as_str().expect("an id").to_owned();
                if frame["tag"] == "orchestration.subscribeThread" {
                    let thread = frame["payload"]["threadId"].as_str().expect("a thread");
                    // As the real one does, seen on 0.1.17.
                    if !shared.state().threads.contains_key(thread) {
                        let none = json!([{ "_tag": "Fail", "error": { "_tag": "NoThread" } }]);
                        let exit = json!({ "_tag": "Failure", "cause": none });
                        send(&mut ws, json!({ "_tag": "Exit", "requestId": id, "exit": exit })).await;
                        continue;
                    }
                    late.push((id, thread.to_owned()));
                    show(&shared, &mut ws, &mut late, &mut follows).await;
                    continue;
                }
                let frame = match shared.call(&frame) {
                    Some(Ok(value)) => success(&id, value),
                    Some(Err(error)) => json!({ "_tag": "Exit", "requestId": id, "exit": {
                        "_tag": "Failure", "cause": [{ "_tag": "Fail", "error": error }]
                    }}),
                    None => {
                        held.push(id);
                        continue;
                    }
                };
                send(&mut ws, frame).await;
            }
            Ok(news) = news.recv() => {
                if news.thread == HELD {
                    for id in held.drain(..) {
                        send(&mut ws, success(&id, json!({ "sequence": 1 }))).await;
                    }
                }
                for (id, thread, known) in &follows {
                    if *thread == news.thread && news.at > *known {
                        send(&mut ws, chunk(id, json!([news.item]))).await;
                    }
                }
                show(&shared, &mut ws, &mut late, &mut follows).await;
            }
        }
    }
}
