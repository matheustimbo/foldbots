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
use grammar::{
    BODY, CLIENT_TOOLS, CUSTOM_TOOL, Gate, REFUSED_NAMES, SERVER_TOOL_NAMES, SERVER_TOOLS, Shape,
    Table, Tags, Variant,
};
use json::{Broken, Json};

pub use json::{MAX_JSON_DEPTH, MAX_JSON_VALUES};

/// The only `anthropic-version` a model call may carry.
pub const API_VERSION: &str = "2023-06-01";

/// The `anthropic-beta` values a model call may carry under the default policy: features the
/// client uses or that change only how the model answers. Each server tool the policy opens
/// adds its own, [`ServerTool::betas`].
///
/// A beta and the field it turns on are allowed together or not at all. Each value, what it
/// pairs with in the body, and its source: the saved reference pages, or, for the four the
/// reference never names, the `anthropic-beta` header of Claude Code 2.1.347's captured calls,
/// where the pairing is inferred.
///
/// - `claude-code-20250219` (capture): none; it names the client.
/// - `interleaved-thinking-2025-05-14`: `thinking` between tool calls.
/// - `context-management-2025-06-27`: `context_management`.
/// - `context-1m-2025-08-07`, `output-128k-2025-02-19`, `output-300k-2026-03-24`: none; the
///   size of the context or of the answer.
/// - `per-turn-control-2026-07-01` (capture): a message of `role` `system`, as Claude Code sends
///   it.
/// - `mid-conversation-tool-changes-2026-07-01`: `tool_addition` and `tool_removal` blocks.
/// - `mid-conversation-output-config-2026-07-01`: a message's `output_config`.
/// - `mid-conversation-system-clear-at-2026-08-21`: a message's `clear_at`.
/// - `thinking-token-count-2026-05-13`, `model-context-window-exceeded-2025-08-26`,
///   `token-efficient-tools-2025-02-19`: none; the shape of the answer.
/// - `thinking-display-updates-2026-08-18`: `thinking.display`.
/// - `thinking-binding-controls-2026-08-01`: `thinking.block_binding`.
/// - `advanced-tool-use-2025-11-20` (capture): a tool's `defer_loading`, `input_examples` and
///   `allowed_callers`, and `tool_reference` blocks.
/// - `effort-2025-11-24` (capture): `output_config.effort`.
/// - `task-budgets-2026-03-13`: `output_config.task_budget`.
/// - `fast-mode-2026-02-01`: `speed`.
/// - `structured-outputs-2025-11-13`: `output_format`, `output_config.format` and a tool's
///   `strict`.
/// - `fine-grained-tool-streaming-2025-05-14`: a custom tool's `eager_input_streaming`; it
///   changes only how a tool's input streams back.
/// - `computer-use-2024-10-22`, `computer-use-2025-01-24`, `computer-use-2025-11-24`: the
///   `computer_*` tool types.
///
/// `cache_control.ttl` pairs with no beta: the reference lists it in the body as it is.
pub const BETAS: &[&str] = &[
    "claude-code-20250219",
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
    "advanced-tool-use-2025-11-20",
    "effort-2025-11-24",
    "task-budgets-2026-03-13",
    "output-128k-2025-02-19",
    "output-300k-2026-03-24",
    "model-context-window-exceeded-2025-08-26",
    "fast-mode-2026-02-01",
    "structured-outputs-2025-11-13",
    "fine-grained-tool-streaming-2025-05-14",
    "token-efficient-tools-2025-02-19",
    "computer-use-2024-10-22",
    "computer-use-2025-01-24",
    "computer-use-2025-11-24",
];

/// The `anthropic-beta` value a call with a Claude account's access token carries.
pub(crate) const LOGIN_BETA: &str = "oauth-2025-04-20";

/// `anthropic-beta` values the exit knows and refuses like any unknown value; a refusal names
/// them in the log.
const REFUSED_BETAS: &[&str] = &[
    // The other values the reference lists.
    "mcp-client-2025-04-04",
    "mcp-client-2025-11-20",
    "mcp-client-2026-09-15",
    "mcp-client-2026-11-21",
    "mcp-tunnels-2026-06-22",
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
    // Its field, a tool given by its definition in `messages`, is refused.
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
    // Its field, `cache_control.scope`, is in neither the reference nor what Claude Code sends.
    "prompt-caching-scope-2026-01-05",
    // Goes with the access token of a Claude account, so it passes only on an exit whose bot
    // holds one (`UpstreamAuth::ClaudeLogin`): Claude Code 2.1.354 sends it with every such call.
    LOGIN_BETA,
    // Only Claude Code 2.1.347's binary names these, and no captured call sends them; no
    // reference says what they do on the API's side. Refused until a real session shows the
    // provider needs them.
    "extended-cache-ttl-2025-04-11",
    "redact-thinking-2026-02-12",
    "structured-outputs-2025-12-15",
    "cache-diagnosis-2026-04-07",
    "thinking-resumption-2026-07-17",
    "context-hint-2026-04-09",
    "afk-mode-2026-01-31",
    "request-tags-2026-08-21",
    "claude-code-side-query-2026-09-29",
    "tool-provenance-2026-10-26",
    "web-search-results-only-2026-11-15",
    "tool-call-token-2026-12-09",
    "mid-conversation-system-2026-04-07",
    "subagent-review-2026-11-17",
    "dangerous-tool-use-classifier-tool-calls-2026-11-23",
];

/// A tool the model API runs on its own servers. The default policy opens none.
///
/// Opening one allows its entry in `tools`, its calls and results in the conversation, and its
/// beta values, each judged field by field. Whatever is opened, no block may name a file or a
/// container, and no image or document source may name content by address; a web fetch call's
/// own input carries the URL it fetches, by design. A caller or `allowed_callers` may name code
/// execution only while code execution is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ServerTool {
    /// Searches the web from the API's servers. Opening it gives up the containment the exit
    /// exists for: a bot can put the owner's data in a search query, which leaves for a search
    /// engine. From `web_search_20260209` on, the API also runs code to filter results unless
    /// the entry's `allowed_callers` is `["direct"]`, which the exit requires while code
    /// execution is shut.
    WebSearch,
    /// Fetches a URL from the API's servers. Opening it gives up the containment the exit exists
    /// for: a bot can put the owner's data in a URL, which reaches whoever serves it. Code
    /// filtering as for web search.
    WebFetch,
    /// Runs code in a container on the API's servers. No file id or container is ever allowed,
    /// so each call starts a fresh container.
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

    /// The `anthropic-beta` values its tool types pair with, allowed while it is open: the
    /// opt-ins of `web_search_20250305`, `web_fetch_20250910`, `code_execution_20250522` and the
    /// tool search tool. The later versions need none.
    pub fn betas(self) -> &'static [&'static str] {
        match self {
            Self::WebSearch => &["web-search-2025-03-05"],
            Self::WebFetch => &["web-fetch-2025-09-10"],
            Self::CodeExecution => &["code-execution-2025-05-22"],
            Self::ToolSearch => &["tool-search-tool-2025-10-19"],
        }
    }
}

/// What one bot's model calls may ask the API to do on its side. The default opens nothing.
///
/// Opening web search or web fetch gives up the containment the exit exists for: a bot can put
/// the owner's data in a search query or a URL, and the API sends it out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelPolicy {
    /// The server tools this bot's model calls may use. Opening one also allows its calls and
    /// results in the conversation and its beta values, each judged field by field.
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
    /// The call does not carry the owner's current Claude login, with
    /// [`UpstreamAuth::ClaudeLogin`](crate::UpstreamAuth::ClaudeLogin).
    Login(LoginRefusal),
}

/// Why a model call of a bot that uses the owner's own Claude login was refused. The bot's provider
/// shows [`LoginRefusal::sentence`] in the conversation, so it says what the owner can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginRefusal {
    /// The call's `authorization` is not the token the login holds now: none, another one, or the
    /// one the bot started with, which the owner's Claude Code has renewed since.
    NotCurrent,
    /// The login itself says its token no longer works. The owner's Claude Code renews it when it
    /// is used.
    Expired,
    /// There is no login to compare with: the owner signed out, or its file is refused.
    Unreadable,
}

impl LoginRefusal {
    pub fn sentence(self) -> &'static str {
        match self {
            Self::NotCurrent => {
                "This session no longer has the current Claude login of this computer. Stop the \
                 session and send your message again: a new session takes the current login."
            }
            Self::Expired => {
                "The Claude login of this computer has expired. Open Claude Code on this computer, \
                 outside this bot, and send it any message: that renews the login. Then stop this \
                 session and send your message again."
            }
            Self::Unreadable => {
                "The Claude login of this computer cannot be read. Open Claude Code on this \
                 computer, outside this bot, and sign in. Then stop this session and send your \
                 message again."
            }
        }
    }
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
///
/// `credential` holds the values that go with how the call is paid for, beside the policy's
/// ([`Upstream::betas`](crate::Upstream)).
pub(crate) fn headers(
    policy: &ModelPolicy,
    credential: &[&str],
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
            if !policy.allows_beta(item) && !credential.contains(&item) {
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
    /// Names that refer to a tool, where, and whether the name may outlive its tool.
    references: Vec<(&'static str, &'v str, bool)>,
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
            (Shape::Data, _) | (Shape::Nullable(_), Json::Null) => Ok(()),
            (Shape::Nullable(inner), _) => self.shape(inner, value, place),
            (_, Json::Null) => wrong,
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
            (Shape::ListOr(item, _), Json::Array(items)) => items
                .iter()
                .try_for_each(|entry| self.shape(item, entry, place)),
            (Shape::ListOr(_, other), _) => self.shape(other, value, place),
            (Shape::Gated(names), Json::String(text)) => {
                match names.iter().find(|(name, _)| *name == text.as_ref()) {
                    Some((_, gate)) => self.gate(*gate, value),
                    None => Err(Refusal::Value {
                        place,
                        name: known(text),
                    }),
                }
            }
            (Shape::Gated(_), _) => wrong,
            (Shape::Object(table), _) => self.object(table, value),
            (Shape::Tagged(tags), _) => self.tagged(tags, value),
            (Shape::Tool, _) => self.tool(value),
            (Shape::Declared, Json::String(name)) => {
                self.references.push((place, name, false));
                Ok(())
            }
            (Shape::Reference, Json::String(name)) => {
                self.references.push((place, name, true));
                Ok(())
            }
            (Shape::Declared | Shape::Reference, _) => wrong,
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
        self.gate(variant.gate, value)?;
        let Json::Object(entries) = value else {
            return Err(Refusal::Shape { place });
        };
        self.fields(place, variant.fields, entries, true)?;
        // Without code execution opened, a web tool that would filter its results by running
        // code must name `direct` as its only caller, exactly once.
        let direct_only = matches!(
            value.get("allowed_callers"),
            Some(Json::Array(callers))
                if matches!(callers.as_slice(), [only] if only.as_str() == Some("direct"))
        );
        if variant.filters_with_code
            && !self.policy.opens(ServerTool::CodeExecution)
            && !direct_only
        {
            return Err(Refusal::Missing {
                place,
                name: "allowed_callers",
            });
        }
        Ok(())
    }

    /// Whether `gate` is open for `value`.
    fn gate(&self, gate: Gate, value: &Json<'_>) -> Result<(), Refusal> {
        match gate {
            Gate::Open => Ok(()),
            Gate::Server(tool) => self.server(tool),
            Gate::ServerByName => {
                let name = value.get("name").and_then(Json::as_str).unwrap_or("");
                match ServerTool::ALL
                    .into_iter()
                    .find(|t| t.uses().contains(&name))
                {
                    Some(tool) => self.server(tool),
                    None => Err(Refusal::Value {
                        place: "server_tool_use",
                        name: known(name),
                    }),
                }
            }
        }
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
            if let Some(variant) = CLIENT_TOOLS
                .variants
                .iter()
                .chain(SERVER_TOOLS.variants)
                .find(|v| v.tag == kind)
            {
                self.variant(PLACE, variant, value)?;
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

    /// A name that refers to a tool names one the body declares. A tool reference or a removal
    /// may also name a tool gone from `tools`, as when its tool server went away: see
    /// [`may_name_a_gone_tool`].
    fn references_are_declared(&self) -> Result<(), Refusal> {
        match self.references.iter().find(|(_, name, may_outlive)| {
            !self.declared.contains(name) && !(*may_outlive && may_name_a_gone_tool(name))
        }) {
            Some((place, ..)) => Err(Refusal::ToolName { place }),
            None => Ok(()),
        }
    }
}

/// Whether a reference may name `name` when the body does not declare it: the reference's own
/// pattern, `^[a-zA-Z0-9_-]{1,256}$`, and neither a server tool's name nor one followed by `_`
/// and a digit, as a dated version is. This rests on the reference saying names resolve only
/// against the tools declared in the request, and a new server tool name the table does not
/// know would pass here.
fn may_name_a_gone_tool(name: &str) -> bool {
    let dated = |server: &str| {
        name.strip_prefix(server)
            .and_then(|rest| rest.strip_prefix('_'))
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    };
    (1..=256).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && !SERVER_TOOL_NAMES
            .iter()
            .any(|server| name == *server || dated(server))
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
        words.extend(SERVER_TOOL_NAMES);
        for tool in ServerTool::ALL {
            words.extend(tool.uses());
            words.extend(tool.betas());
        }
        collect_table(&BODY, &mut words);
        collect_table(&CUSTOM_TOOL, &mut words);
        collect_tags(&CLIENT_TOOLS, &mut words);
        collect_tags(&SERVER_TOOLS, &mut words);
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
        Shape::Text(inner)
        | Shape::ScalarOr(inner)
        | Shape::List(inner)
        | Shape::Nullable(inner) => collect_shape(inner, words),
        Shape::ListOr(item, other) => {
            collect_shape(item, words);
            collect_shape(other, words);
        }
        Shape::Gated(names) => words.extend(names.iter().map(|(name, _)| *name)),
        Shape::Object(table) => collect_table(table, words),
        Shape::Tagged(tags) => collect_tags(tags, words),
        Shape::Scalar | Shape::Data | Shape::Tool | Shape::Declared | Shape::Reference => {}
    }
}

#[cfg(test)]
mod tests;
