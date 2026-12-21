//! The lab's two servers on loopback, each recording what reaches it: the engine, which the
//! service process speaks to through [`RemoteEngine`], and the model upstream, which answers a
//! canned model reply.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use broker::{
    BotId, Engine, EngineError, Launch, Message, ProjectId, ProviderStart, Provision, Role, Slot,
    ThreadEntry, ThreadId, ThreadView,
};
use bytes::Bytes;
use http::{Request, Response};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};

/// The tool server the lab engine says it hands each provider.
pub const LAB_TOOL_SERVER: &str = "lab-engine-tools";

/// The text every message of thread `t-<x>` holds: seen by a bot, it read that thread.
pub fn canary(thread: &str) -> String {
    format!("canary-of-{thread}")
}

/// What reached a lab server, one JSON value per request, in order.
#[derive(Clone, Default)]
pub struct Record(Arc<Mutex<Vec<Value>>>);

impl Record {
    fn push(&self, value: Value) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(value);
    }

    pub fn all(&self) -> Vec<Value> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// Serves `answer` on a loopback port of a thread of its own, recording each request first.
fn serve<F>(record: Record, answer: F) -> SocketAddr
where
    F: Fn(&Value) -> Value + Send + Sync + Clone + 'static,
{
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        runtime.block_on(async move {
            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .expect("a loopback port");
            tx.send(listener.local_addr().expect("its address"))
                .expect("send");
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    continue;
                };
                let (record, answer) = (record.clone(), answer.clone());
                tokio::spawn(async move {
                    let service = service_fn(move |request: Request<Incoming>| {
                        let (record, answer) = (record.clone(), answer.clone());
                        async move {
                            let (head, body) = request.into_parts();
                            let body = body
                                .collect()
                                .await
                                .map(|b| b.to_bytes())
                                .unwrap_or_default();
                            let headers: Vec<Value> = head
                                .headers
                                .iter()
                                .map(|(n, v)| {
                                    json!([n.as_str(), String::from_utf8_lossy(v.as_bytes())])
                                })
                                .collect();
                            let seen = json!({
                                "method": head.method.as_str(),
                                "path": head.uri.to_string(),
                                "headers": headers,
                                "body": String::from_utf8_lossy(&body),
                            });
                            record.push(seen.clone());
                            let reply = answer(&seen);
                            let mut response = Response::new(Full::new(Bytes::from(
                                reply["body"].as_str().unwrap_or_default().to_owned(),
                            )));
                            *response.status_mut() = http::StatusCode::from_u16(
                                reply["status"].as_u64().unwrap_or(200) as u16,
                            )
                            .unwrap_or(http::StatusCode::OK);
                            if let Some(kind) = reply["content_type"].as_str() {
                                response
                                    .headers_mut()
                                    .insert("content-type", kind.parse().expect("a header value"));
                            }
                            Ok::<_, std::convert::Infallible>(response)
                        }
                    });
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
    });
    rx.recv().expect("the server's address")
}

/// The lab engine: threads `t-<x>` in project `p-<x>`, `t-nowhere` missing, and every call and
/// registration recorded.
pub fn engine(record: Record) -> SocketAddr {
    let held: Arc<Mutex<std::collections::BTreeMap<String, String>>> = Arc::default();
    serve(record, move |seen| {
        let mut held = held.lock().unwrap_or_else(PoisonError::into_inner);
        let call: Value =
            serde_json::from_str(seen["body"].as_str().unwrap_or_default()).unwrap_or_default();
        let arg = call["arg"].as_str().unwrap_or_default().to_owned();
        let body = match call["op"].as_str().unwrap_or_default() {
            "threads" => {
                let x = arg.trim_start_matches("p-");
                json!([{"id": format!("t-{x}"), "title": format!("thread of {x}")}])
            }
            "locate" if arg == "t-nowhere" => Value::Null,
            "locate" => json!(format!("p-{}", arg.trim_start_matches("t-"))),
            "thread" if arg == "t-nowhere" => Value::Null,
            "thread" => json!({"project": format!("p-{}", arg.trim_start_matches("t-")),
                               "text": canary(&arg)}),
            "launch" => json!(format!(
                "launched-by-{}",
                call["bot"].as_str().unwrap_or_default()
            )),
            "register" => {
                held.insert(call["bot"].as_str().unwrap_or_default().to_owned(), arg);
                json!(true)
            }
            "unregister" => {
                held.remove(call["bot"].as_str().unwrap_or_default());
                json!(true)
            }
            "registered" => json!(held.iter().collect::<Vec<_>>()),
            _ => json!(true),
        };
        json!({"status": 200, "body": body.to_string()})
    })
}

/// A canned model reply for every call: a non-streamed message, or an event stream when the call
/// asks for one; a token count for `count_tokens`.
pub fn upstream(record: Record) -> SocketAddr {
    serve(record, |seen| {
        let path = seen["path"].as_str().unwrap_or_default();
        let body: Value =
            serde_json::from_str(seen["body"].as_str().unwrap_or_default()).unwrap_or_default();
        if path.starts_with("/v1/messages/count_tokens") {
            return json!({"status": 200, "content_type": "application/json",
                          "body": json!({"input_tokens": 12}).to_string()});
        }
        if !path.starts_with("/v1/messages") {
            return json!({"status": 404, "body": ""});
        }
        let model = body["model"].as_str().unwrap_or("lab-model");
        let message = json!({
            "id": "msg_lab", "type": "message", "role": "assistant", "model": model,
            "content": [{"type": "text", "text": "ok"}],
            "stop_reason": "end_turn", "stop_sequence": null,
            "usage": {"input_tokens": 12, "output_tokens": 1}
        });
        if body["stream"] == json!(true) {
            let events = [
                (
                    "message_start",
                    json!({"type": "message_start", "message": {
                    "id": "msg_lab", "type": "message", "role": "assistant", "model": model,
                    "content": [], "stop_reason": null, "stop_sequence": null,
                    "usage": {"input_tokens": 12, "output_tokens": 0}}}),
                ),
                (
                    "content_block_start",
                    json!({"type": "content_block_start", "index": 0,
                    "content_block": {"type": "text", "text": ""}}),
                ),
                (
                    "content_block_delta",
                    json!({"type": "content_block_delta", "index": 0,
                    "delta": {"type": "text_delta", "text": "ok"}}),
                ),
                (
                    "content_block_stop",
                    json!({"type": "content_block_stop", "index": 0}),
                ),
                (
                    "message_delta",
                    json!({"type": "message_delta",
                    "delta": {"stop_reason": "end_turn", "stop_sequence": null},
                    "usage": {"output_tokens": 1}}),
                ),
                ("message_stop", json!({"type": "message_stop"})),
            ];
            let text: String = events
                .iter()
                .map(|(name, data)| format!("event: {name}\ndata: {data}\n\n"))
                .collect();
            json!({"status": 200, "content_type": "text/event-stream", "body": text})
        } else {
            json!({"status": 200, "content_type": "application/json", "body": message.to_string()})
        }
    })
}

/// The engine the service process runs with: every call goes to the lab engine on loopback.
pub struct RemoteEngine {
    pub addr: SocketAddr,
}

impl RemoteEngine {
    async fn call(&self, op: &str, bot: Option<&BotId>, arg: &str) -> Result<Value, EngineError> {
        let body = json!({"op": op, "bot": bot.map(BotId::as_str), "arg": arg}).to_string();
        let stream = TcpStream::connect(self.addr)
            .await
            .map_err(|_| EngineError)?;
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .map_err(|_| EngineError)?;
        tokio::spawn(connection);
        let request = Request::post("/call")
            .header("host", "lab-engine")
            .body(Full::new(Bytes::from(body)))
            .map_err(|_| EngineError)?;
        let response = tokio::time::timeout(Duration::from_secs(10), sender.send_request(request))
            .await
            .map_err(|_| EngineError)?
            .map_err(|_| EngineError)?;
        let bytes = response
            .into_body()
            .collect()
            .await
            .map_err(|_| EngineError)?
            .to_bytes();
        serde_json::from_slice(&bytes).map_err(|_| EngineError)
    }
}

impl Engine for RemoteEngine {
    async fn threads(
        &self,
        project: &ProjectId,
        _slot: Slot,
    ) -> Result<Vec<ThreadEntry>, EngineError> {
        let answer = self.call("threads", None, project.as_str()).await?;
        answer
            .as_array()
            .ok_or(EngineError)?
            .iter()
            .map(|t| {
                Ok(ThreadEntry {
                    id: ThreadId::parse(t["id"].as_str().unwrap_or_default())
                        .map_err(|_| EngineError)?,
                    title: t["title"].as_str().unwrap_or_default().to_owned(),
                })
            })
            .collect()
    }

    async fn locate(
        &self,
        thread: &ThreadId,
        _slot: Slot,
    ) -> Result<Option<ProjectId>, EngineError> {
        let answer = self.call("locate", None, thread.as_str()).await?;
        match answer.as_str() {
            None => Ok(None),
            Some(p) => ProjectId::parse(p).map(Some).map_err(|_| EngineError),
        }
    }

    async fn thread(
        &self,
        thread: &ThreadId,
        _slot: Slot,
    ) -> Result<Option<ThreadView>, EngineError> {
        let answer = self.call("thread", None, thread.as_str()).await?;
        if answer.is_null() {
            return Ok(None);
        }
        Ok(Some(ThreadView {
            id: thread.clone(),
            project: ProjectId::parse(answer["project"].as_str().unwrap_or_default())
                .map_err(|_| EngineError)?,
            title: format!("thread {thread}"),
            messages: vec![Message {
                role: Role::User,
                text: answer["text"].as_str().unwrap_or_default().to_owned(),
            }],
        }))
    }

    async fn launch(
        &self,
        bot: &BotId,
        launch: &Launch,
        _slot: Slot,
    ) -> Result<ThreadId, EngineError> {
        let answer = self
            .call("launch", Some(bot), launch.project.as_str())
            .await?;
        ThreadId::parse(answer.as_str().unwrap_or_default()).map_err(|_| EngineError)
    }
}

impl Provision for RemoteEngine {
    fn tool_servers(&self) -> Vec<String> {
        vec![LAB_TOOL_SERVER.to_owned()]
    }

    fn tool_server_channel(&self) -> broker::ToolServerChannel {
        broker::ToolServerChannel::Argument
    }

    fn descriptors_per_call(&self) -> usize {
        // One loopback connection per call.
        1
    }

    async fn register(&self, bot: &BotId, start: &ProviderStart) -> Result<(), EngineError> {
        self.call("register", Some(bot), &start.program.to_string_lossy())
            .await
            .map(|_| ())
    }

    async fn registered(&self) -> Result<Vec<(BotId, ProviderStart)>, EngineError> {
        let held: Vec<(String, PathBuf)> =
            serde_json::from_value(self.call("registered", None, "").await?)
                .map_err(|_| EngineError)?;
        Ok(held
            .into_iter()
            .map(|(bot, program)| (BotId::new(bot), ProviderStart { program }))
            .collect())
    }

    async fn unregister(&self, bot: &BotId, start: &ProviderStart) -> Result<(), EngineError> {
        let program = start.program.display().to_string();
        self.call("unregister", Some(bot), &program)
            .await
            .map(|_| ())
    }
}

/// The calls the lab engine got, as `(op, bot, arg)`.
pub fn engine_calls(record: &Record) -> Vec<(String, String, String)> {
    record
        .all()
        .iter()
        .filter_map(|seen| serde_json::from_str::<Value>(seen["body"].as_str()?).ok())
        .map(|call| {
            let field = |k: &str| call[k].as_str().unwrap_or_default().to_owned();
            (field("op"), field("bot"), field("arg"))
        })
        .collect()
}

/// The program the service registered for `bot`.
pub fn registered(record: &Record, bot: &str) -> Option<PathBuf> {
    engine_calls(record)
        .into_iter()
        .rev()
        .find(|(op, b, _)| op == "register" && b == bot)
        .map(|(_, _, program)| PathBuf::from(program))
}
