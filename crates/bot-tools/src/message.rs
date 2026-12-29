//! The JSON-RPC messages of MCP that a bot's provider and a giver of tools exchange.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The protocol versions served, newest first. The subset that is served reads the same in each.
pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];

/// The answer to every message that is not served.
pub const REFUSED: &str =
    r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"refused"}}"#;

/// The result of every refused tool call.
const TOOL_REFUSED: &str = "refused";

/// The longest JSON-RPC id that is taken back, in bytes.
const MAX_ID: usize = 128;

/// A JSON-RPC id: the bot's, sent back as it came.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Id {
    Number(i64),
    Text(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    jsonrpc: String,
    /// Absent on a notification. A `null` id is refused, not read as absent.
    #[serde(default, deserialize_with = "present")]
    pub id: Option<Id>,
    pub method: String,
    #[serde(default)]
    pub params: Option<Value>,
}

impl Message {
    /// One JSON-RPC 2.0 object with a bounded id. A batch, a reply, or anything else is `None`.
    pub fn read(bytes: &[u8]) -> Option<Message> {
        let message: Message = serde_json::from_slice(bytes).ok()?;
        let id_ok = match &message.id {
            Some(Id::Text(text)) => text.len() <= MAX_ID,
            _ => true,
        };
        (message.jsonrpc == "2.0" && id_ok).then_some(message)
    }
}

/// An id that is there: `null` does not read as one.
fn present<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Id>, D::Error> {
    Id::deserialize(deserializer).map(Some)
}

/// What a `tools/call` asks for.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallParams {
    pub name: String,
    #[serde(default)]
    pub arguments: Option<Value>,
    #[serde(default, rename = "_meta")]
    _meta: Option<Value>,
}

/// The result of an `initialize`: the version the client asked for when it is served, else the newest. The provider
/// gives `told` to the bot before anything else, as what the server says of itself.
pub fn initialize(params: Option<&Value>, name: &str, told: &str) -> Value {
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
        "serverInfo": { "name": name, "version": env!("CARGO_PKG_VERSION") },
        "instructions": told,
    })
}

/// A tool as `tools/list` has it.
pub fn tool(name: &str, description: &str, schema: Value) -> Value {
    json!({ "name": name, "description": description, "inputSchema": schema })
}

/// The result of a tool call, or of a refused one.
pub fn tool_result(value: Option<Value>) -> Value {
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

pub fn envelope(id: &Id, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}
