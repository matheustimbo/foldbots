//! A T3 Code that keeps what it is told, for what the real one does not do on demand: refuse a
//! command, never answer one, change a text, or name an instance wrongly. It answers the calls
//! the connector makes, in the shapes the contract suite pins against the real one.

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

/// An event of a thread, and its place among all.
#[derive(Clone)]
struct News {
    at: u64,
    thread: String,
    item: Value,
}

#[derive(Default)]
pub struct State {
    pub scopes: Vec<String>,
    pub instances: serde_json::Map<String, Value>,
    pub projects: Vec<Value>,
    pub threads: BTreeMap<String, Thread>,
    /// Every command that changed something, in order.
    pub done: Vec<Value>,
    /// What each command id got: its outcome is the same for ever.
    receipts: HashMap<String, Result<(), String>>,
    /// The next commands of this type to refuse, and T3 Code's words for it.
    pub refuse: HashMap<String, Vec<String>>,
    hold: Option<Hold>,
    pub holds: bool,
    at: u64,
}

/// The next command of this type is never answered.
struct Hold {
    kind: String,
    /// Whether it took effect.
    applied: bool,
}

#[derive(Default)]
pub struct Thread {
    pub about: Value,
    pub runs: Vec<Value>,
    pub messages: Vec<Value>,
    requests: Vec<Value>,
    items: Vec<Value>,
}

impl T3 {
    pub async fn start() -> Self {
        let (news, _) = broadcast::channel(4096);
        let state = State {
            scopes: vec!["orchestration:read".into(), "orchestration:operate".into()],
            ..State::default()
        };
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
        let mut state = self.state();
        state.holds = false;
        state.hold = Some(Hold {
            kind: kind.into(),
            applied,
        });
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

    /// Someone set a field of the one thread in T3 Code itself.
    pub fn set(&self, field: &str, value: Value) {
        let thread = self.thread();
        let mut state = self.state();
        state.threads.get_mut(&thread).expect("it").about[field] = value;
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
        let state = self.state();
        match (method, path) {
            ("GET", "/.well-known/t3/environment") => Reply::json(json!({
                "environmentId": "e", "serverVersion": "0.1.17",
                "orchestrationProtocolVersion": 2
            })),
            ("GET", "/api/auth/session") => {
                Reply::json(json!({ "authenticated": true, "scopes": state.scopes }))
            }
            ("GET", "/api/projects") => Reply::json(json!({ "projects": state.projects })),
            ("POST", "/api/auth/websocket-ticket/rpc") => {
                Reply::json(json!({ "ticket": "tic-fake" }))
            }
            ("GET", path) if path.starts_with("/ws?") => Reply::Upgrade,
            _ => Reply::Body(404, Vec::new()),
        }
    }

    fn tell(&self, state: &mut State, thread: &str, kind: &str, record: Value) {
        state.at += 1;
        let at = state.at;
        let held = state.threads.get_mut(thread).expect("a thread");
        let records = match kind {
            "run.updated" => &mut held.runs,
            "message.updated" => &mut held.messages,
            "turn-item.updated" => &mut held.items,
            "runtime-request.updated" => &mut held.requests,
            _ => panic!("no such event: {kind}"),
        };
        match records.iter_mut().find(|r| r["id"] == record["id"]) {
            Some(known) => *known = record.clone(),
            None => records.push(record.clone()),
        }
        let item = json!({ "kind": "event", "sequence": at, "event": {
            "id": format!("e{at}"), "threadId": thread, "type": kind, "payload": record
        }});
        let thread = thread.to_owned();
        self.news.send(News { at, thread, item }).ok();
    }

    /// The answer to a call, or `None` for one that never gets any.
    fn call(&self, frame: &Value) -> Option<Result<Value, Value>> {
        let payload = &frame["payload"];
        let mut state = self.state();
        match frame["tag"].as_str().expect("a tag") {
            "server.getSettings" => Some(Ok(json!({ "providerInstances": state.instances }))),
            "orchestration.getThreadProjection" => {
                let thread = payload["threadId"].as_str().expect("a thread");
                Some(match state.threads.get(thread) {
                    Some(thread) => Ok(json!({ "thread": thread.about })),
                    None => Err(json!({
                        "_tag": "OrchestrationV2GetThreadProjectionError",
                        "cause": { "cause": { "name": "ProjectionStoreThreadNotFoundError" } }
                    })),
                })
            }
            "projects.mutate" | "orchestration.dispatchCommand" => {
                let kind = payload["type"].as_str().expect("a type");
                let hold = state.hold.take_if(|hold| hold.kind == kind);
                if hold.as_ref().is_some_and(|hold| !hold.applied) {
                    state.holds = true;
                    return None;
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
        match state.receipts.get(&id) {
            Some(Ok(())) => return Ok(answer),
            Some(Err(why)) => {
                return Err(format!("Command {id} was previously rejected: {why}"));
            }
            None => {}
        }
        let refusals = state.refuse.get_mut(&kind);
        if let Some(why) = refusals.and_then(|why| (!why.is_empty()).then(|| why.remove(0))) {
            state.receipts.insert(id, Err(why.clone()));
            return Err(why);
        }
        state.receipts.insert(id, Ok(()));
        state.done.push(command.clone());
        let thread = text("threadId");
        match kind.as_str() {
            "project.create" => state.projects.push(json!({
                "id": command["projectId"], "workspaceRoot": command["workspaceRoot"],
                "title": command["title"], "deletedAt": null
            })),
            "thread.create" => {
                let about = json!({
                    "id": thread, "projectId": command["projectId"], "title": command["title"],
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
                let held = state.threads.get_mut(&thread).expect("a thread");
                held.about["runtimeMode"] = command["runtimeMode"].clone();
            }
            "message.dispatch" => {
                let n = state.threads[&thread].runs.len() + 1;
                let run = json!({
                    "id": format!("run-{n}"), "threadId": thread, "status": "queued",
                    "userMessageId": command["messageId"]
                });
                self.tell(state, &thread, "run.updated", run);
                let message = json!({
                    "id": command["messageId"], "threadId": thread, "runId": format!("run-{n}"),
                    "role": "user", "text": command["text"], "createdBy": "user",
                    "creationSource": "web", "attachments": [], "streaming": false
                });
                self.tell(state, &thread, "message.updated", message);
            }
            "thread.stop" => {
                let runs = state.threads[&thread].runs.clone();
                for mut run in runs.into_iter().filter(|run| run["status"] == "running") {
                    run["status"] = json!("interrupted");
                    self.tell(state, &thread, "run.updated", run);
                }
            }
            "runtime-request.respond" | "thread.user-input.dismiss" => {
                let requests = &state.threads[&thread].requests;
                let asked = requests.iter().find(|r| r["id"] == command["requestId"]);
                let mut asked = asked.expect("a request").clone();
                asked["status"] = json!("resolved");
                self.tell(state, &thread, "runtime-request.updated", asked);
            }
            kind => panic!("no such command: {kind}"),
        }
        Ok(answer)
    }
}

async fn speak(shared: Arc<Shared>, mut ws: Socket) {
    let mut news = shared.news.subscribe();
    // The request that follows each thread, and the last event it knows.
    let mut follows: Vec<(String, String, u64)> = Vec::new();
    loop {
        tokio::select! {
            frame = receive(&mut ws) => {
                let Some(frame) = frame else { return };
                if frame["_tag"] != "Request" {
                    continue;
                }
                let id = frame["id"].as_str().expect("an id").to_owned();
                if frame["tag"] == "orchestration.subscribeThread" {
                    let thread = frame["payload"]["threadId"].as_str().expect("a thread");
                    let (snapshot, at) = {
                        let state = shared.state();
                        let held = &state.threads[thread];
                        let snapshot = json!({ "kind": "snapshot", "projection": {
                            "thread": held.about, "runs": held.runs, "messages": held.messages,
                            "runtimeRequests": held.requests, "turnItems": held.items
                        }});
                        (snapshot, state.at)
                    };
                    follows.push((id.clone(), thread.to_owned(), at));
                    send(&mut ws, chunk(&id, json!([snapshot]))).await;
                    continue;
                }
                let frame = match shared.call(&frame) {
                    Some(Ok(value)) => success(&id, value),
                    Some(Err(error)) => json!({ "_tag": "Exit", "requestId": id, "exit": {
                        "_tag": "Failure", "cause": [{ "_tag": "Fail", "error": error }]
                    }}),
                    None => continue,
                };
                send(&mut ws, frame).await;
            }
            Ok(news) = news.recv() => {
                for (id, thread, known) in &follows {
                    if *thread == news.thread && news.at > *known {
                        send(&mut ws, chunk(id, json!([news.item]))).await;
                    }
                }
            }
        }
    }
}
