//! A lab node: a configuration of bots with their places made, a lab engine that records what
//! reaches it, and a client that speaks to an exit as a bot does.

#![allow(dead_code, clippy::unwrap_used)]

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use broker::{
    BotId, Engine, EngineError, Launch, ProjectId, ProviderStart, Provision, Slot, ThreadEntry,
    ThreadId, ThreadView,
};
use bytes::Bytes;
use http::Request;
use http_body_util::{BodyExt, Full};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use tokio::net::UnixStream;

pub use service::config::Config;

/// The tool server the lab engine hands each provider.
pub const LAB_SERVER: &str = "lab-engine-tools";

/// What reached the lab engine: each call, with the bot it was made for when the port names one.
#[derive(Clone, Default)]
pub struct Seen(Arc<Mutex<Vec<String>>>);

impl Seen {
    pub fn push(&self, line: String) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(line);
    }
    pub fn all(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// An engine with one thread per project, `t-<project>`, whose message names the project, and
/// that records every call. `refuse` names bots whose registration fails.
#[derive(Clone, Default)]
pub struct LabEngine {
    pub seen: Seen,
    pub registered: Arc<Mutex<HashMap<String, PathBuf>>>,
    pub refuse: Vec<String>,
    /// How long each engine call takes.
    pub delay: Duration,
    /// Projects whose next thread read panics in the engine, once each.
    pub panic_once: Arc<Mutex<Vec<String>>>,
}

impl LabEngine {
    pub fn registered(&self) -> HashMap<String, PathBuf> {
        self.registered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Engine for LabEngine {
    async fn threads(
        &self,
        project: &ProjectId,
        _slot: Slot,
    ) -> Result<Vec<ThreadEntry>, EngineError> {
        self.seen.push(format!("threads {project}"));
        tokio::time::sleep(self.delay).await;
        Ok(vec![ThreadEntry {
            id: ThreadId::parse(&format!("t-{project}")).unwrap(),
            title: format!("thread of {project}"),
        }])
    }

    async fn locate(
        &self,
        thread: &ThreadId,
        _slot: Slot,
    ) -> Result<Option<ProjectId>, EngineError> {
        self.seen.push(format!("locate {thread}"));
        tokio::time::sleep(self.delay).await;
        Ok(thread
            .as_str()
            .strip_prefix("t-")
            .and_then(|p| ProjectId::parse(p).ok()))
    }

    async fn thread(
        &self,
        thread: &ThreadId,
        _slot: Slot,
    ) -> Result<Option<ThreadView>, EngineError> {
        self.seen.push(format!("thread {thread}"));
        let Some(project) = thread.as_str().strip_prefix("t-") else {
            return Ok(None);
        };
        let panics = {
            let mut once = self
                .panic_once
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let found = once.iter().position(|p| p == project);
            found.map(|i| once.remove(i)).is_some()
        };
        assert!(!panics, "the lab engine panics reading {thread}");
        Ok(Some(ThreadView {
            id: thread.clone(),
            project: ProjectId::parse(project).unwrap(),
            title: format!("thread of {project}"),
            messages: vec![broker::Message {
                role: broker::Role::User,
                text: format!("secret of {project}"),
            }],
        }))
    }

    async fn launch(
        &self,
        bot: &BotId,
        launch: &Launch,
        _slot: Slot,
    ) -> Result<ThreadId, EngineError> {
        self.seen.push(format!("launch {bot} {}", launch.project));
        Ok(ThreadId::parse(&format!("launched-by-{bot}")).unwrap())
    }
}

impl Provision for LabEngine {
    fn tool_servers(&self) -> Vec<String> {
        vec![LAB_SERVER.to_owned()]
    }

    async fn register(&self, bot: &BotId, start: &ProviderStart) -> Result<(), EngineError> {
        self.seen.push(format!("register {bot}"));
        if self.refuse.iter().any(|b| b == bot.as_str()) {
            return Err(EngineError);
        }
        self.registered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(bot.as_str().to_owned(), start.program.clone());
        Ok(())
    }
}

pub struct Lab {
    _dir: tempfile::TempDir,
    pub root: PathBuf,
}

pub fn private(path: &Path) {
    std::fs::create_dir_all(path).unwrap();
    std::fs::set_permissions(path, PermissionsExt::from_mode(0o700)).unwrap();
}

impl Lab {
    pub fn new() -> Lab {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        private(&root.join("run"));
        private(&root.join("exits"));
        std::fs::write(root.join("key"), "lab-key-not-a-credential\n").unwrap();
        std::fs::set_permissions(root.join("key"), PermissionsExt::from_mode(0o600)).unwrap();
        let lab = Lab { _dir: dir, root };
        lab.policy(1, &["a", "b"]);
        lab
    }

    /// Each bot reads and launches in its own project, `p-<bot>`, and nothing else.
    pub fn policy(&self, revision: u64, bots: &[&str]) {
        let bots: serde_json::Map<String, Value> = bots
            .iter()
            .map(|b| {
                (
                    (*b).to_owned(),
                    json!({"launch_budget": 1,
                    "projects": {format!("p-{b}"): ["read", "launch"]}}),
                )
            })
            .collect();
        let policy = json!({"format": 1, "revision": revision, "bots": bots});
        std::fs::write(self.root.join("policy.json"), policy.to_string()).unwrap();
    }

    pub fn bot(&self, id: &str) -> Value {
        let at = |what: &str| self.root.join(format!("{id}-{what}"));
        for what in ["project", "state", "home"] {
            std::fs::create_dir_all(at(what)).unwrap();
        }
        private(&at("private"));
        json!({
            "id": id,
            "provider": "claude-code",
            "socket_dir": self.root.join("exits").join(id),
            "launch": {
                "project": at("project"),
                "private": at("private"),
                "state": at("state"),
                "home": at("home"),
                "provider": "/usr/bin/true",
                "tools": {"bwrap": "/usr/bin/true", "gitfilter": "/usr/bin/true",
                          "entry": "/usr/bin/true", "git": "/usr/bin/git",
                          "fusermount": "/usr/bin/true"},
            },
        })
    }

    pub fn file(&self, bots: Vec<Value>, upstream: &str) -> Value {
        json!({
            "format": 1,
            "run": self.root.join("run"),
            "launcher": "/usr/bin/true",
            "policy": self.root.join("policy.json"),
            "upstream": {"origin": upstream, "credential": self.root.join("key"),
                         "kind": "x-api-key"},
            "bots": bots,
        })
    }

    pub fn config(&self, file: &Value) -> Config {
        let path = self.root.join("node.json");
        std::fs::write(&path, file.to_string()).unwrap();
        std::fs::set_permissions(&path, PermissionsExt::from_mode(0o600)).unwrap();
        Config::load(&path).unwrap()
    }

    pub fn socket(&self, bot: &str) -> PathBuf {
        self.root.join("exits").join(bot).join(node::SOCKET_NAME)
    }
}

/// What came back for one request.
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub body: String,
}

/// Sends `request` on `socket`, as a bot's provider does through its jail.
pub async fn send(socket: &Path, request: Request<Full<Bytes>>) -> Answer {
    let stream = UnixStream::connect(socket).await.unwrap();
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .unwrap();
    tokio::spawn(connection);
    let response = tokio::time::timeout(Duration::from_secs(30), sender.send_request(request))
        .await
        .expect("an answer within 30 s")
        .unwrap();
    let status = response.status().as_u16();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    Answer {
        status,
        body: String::from_utf8_lossy(&body).into_owned(),
    }
}

/// A `tools/call` on `socket`, with `headers` added and at `path`.
pub async fn tool_at(
    socket: &Path,
    path: &str,
    headers: &[(&str, &str)],
    name: &str,
    arguments: Value,
) -> Answer {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                      "params": {"name": name, "arguments": arguments}});
    let mut request = Request::post(path)
        .header("host", "localhost")
        .header("content-type", "application/json")
        .header("accept", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    send(
        socket,
        request
            .body(Full::new(Bytes::from(body.to_string())))
            .unwrap(),
    )
    .await
}

pub async fn tool(socket: &Path, name: &str, arguments: Value) -> Answer {
    tool_at(socket, "/mcp", &[], name, arguments).await
}

/// The JSON-RPC result's text, or `refused`.
pub fn text(answer: &Answer) -> String {
    let message: Value = serde_json::from_str(&answer.body).unwrap_or(Value::Null);
    message["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}
