//! The wire: the subset of MCP's Streamable HTTP transport a bot's provider speaks, over the
//! exit's `/mcp` route.
//!
//! Served: `POST` of one JSON-RPC message, either `initialize`, `ping`, `tools/list` and
//! `tools/call` requests, or the `notifications/initialized` and `notifications/cancelled`
//! notifications. No session is issued and none is read. `GET` and `DELETE` get 405, as the spec
//! asks of a server with no stream to offer and no session to end. Every other message gets
//! [`REFUSED`], the same bytes each time.

use std::error::Error;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use bytes::Bytes;
use http::header::{ACCEPT, ALLOW, CACHE_CONTROL, CONTENT_TYPE};
use http::{HeaderMap, Method, Request, Response, StatusCode};
use http_body_util::BodyExt;
use hyper::body::{Body, Frame};
use node::{BotId, ExitBody, ToolsEndpoint, body};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at};

use crate::engine::Engine;
use crate::gate::Broker;
use crate::git::Git;
use crate::log::{Asked, Reason, Verdict};
use crate::tools::{self, Unparsed};

/// The protocol versions this broker speaks, newest first. The subset it serves reads the same
/// in each.
pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];

/// The answer to every message the wire does not serve, with status 400.
pub const REFUSED: &str =
    r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"refused"}}"#;

/// The result of every refused tool call.
const TOOL_REFUSED: &str = "refused";

/// The longest JSON-RPC id the wire takes back, in bytes.
const MAX_ID: usize = 128;

const KEEP_ALIVE: &[u8] = b": keep-alive\n\n";

/// A JSON-RPC id: the bot's, sent back as it came.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum Id {
    Number(i64),
    Text(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Message {
    jsonrpc: String,
    /// Absent on a notification. A `null` id is refused, not read as absent.
    #[serde(default, deserialize_with = "present")]
    id: Option<Id>,
    method: String,
    #[serde(default)]
    params: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CallParams {
    name: String,
    #[serde(default)]
    arguments: Option<Value>,
    #[serde(default, rename = "_meta")]
    _meta: Option<Value>,
}

impl<E: Engine, G: Git> ToolsEndpoint for Broker<E, G> {
    fn call(
        &self,
        bot: &BotId,
        request: Request<Bytes>,
    ) -> impl Future<Output = Response<ExitBody>> + Send {
        let broker = self.clone();
        let bot = bot.clone();
        async move { broker.answer(bot, request).await }
    }
}

impl<E: Engine, G: Git> Broker<E, G> {
    async fn answer(&self, bot: BotId, request: Request<Bytes>) -> Response<ExitBody> {
        let (parts, bytes) = request.into_parts();
        if parts.method != Method::POST {
            self.note(&bot, Asked::Other, Verdict::Refused(Reason::Wire));
            let mut answer = Response::new(body(Bytes::new()));
            *answer.status_mut() = StatusCode::METHOD_NOT_ALLOWED;
            answer
                .headers_mut()
                .insert(ALLOW, http::HeaderValue::from_static("POST"));
            return answer;
        }
        let Some(message) = read(&parts.headers, &bytes) else {
            return self.refuse(&bot);
        };
        let streams = accepts_stream(&parts.headers);
        match (message.id, message.method.as_str()) {
            (None, "notifications/initialized" | "notifications/cancelled") => {
                self.note(&bot, Asked::Notification, Verdict::Allowed);
                let mut answer = Response::new(body(Bytes::new()));
                *answer.status_mut() = StatusCode::ACCEPTED;
                answer
            }
            (Some(id), "initialize") => {
                self.note(&bot, Asked::Initialize, Verdict::Allowed);
                json_answer(&id, initialize(message.params.as_ref()))
            }
            (Some(id), "ping") => {
                self.note(&bot, Asked::Ping, Verdict::Allowed);
                json_answer(&id, json!({}))
            }
            (Some(id), "tools/list") => {
                self.note(&bot, Asked::ToolList, Verdict::Allowed);
                json_answer(&id, tools::list())
            }
            (Some(id), "tools/call") => self.tool_call(bot, id, message.params, streams).await,
            _ => self.refuse(&bot),
        }
    }

    async fn tool_call(
        &self,
        bot: BotId,
        id: Id,
        params: Option<Value>,
        streams: bool,
    ) -> Response<ExitBody> {
        let parsed = params
            .and_then(|params| serde_json::from_value::<CallParams>(params).ok())
            .ok_or(Unparsed::NotATool)
            .and_then(|params| tools::parse(&params.name, params.arguments));
        // A call that does not parse is refused in the same framing as one the gate refuses, so
        // the framing tells nothing of the reason.
        let call = match parsed {
            Ok(call) => Some(call),
            Err(unparsed) => {
                let (asked, reason) = match unparsed {
                    Unparsed::NotATool => (Asked::UnknownTool, Reason::NotATool),
                    Unparsed::BadArguments(op) => (Asked::Tool(op), Reason::BadArguments),
                };
                self.note(&bot, asked, Verdict::Refused(reason));
                None
            }
        };
        let broker = self.clone();
        let result = async move {
            let value = match call {
                Some(call) => broker.run(&bot, call).await,
                None => None,
            };
            tool_result(value)
        };
        if !streams {
            return json_answer(&id, result.await);
        }
        // The answer is an event stream: keep-alives while the call runs, then the result. When
        // the bot hangs up, hyper drops the body at the next write, and the call with it.
        let message = async move {
            let line = serde_json::to_string(&envelope(&id, result.await)).unwrap_or_default();
            Bytes::from(format!("event: message\ndata: {line}\n\n"))
        };
        let period = self.0.timing.keep_alive;
        let mut tick = interval_at(Instant::now() + period, period);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let stream = Streamed {
            message: Some(Box::pin(message)),
            tick,
        };
        let mut answer = Response::new(stream.boxed_unsync());
        let headers = answer.headers_mut();
        headers.insert(
            CONTENT_TYPE,
            http::HeaderValue::from_static("text/event-stream"),
        );
        headers.insert(CACHE_CONTROL, http::HeaderValue::from_static("no-cache"));
        answer
    }

    fn refuse(&self, bot: &BotId) -> Response<ExitBody> {
        self.note(bot, Asked::Other, Verdict::Refused(Reason::Wire));
        let mut answer = Response::new(body(REFUSED));
        *answer.status_mut() = StatusCode::BAD_REQUEST;
        answer.headers_mut().insert(CONTENT_TYPE, json_type());
        answer
    }
}

/// An id that is there: `null` does not read as one.
fn present<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Id>, D::Error> {
    Id::deserialize(deserializer).map(Some)
}

/// One JSON-RPC message the wire may serve, or `None`. The body must fit
/// [`node::MAX_TOOLS_BODY`], every content type header must be JSON, a protocol version header
/// must name a version this broker speaks, and the message must be one JSON-RPC 2.0 object with a
/// bounded id. A batch, a reply, or anything else is `None`.
fn read(headers: &HeaderMap, bytes: &[u8]) -> Option<Message> {
    let mut types = headers.get_all(CONTENT_TYPE).iter().peekable();
    let json = types.peek().is_some()
        && types.all(|v| {
            v.to_str()
                .ok()
                .and_then(|v| v.split(';').next())
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"))
        });
    let version_ok = headers.get_all("mcp-protocol-version").iter().all(|v| {
        PROTOCOL_VERSIONS
            .iter()
            .any(|known| v.as_bytes() == known.as_bytes())
    });
    if !json || !version_ok || bytes.len() > node::MAX_TOOLS_BODY {
        return None;
    }
    let message: Message = serde_json::from_slice(bytes).ok()?;
    let id_ok = match &message.id {
        Some(Id::Text(text)) => text.len() <= MAX_ID,
        _ => true,
    };
    (message.jsonrpc == "2.0" && id_ok).then_some(message)
}

fn accepts_stream(headers: &HeaderMap) -> bool {
    headers
        .get_all(ACCEPT)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|v| {
            v.split(';')
                .next()
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("text/event-stream"))
        })
}

/// The version the client asked for when this broker speaks it, else the newest it speaks.
fn initialize(params: Option<&Value>) -> Value {
    let asked = params
        .and_then(|p| p.get("protocolVersion"))
        .and_then(Value::as_str);
    let version = PROTOCOL_VERSIONS
        .iter()
        .find(|known| Some(**known) == asked)
        .unwrap_or(&PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": "foldbots-broker", "version": env!("CARGO_PKG_VERSION") },
    })
}

fn tool_result(value: Option<Value>) -> Value {
    match value {
        Some(value) => json!({
            "content": [{ "type": "text", "text": value.to_string() }],
            "isError": false,
        }),
        None => json!({
            "content": [{ "type": "text", "text": TOOL_REFUSED }],
            "isError": true,
        }),
    }
}

fn envelope(id: &Id, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn json_answer(id: &Id, result: Value) -> Response<ExitBody> {
    let bytes = serde_json::to_vec(&envelope(id, result)).unwrap_or_default();
    let mut answer = Response::new(body(bytes));
    answer.headers_mut().insert(CONTENT_TYPE, json_type());
    answer
}

fn json_type() -> http::HeaderValue {
    http::HeaderValue::from_static("application/json")
}

/// An event stream that sends a keep-alive comment each tick until its message is ready, then
/// the message, then ends. Dropping it drops the message's future.
struct Streamed {
    message: Option<Pin<Box<dyn Future<Output = Bytes> + Send>>>,
    tick: Interval,
}

impl Body for Streamed {
    type Data = Bytes;
    type Error = Box<dyn Error + Send + Sync>;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        let this = &mut *self;
        let Some(message) = this.message.as_mut() else {
            return Poll::Ready(None);
        };
        if let Poll::Ready(bytes) = message.as_mut().poll(cx) {
            this.message = None;
            return Poll::Ready(Some(Ok(Frame::data(bytes))));
        }
        if this.tick.poll_tick(cx).is_ready() {
            return Poll::Ready(Some(Ok(Frame::data(Bytes::from_static(KEEP_ALIVE)))));
        }
        Poll::Pending
    }
}
