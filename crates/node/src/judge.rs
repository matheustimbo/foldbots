//! The rule a model call passes before any byte of it goes upstream: its headers and its body,
//! read whole, against closed sets. What the rule allows, and why, is in the crate docs.

mod grammar;
mod json;

use std::borrow::Cow;
use std::collections::{BTreeSet, HashSet};
use std::sync::OnceLock;

use http::header::CONTENT_ENCODING;
use http::{HeaderMap, HeaderValue, Uri};

use crate::limits::MAX_MODEL_BODY;
use grammar::{BODY, CLIENT_TOOLS, CUSTOM_TOOL, Gate, REFUSED_NAMES, Shape, Table, Tags, Variant};
use json::{Broken, Json};

pub use json::{MAX_JSON_DEPTH, MAX_JSON_VALUES};

/// The only `anthropic-version` a model call may carry.
pub const API_VERSION: &str = "2023-06-01";

/// The `anthropic-beta` values a model call may carry under the default policy: features the
/// client uses or that change only how the model answers. Each server tool the policy opens
/// adds its own, [`ServerTool::betas`].
///
/// From the values the Messages API reference lists, and from those Claude Code 2.1.347 sends
/// (`claude-code-20250219`, `per-turn-control-2026-07-01`, `advanced-tool-use-2025-11-20`,
/// `effort-2025-11-24`) or holds for its OAuth sign-in and caching. `advanced-tool-use` turns
/// on deferred loading of the client's own tools; the server tool search it also allows is
/// refused by the tool rule unless opened.
pub const BETAS: &[&str] = &[
    "claude-code-20250219",
    "oauth-2025-04-20",
    "interleaved-thinking-2025-05-14",
    "context-management-2025-06-27",
    "context-1m-2025-08-07",
    "per-turn-control-2026-07-01",
    "mid-conversation-tool-changes-2026-07-01",
    "mid-conversation-output-config-2026-07-01",
    "mid-conversation-system-clear-at-2026-08-21",
    "thinking-token-count-2026-05-13",
    "thinking-display-updates-2026-08-18",
    "thinking-binding-controls-2026-08-01",
    "redact-thinking-2026-02-12",
    "advanced-tool-use-2025-11-20",
    "effort-2025-11-24",
    "task-budgets-2026-03-13",
    "output-128k-2025-02-19",
    "output-300k-2026-03-24",
    "model-context-window-exceeded-2025-08-26",
    "fast-mode-2026-02-01",
    "structured-outputs-2025-11-13",
    "structured-outputs-2025-12-15",
    "prompt-caching-scope-2026-01-05",
    "extended-cache-ttl-2025-04-11",
    "computer-use-2024-10-22",
    "computer-use-2025-01-24",
    "computer-use-2025-11-24",
];

/// The other `anthropic-beta` values the reference lists. They are refused like any unknown
/// value; a refusal names them in the log.
const REFUSED_BETAS: &[&str] = &[
    "mcp-client-2025-04-04",
    "mcp-client-2025-11-20",
    "mcp-client-2026-09-15",
    "mcp-client-2026-11-21",
    "mcp-tunnels-2026-06-22",
    "code-execution-2025-05-22",
    "files-api-2025-04-14",
    "dev-full-thinking-2025-05-14",
    "user-profiles-2026-03-24",
    "user-profiles-2026-08-18",
    "user-profiles-2026-09-04",
    "user-profiles-billing-2026-10-01",
    "advisor-tool-2026-03-01",
    "managed-agents-2026-04-01",
    "dreaming-2026-04-21",
    "server-side-fallback-2026-06-01",
    "server-side-fallback-2026-07-01",
    "fallback-credit-2026-06-01",
    "fallback-credit-2026-07-01",
    "agent-memory-2026-07-22",
    "compact-2026-01-12",
    "compact-2026-09-04",
    "inline-tools-2026-09-15",
    "message-threads-2026-08-12",
    "ce-plugins-2026-09-01",
    "ce-claude-code-managed-settings-2026-10-06",
    "ce-connectors-2026-09-16",
    "ce-project-tags-2026-10-09",
    "spend-limit-reads-2026-09-26",
    "telemetry-destinations-2026-08-11",
    "webhooks-2026-10-07",
    "admin-user-sign-out-2026-10-08",
    "admin-ip-allowlist-2026-10-22",
    "analytics-usage-cost-2026-08-24",
    "experimental-claude-tag-2026-10-21",
    "efs-2026-10-01",
    "platform-efs-attestation-2026-11-05",
    "google-managed-data-controls-2026-09-01",
];

/// A tool the model API runs on its own servers. The default policy opens none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ServerTool {
    /// Searches the web from the API's servers.
    WebSearch,
    /// Fetches a URL from the API's servers.
    WebFetch,
    /// Runs code in a container on the API's servers. The body still may not name a container
    /// or a file, so each call starts a fresh container.
    CodeExecution,
    /// Searches the tools of the request itself, on the API's servers.
    ToolSearch,
}

impl ServerTool {
    pub const ALL: [ServerTool; 4] = [
        Self::WebSearch,
        Self::WebFetch,
        Self::CodeExecution,
        Self::ToolSearch,
    ];

    /// The name the policy and the log know it by.
    pub fn name(self) -> &'static str {
        match self {
            Self::WebSearch => "web_search",
            Self::WebFetch => "web_fetch",
            Self::CodeExecution => "code_execution",
            Self::ToolSearch => "tool_search",
        }
    }

    /// Its tool types in `tools`.
    pub fn types(self) -> &'static [&'static str] {
        match self {
            Self::WebSearch => &[
                "web_search_20250305",
                "web_search_20260209",
                "web_search_20260318",
            ],
            Self::WebFetch => &[
                "web_fetch_20250910",
                "web_fetch_20260209",
                "web_fetch_20260309",
                "web_fetch_20260318",
            ],
            Self::CodeExecution => &[
                "code_execution_20250522",
                "code_execution_20250825",
                "code_execution_20260120",
                "code_execution_20260521",
            ],
            Self::ToolSearch => &[
                "tool_search_tool_bm25",
                "tool_search_tool_bm25_20251119",
                "tool_search_tool_regex",
                "tool_search_tool_regex_20251119",
            ],
        }
    }

    /// The `name` of its calls in a `server_tool_use` block.
    pub fn uses(self) -> &'static [&'static str] {
        match self {
            Self::WebSearch => &["web_search"],
            Self::WebFetch => &["web_fetch"],
            Self::CodeExecution => &[
                "code_execution",
                "bash_code_execution",
                "text_editor_code_execution",
            ],
            Self::ToolSearch => &["tool_search_tool_regex", "tool_search_tool_bm25"],
        }
    }

    /// The `anthropic-beta` values it needs, allowed while it is open.
    pub fn betas(self) -> &'static [&'static str] {
        match self {
            Self::WebSearch => &["web-search-2025-03-05"],
            Self::WebFetch => &[],
            Self::CodeExecution => &["code-execution-2025-05-22"],
            Self::ToolSearch => &["tool-search-tool-2025-10-19"],
        }
    }
}

/// What one bot's model calls may ask the API to do on its side. The default opens nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelPolicy {
    /// The server tools this bot's model calls may use. Opening one also allows its calls and
    /// results in the conversation, whole, and its beta values.
    pub server_tools: BTreeSet<ServerTool>,
}

impl ModelPolicy {
    fn opens(&self, tool: ServerTool) -> bool {
        self.server_tools.contains(&tool)
    }

    fn allows_beta(&self, value: &str) -> bool {
        BETAS.contains(&value)
            || self
                .server_tools
                .iter()
                .any(|tool| tool.betas().contains(&value))
    }
}

/// Why a model call was refused. The names come from the exit's own tables: a name it does not
/// know is `"unknown"`, so nothing the bot chose freely is ever logged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The body is not one strict JSON value: bad syntax, not UTF-8 (a byte-order mark, UTF-16),
    /// a lone surrogate, or anything but whitespace after the value.
    NotJson,
    /// An object holds the same key twice.
    DuplicateKey,
    /// Arrays and objects nest deeper than [`MAX_JSON_DEPTH`].
    TooDeep,
    /// The body holds more than [`MAX_JSON_VALUES`] values.
    TooManyValues,
    /// The body arrives with a `content-encoding`. The exit decodes none.
    ContentEncoding,
    /// A value has the wrong JSON kind for its place, such as a string where an array goes.
    Shape { place: &'static str },
    /// A field the place does not allow.
    Field {
        place: &'static str,
        name: &'static str,
    },
    /// A field the place needs is missing, such as a block's `type` or a tool's `input_schema`.
    Missing {
        place: &'static str,
        name: &'static str,
    },
    /// A `type` the place does not allow.
    Type {
        place: &'static str,
        name: &'static str,
    },
    /// A string value outside the place's closed set.
    Value {
        place: &'static str,
        name: &'static str,
    },
    /// A server tool the bot's policy does not open.
    ServerTool(ServerTool),
    /// A name that refers to a tool the body does not declare.
    ToolName { place: &'static str },
    /// An `anthropic-beta` value the policy does not allow.
    Beta { name: &'static str },
    /// An `anthropic-version` other than [`API_VERSION`], or more than one.
    Version,
    /// A query other than none or exactly [`QUERY`].
    Query,
}

/// The only query a model call may carry, as the provider's SDK sends it on its beta calls.
pub const QUERY: &str = "beta=true";

/// Judges a model call's query: none, or exactly [`QUERY`]. Returns what goes upstream, one of
/// the exit's own constants, so nothing else of the bot's target does.
pub(crate) fn query(uri: &Uri) -> Result<Option<&'static str>, Refusal> {
    match uri.query() {
        None => Ok(None),
        Some(QUERY) => Ok(Some(QUERY)),
        Some(_) => Err(Refusal::Query),
    }
}

impl From<Broken> for Refusal {
    fn from(broken: Broken) -> Self {
        match broken {
            Broken::NotJson => Self::NotJson,
            Broken::DuplicateKey => Self::DuplicateKey,
            Broken::TooDeep => Self::TooDeep,
            Broken::TooManyValues => Self::TooManyValues,
        }
    }
}

/// Judges a model call's headers. Returns the `anthropic-beta` header to send upstream: one
/// value, the allowed items in the order sent, or none.
pub(crate) fn headers(
    policy: &ModelPolicy,
    headers: &HeaderMap,
) -> Result<Option<HeaderValue>, Refusal> {
    if headers.contains_key(CONTENT_ENCODING) {
        return Err(Refusal::ContentEncoding);
    }
    let versions: Vec<&HeaderValue> = headers.get_all("anthropic-version").iter().collect();
    if versions.len() > 1
        || versions
            .iter()
            .any(|v| v.as_bytes() != API_VERSION.as_bytes())
    {
        return Err(Refusal::Version);
    }
    let mut kept: Vec<&str> = Vec::new();
    for value in headers.get_all("anthropic-beta") {
        let text = value
            .to_str()
            .map_err(|_| Refusal::Beta { name: "unknown" })?;
        for item in text.split(',') {
            let item = item.trim_matches([' ', '\t']);
            if !policy.allows_beta(item) {
                return Err(Refusal::Beta { name: known(item) });
            }
            kept.push(item);
        }
    }
    if kept.is_empty() {
        return Ok(None);
    }
    // Every kept item is one of the exit's own constants, so the joined value is a valid header.
    HeaderValue::from_str(&kept.join(","))
        .map(Some)
        .map_err(|_| Refusal::Beta { name: "unknown" })
}

/// Why a model call's body does not go upstream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    /// The rule refuses it: 403.
    Refused(Refusal),
    /// Written anew it would pass [`MAX_MODEL_BODY`]: 413, as for a body sent that large.
    TooLarge,
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

impl From<Broken> for Stop {
    fn from(broken: Broken) -> Self {
        Self::Refused(broken.into())
    }
}

/// What judging a body of `len` bytes may hold at most besides the body itself: the bytes the
/// exit reserves from the process's [`JUDGING_BUDGET`](crate::JUDGING_BUDGET) before it starts.
pub(crate) fn cost(len: usize) -> usize {
    json::cost(len, MAX_MODEL_BODY)
}

/// Judges a model call's body. Returns the bytes to send upstream in its place, the compact JSON
/// of what was judged, or `None` when the body is those bytes already.
pub(crate) fn body(policy: &ModelPolicy, bytes: &[u8]) -> Result<Option<Vec<u8>>, Stop> {
    let value = json::parse(bytes)?;
    let mut judge = Judge {
        policy,
        declared: HashSet::new(),
        references: Vec::new(),
    };
    judge.object(&BODY, &value)?;
    judge.references_are_declared()?;
    json::written(&value, bytes, MAX_MODEL_BODY).map_err(|json::TooLarge| Stop::TooLarge)
}

struct Judge<'a, 'v> {
    policy: &'a ModelPolicy,
    /// The names of the tools the body declares.
    declared: HashSet<&'v str>,
    /// Names that refer to a tool, and where.
    references: Vec<(&'static str, &'v str)>,
}

impl<'v> Judge<'_, 'v> {
    fn shape(
        &mut self,
        shape: &Shape,
        value: &'v Json<'v>,
        place: &'static str,
    ) -> Result<(), Refusal> {
        let wrong = Err(Refusal::Shape { place });
        match (shape, value) {
            (Shape::Data, _) | (_, Json::Null) => Ok(()),
            (Shape::Scalar, Json::Array(_) | Json::Object(_)) => wrong,
            (Shape::Scalar, _) => Ok(()),
            (Shape::OneOf(set), Json::String(text)) if set.contains(&text.as_ref()) => Ok(()),
            (Shape::OneOf(_), Json::String(text)) => Err(Refusal::Value {
                place,
                name: known(text),
            }),
            (Shape::OneOf(_), _) => wrong,
            (Shape::Text(_), Json::String(_)) => Ok(()),
            (Shape::Text(inner), _) => self.shape(inner, value, place),
            (Shape::ScalarOr(_), Json::Bool(_) | Json::Number(_) | Json::String(_)) => Ok(()),
            (Shape::ScalarOr(inner), _) => self.shape(inner, value, place),
            (Shape::List(inner), Json::Array(items)) => items
                .iter()
                .try_for_each(|item| self.shape(inner, item, place)),
            (Shape::List(_), _) => wrong,
            (Shape::Object(table), _) => self.object(table, value),
            (Shape::Tagged(tags), _) => self.tagged(tags, value),
            (Shape::Tool, _) => self.tool(value),
            (Shape::ToolName, Json::String(name)) => {
                self.references.push((place, name));
                Ok(())
            }
            (Shape::ToolName, _) => wrong,
        }
    }

    fn object(&mut self, table: &Table, value: &'v Json<'v>) -> Result<(), Refusal> {
        let Json::Object(entries) = value else {
            return Err(Refusal::Shape { place: table.place });
        };
        self.fields(table.place, table.fields, entries, false)
    }

    /// Judges each entry against `allowed`, and skips `type` when `tagged`.
    fn fields(
        &mut self,
        place: &'static str,
        allowed: &[(&'static str, Shape)],
        entries: &'v [(Cow<'v, str>, Json<'v>)],
        tagged: bool,
    ) -> Result<(), Refusal> {
        for (key, value) in entries {
            if tagged && key == "type" {
                continue;
            }
            let Some((_, shape)) = allowed.iter().find(|(name, _)| *name == key) else {
                return Err(Refusal::Field {
                    place,
                    name: known(key),
                });
            };
            self.shape(shape, value, place)?;
        }
        Ok(())
    }

    fn tagged(&mut self, tags: &Tags, value: &'v Json<'v>) -> Result<(), Refusal> {
        let place = tags.place;
        let tag = type_of(value, place)?;
        let Some(variant) = tags.variants.iter().find(|v| v.tag == tag) else {
            return Err(Refusal::Type {
                place,
                name: known(tag),
            });
        };
        self.variant(place, variant, value)
    }

    fn variant(
        &mut self,
        place: &'static str,
        variant: &Variant,
        value: &'v Json<'v>,
    ) -> Result<(), Refusal> {
        match variant.gate {
            Gate::Open => {}
            Gate::Server(tool) => return self.server(tool),
            Gate::ServerByName => {
                let name = value.get("name").and_then(Json::as_str).unwrap_or("");
                return match ServerTool::ALL
                    .into_iter()
                    .find(|t| t.uses().contains(&name))
                {
                    Some(tool) => self.server(tool),
                    None => Err(Refusal::Value {
                        place: "server_tool_use",
                        name: known(name),
                    }),
                };
            }
        }
        let Json::Object(entries) = value else {
            return Err(Refusal::Shape { place });
        };
        self.fields(place, variant.fields, entries, true)
    }

    fn server(&self, tool: ServerTool) -> Result<(), Refusal> {
        if self.policy.opens(tool) {
            Ok(())
        } else {
            Err(Refusal::ServerTool(tool))
        }
    }

    /// A tool is the client's when it has no type, or `custom`, and an input schema, or when its
    /// type is one the client runs. A server tool passes only while the policy opens it.
    fn tool(&mut self, value: &'v Json<'v>) -> Result<(), Refusal> {
        const PLACE: &str = "tools";
        if !matches!(value, Json::Object(_)) {
            return Err(Refusal::Shape { place: PLACE });
        }
        if is_custom(value) {
            self.object(&CUSTOM_TOOL, value)?;
            if !matches!(value.get("input_schema"), Some(Json::Object(_))) {
                return Err(Refusal::Missing {
                    place: PLACE,
                    name: "input_schema",
                });
            }
        } else if let Some(Json::String(kind)) = value.get("type") {
            if let Some(variant) = CLIENT_TOOLS.variants.iter().find(|v| v.tag == kind) {
                self.variant(PLACE, variant, value)?;
            } else if let Some(tool) = ServerTool::ALL
                .into_iter()
                .find(|t| t.types().contains(&kind.as_ref()))
            {
                self.server(tool)?;
            } else {
                return Err(Refusal::Type {
                    place: PLACE,
                    name: known(kind),
                });
            }
        } else {
            return Err(Refusal::Shape { place: PLACE });
        }
        if let Some(name) = value.get("name").and_then(Json::as_str) {
            self.declared.insert(name);
        }
        Ok(())
    }

    fn references_are_declared(&self) -> Result<(), Refusal> {
        match self
            .references
            .iter()
            .find(|(_, name)| !self.declared.contains(name))
        {
            Some((place, _)) => Err(Refusal::ToolName { place }),
            None => Ok(()),
        }
    }
}

fn is_custom(tool: &Json<'_>) -> bool {
    match tool.get("type") {
        None | Some(Json::Null) => true,
        Some(kind) => kind.as_str() == Some("custom"),
    }
}

/// The `type` of a tagged object.
fn type_of<'v>(value: &'v Json<'v>, place: &'static str) -> Result<&'v str, Refusal> {
    if !matches!(value, Json::Object(_)) {
        return Err(Refusal::Shape { place });
    }
    match value.get("type") {
        Some(Json::String(tag)) => Ok(tag),
        None | Some(Json::Null) => Err(Refusal::Missing {
            place,
            name: "type",
        }),
        Some(_) => Err(Refusal::Shape { place }),
    }
}

/// `name` as one of the exit's own strings when it knows it, or `"unknown"`.
fn known(name: &str) -> &'static str {
    vocabulary().get(name).copied().unwrap_or("unknown")
}

fn vocabulary() -> &'static HashSet<&'static str> {
    static WORDS: OnceLock<HashSet<&'static str>> = OnceLock::new();
    WORDS.get_or_init(|| {
        let mut words: HashSet<&'static str> = HashSet::new();
        words.extend(REFUSED_NAMES);
        words.extend(BETAS);
        words.extend(REFUSED_BETAS);
        for tool in ServerTool::ALL {
            words.extend(tool.types());
            words.extend(tool.uses());
            words.extend(tool.betas());
        }
        collect_table(&BODY, &mut words);
        collect_table(&CUSTOM_TOOL, &mut words);
        collect_tags(&CLIENT_TOOLS, &mut words);
        words
    })
}

fn collect_table(table: &Table, words: &mut HashSet<&'static str>) {
    collect_fields(table.fields, words);
}

fn collect_tags(tags: &Tags, words: &mut HashSet<&'static str>) {
    for variant in tags.variants {
        words.insert(variant.tag);
        collect_fields(variant.fields, words);
    }
}

fn collect_fields(fields: &[(&'static str, Shape)], words: &mut HashSet<&'static str>) {
    for (name, shape) in fields {
        words.insert(name);
        collect_shape(shape, words);
    }
}

fn collect_shape(shape: &Shape, words: &mut HashSet<&'static str>) {
    match shape {
        Shape::OneOf(set) => words.extend(set.iter()),
        Shape::Text(inner) | Shape::ScalarOr(inner) | Shape::List(inner) => {
            collect_shape(inner, words)
        }
        Shape::Object(table) => collect_table(table, words),
        Shape::Tagged(tags) => collect_tags(tags, words),
        Shape::Scalar | Shape::Data | Shape::Tool | Shape::ToolName => {}
    }
}

#[cfg(test)]
mod tests;
