//! What a model-call body may hold, as tables. Every object has a closed set of fields, and every
//! object told apart by its `type` has a closed set of types. Taken from the Messages API
//! reference (`/docs/en/api/beta/messages/create` and `/docs/en/api/beta/messages`, read on
//! 2026-12-21) and from the shape of a request Claude Code 2.1.347 sends; see the crate docs.

use super::ServerTool;

/// What a value must be.
pub(super) enum Shape {
    /// `null`, a boolean, a number or a string.
    Scalar,
    /// Any JSON: data the model reads, such as a tool's input or schema, never an instruction to
    /// the API.
    Data,
    /// A string from this set, or `null`.
    OneOf(&'static [&'static str]),
    /// A string, or the shape.
    Text(&'static Shape),
    /// A scalar, or the shape.
    ScalarOr(&'static Shape),
    List(&'static Shape),
    Object(&'static Table),
    Tagged(&'static Tags),
    /// A tool definition, judged by the tool rule.
    Tool,
    /// A string that names a tool this body declares.
    ToolName,
}

/// An object with a closed set of fields.
pub(super) struct Table {
    pub(super) place: &'static str,
    pub(super) fields: &'static [(&'static str, Shape)],
}

/// Objects told apart by their `type`.
pub(super) struct Tags {
    pub(super) place: &'static str,
    pub(super) variants: &'static [&'static Variant],
}

pub(super) struct Variant {
    pub(super) tag: &'static str,
    pub(super) gate: Gate,
    /// The fields besides `type`.
    pub(super) fields: &'static [(&'static str, Shape)],
}

/// When a variant is allowed.
pub(super) enum Gate {
    /// Always, with its fields judged.
    Open,
    /// Only while this server tool is open, and then whole: the owner opened what it does.
    Server(ServerTool),
    /// Only while the server tool its `name` belongs to is open, and then whole.
    ServerByName,
}

const fn variant(tag: &'static str, fields: &'static [(&'static str, Shape)]) -> Variant {
    Variant {
        tag,
        gate: Gate::Open,
        fields,
    }
}

const fn server(tag: &'static str, tool: ServerTool) -> Variant {
    Variant {
        tag,
        gate: Gate::Server(tool),
        fields: &[],
    }
}

/// The body of `POST /v1/messages` and `POST /v1/messages/count_tokens`.
pub(super) static BODY: Table = Table {
    place: "body",
    fields: &[
        ("model", Shape::Scalar),
        ("max_tokens", Shape::Scalar),
        ("messages", Shape::List(&Shape::Object(&MESSAGE))),
        ("system", Shape::Text(&Shape::List(&Shape::Tagged(&BLOCKS)))),
        ("stream", Shape::Scalar),
        ("stop_sequences", Shape::List(&Shape::Scalar)),
        ("metadata", Shape::Object(&METADATA)),
        ("tools", Shape::List(&Shape::Tool)),
        ("tool_choice", Shape::Tagged(&TOOL_CHOICE)),
        ("thinking", Shape::Tagged(&THINKING)),
        ("output_config", Shape::Object(&OUTPUT_CONFIG)),
        ("output_format", Shape::Tagged(&FORMAT)),
        ("cache_control", Shape::Tagged(&CACHE)),
        ("context_management", Shape::Object(&CONTEXT_MANAGEMENT)),
        ("service_tier", Shape::Scalar),
        ("speed", Shape::Scalar),
        ("inference_geo", Shape::Scalar),
        ("diagnostics", Shape::Object(&DIAGNOSTICS)),
        ("temperature", Shape::Scalar),
        ("top_k", Shape::Scalar),
        ("top_p", Shape::Scalar),
    ],
};

static MESSAGE: Table = Table {
    place: "message",
    fields: &[
        ("role", Shape::OneOf(&["user", "assistant", "system"])),
        (
            "content",
            Shape::Text(&Shape::List(&Shape::Tagged(&BLOCKS))),
        ),
        ("output_config", Shape::Object(&MESSAGE_OUTPUT_CONFIG)),
        ("clear_at", Shape::Scalar),
    ],
};

static MESSAGE_OUTPUT_CONFIG: Table = Table {
    place: "message.output_config",
    fields: &[("effort", Shape::Scalar)],
};

static METADATA: Table = Table {
    place: "metadata",
    fields: &[("user_id", Shape::Scalar)],
};

static DIAGNOSTICS: Table = Table {
    place: "diagnostics",
    fields: &[("previous_message_id", Shape::Scalar)],
};

static CACHE: Tags = Tags {
    place: "cache_control",
    variants: &[&variant("ephemeral", &[("ttl", Shape::Scalar)])],
};

const CACHE_FIELD: (&str, Shape) = ("cache_control", Shape::Tagged(&CACHE));

static CITATIONS_CONFIG: Table = Table {
    place: "citations",
    fields: &[("enabled", Shape::Scalar)],
};

/// The blocks of a message's content and of `system`.
pub(super) static BLOCKS: Tags = Tags {
    place: "content",
    variants: &[
        &TEXT,
        &IMAGE,
        &DOCUMENT,
        &SEARCH_RESULT,
        &variant(
            "thinking",
            &[("signature", Shape::Scalar), ("thinking", Shape::Scalar)],
        ),
        &variant("redacted_thinking", &[("data", Shape::Scalar)]),
        &variant(
            "tool_use",
            &[
                ("id", Shape::Scalar),
                ("name", Shape::Scalar),
                ("input", Shape::Data),
                CACHE_FIELD,
                ("caller", Shape::Tagged(&CALLER)),
                ("toolset_name", Shape::Scalar),
            ],
        ),
        &variant(
            "tool_result",
            &[
                ("tool_use_id", Shape::Scalar),
                (
                    "content",
                    Shape::Text(&Shape::List(&Shape::Tagged(&RESULT_BLOCKS))),
                ),
                ("is_error", Shape::Scalar),
                ("status", Shape::Scalar),
                ("toolset_name", Shape::Scalar),
                CACHE_FIELD,
            ],
        ),
        &variant(
            "tool_addition",
            &[("tool", Shape::Tagged(&TOOL_ADDITION)), CACHE_FIELD],
        ),
        &variant(
            "tool_removal",
            &[("tool", Shape::Tagged(&TOOL_REMOVAL)), CACHE_FIELD],
        ),
        &server("web_search_tool_result", ServerTool::WebSearch),
        &server("web_fetch_tool_result", ServerTool::WebFetch),
        &server("code_execution_tool_result", ServerTool::CodeExecution),
        &server("bash_code_execution_tool_result", ServerTool::CodeExecution),
        &server(
            "text_editor_code_execution_tool_result",
            ServerTool::CodeExecution,
        ),
        &server("tool_search_tool_result", ServerTool::ToolSearch),
        // A server tool call in an assistant turn. The API resumes one that has no result yet.
        &Variant {
            tag: "server_tool_use",
            gate: Gate::ServerByName,
            fields: &[],
        },
    ],
};

/// The blocks a `tool_result` may hold.
static RESULT_BLOCKS: Tags = Tags {
    place: "tool_result.content",
    variants: &[
        &TEXT,
        &IMAGE,
        &DOCUMENT,
        &SEARCH_RESULT,
        &variant(
            "tool_reference",
            &[("tool_name", Shape::ToolName), CACHE_FIELD],
        ),
    ],
};

static TEXT: Variant = variant(
    "text",
    &[
        ("text", Shape::Scalar),
        CACHE_FIELD,
        ("citations", Shape::List(&Shape::Tagged(&CITATIONS))),
    ],
);

static IMAGE: Variant = variant(
    "image",
    &[
        ("source", Shape::Tagged(&IMAGE_SOURCE)),
        CACHE_FIELD,
        ("transformations", Shape::Object(&TRANSFORMATIONS)),
    ],
);

static TRANSFORMATIONS: Table = Table {
    place: "image.transformations",
    fields: &[("oversized_image", Shape::Scalar)],
};

static DOCUMENT: Variant = variant(
    "document",
    &[
        ("source", Shape::Tagged(&DOCUMENT_SOURCE)),
        CACHE_FIELD,
        ("citations", Shape::Object(&CITATIONS_CONFIG)),
        ("context", Shape::Scalar),
        ("title", Shape::Scalar),
    ],
);

static SEARCH_RESULT: Variant = variant(
    "search_result",
    &[
        ("content", Shape::List(&Shape::Tagged(&TEXT_ONLY))),
        ("source", Shape::Scalar),
        ("title", Shape::Scalar),
        CACHE_FIELD,
        ("citations", Shape::Object(&CITATIONS_CONFIG)),
    ],
);

static TEXT_ONLY: Tags = Tags {
    place: "search_result.content",
    variants: &[&TEXT],
};

/// Inline data only. `url` and `file` sources make the API fetch or look up the content.
static IMAGE_SOURCE: Tags = Tags {
    place: "image.source",
    variants: &[&variant(
        "base64",
        &[("data", Shape::Scalar), ("media_type", Shape::Scalar)],
    )],
};

/// Inline data only, as for images.
static DOCUMENT_SOURCE: Tags = Tags {
    place: "document.source",
    variants: &[
        &variant(
            "base64",
            &[("data", Shape::Scalar), ("media_type", Shape::Scalar)],
        ),
        &variant(
            "text",
            &[("data", Shape::Scalar), ("media_type", Shape::Scalar)],
        ),
        &variant(
            "content",
            &[(
                "content",
                Shape::Text(&Shape::List(&Shape::Tagged(&SOURCE_BLOCKS))),
            )],
        ),
    ],
};

static SOURCE_BLOCKS: Tags = Tags {
    place: "document.source.content",
    variants: &[&TEXT, &IMAGE],
};

static CITATIONS: Tags = Tags {
    place: "text.citations",
    variants: &[
        &variant(
            "char_location",
            &[
                ("cited_text", Shape::Scalar),
                ("document_index", Shape::Scalar),
                ("document_title", Shape::Scalar),
                ("end_char_index", Shape::Scalar),
                ("start_char_index", Shape::Scalar),
            ],
        ),
        &variant(
            "page_location",
            &[
                ("cited_text", Shape::Scalar),
                ("document_index", Shape::Scalar),
                ("document_title", Shape::Scalar),
                ("end_page_number", Shape::Scalar),
                ("start_page_number", Shape::Scalar),
            ],
        ),
        &variant(
            "content_block_location",
            &[
                ("cited_text", Shape::Scalar),
                ("document_index", Shape::Scalar),
                ("document_title", Shape::Scalar),
                ("end_block_index", Shape::Scalar),
                ("start_block_index", Shape::Scalar),
            ],
        ),
        &variant(
            "search_result_location",
            &[
                ("cited_text", Shape::Scalar),
                ("end_block_index", Shape::Scalar),
                ("search_result_index", Shape::Scalar),
                ("source", Shape::Scalar),
                ("start_block_index", Shape::Scalar),
                ("title", Shape::Scalar),
            ],
        ),
        // A citation of an earlier search: its `url` is text the model quotes, not fetched.
        &variant(
            "web_search_result_location",
            &[
                ("cited_text", Shape::Scalar),
                ("encrypted_index", Shape::Scalar),
                ("title", Shape::Scalar),
                ("url", Shape::Scalar),
            ],
        ),
    ],
};

/// Only the client calls tools. A caller of type `code_execution_*` is a call made from the
/// API's code execution container.
static CALLER: Tags = Tags {
    place: "caller",
    variants: &[&variant("direct", &[])],
};

static TOOL_ADDITION: Tags = Tags {
    place: "tool_addition.tool",
    variants: &[
        &variant("tool_reference", &[("name", Shape::ToolName)]),
        &variant("tool_definition", &[("definition", Shape::Tool)]),
    ],
};

static TOOL_REMOVAL: Tags = Tags {
    place: "tool_removal.tool",
    variants: &[&variant("tool_reference", &[("name", Shape::Scalar)])],
};

static TOOL_CHOICE: Tags = Tags {
    place: "tool_choice",
    variants: &[
        &variant("auto", &[("disable_parallel_tool_use", Shape::Scalar)]),
        &variant("any", &[("disable_parallel_tool_use", Shape::Scalar)]),
        &variant(
            "tool",
            &[
                ("name", Shape::ToolName),
                ("disable_parallel_tool_use", Shape::Scalar),
            ],
        ),
        &variant("none", &[]),
    ],
};

static THINKING: Tags = Tags {
    place: "thinking",
    variants: &[
        &variant(
            "enabled",
            &[
                ("budget_tokens", Shape::Scalar),
                ("block_binding", Shape::Object(&BLOCK_BINDING)),
                ("display", Shape::Scalar),
            ],
        ),
        &variant("disabled", &[]),
        &variant(
            "adaptive",
            &[
                ("block_binding", Shape::Object(&BLOCK_BINDING)),
                ("display", Shape::Scalar),
            ],
        ),
        &variant("between_tools", &[]),
    ],
};

static BLOCK_BINDING: Table = Table {
    place: "thinking.block_binding",
    fields: &[("prefix_mismatch_behavior", Shape::Scalar)],
};

static OUTPUT_CONFIG: Table = Table {
    place: "output_config",
    fields: &[
        ("effort", Shape::Scalar),
        ("format", Shape::Tagged(&FORMAT)),
        ("task_budget", Shape::Tagged(&TASK_BUDGET)),
    ],
};

static FORMAT: Tags = Tags {
    place: "format",
    variants: &[&variant("json_schema", &[("schema", Shape::Data)])],
};

static TASK_BUDGET: Tags = Tags {
    place: "task_budget",
    variants: &[&variant(
        "tokens",
        &[("total", Shape::Scalar), ("remaining", Shape::Scalar)],
    )],
};

static CONTEXT_MANAGEMENT: Table = Table {
    place: "context_management",
    fields: &[("edits", Shape::List(&Shape::Tagged(&EDITS)))],
};

/// Edits the API makes to the request's own conversation. Compaction is not here: its blocks
/// can carry tool definitions of their own.
static EDITS: Tags = Tags {
    place: "context_management.edits",
    variants: &[
        &variant(
            "clear_tool_uses_20250919",
            &[
                ("clear_at_least", Shape::Tagged(&INPUT_TOKENS)),
                (
                    "clear_tool_inputs",
                    Shape::ScalarOr(&Shape::List(&Shape::Scalar)),
                ),
                ("exclude_tools", Shape::List(&Shape::Scalar)),
                ("keep", Shape::Tagged(&TOOL_USES)),
                ("trigger", Shape::Tagged(&TRIGGER)),
            ],
        ),
        &variant(
            "clear_thinking_20251015",
            &[("keep", Shape::ScalarOr(&Shape::Tagged(&THINKING_TURNS)))],
        ),
    ],
};

static INPUT_TOKENS: Tags = Tags {
    place: "context_management.clear_at_least",
    variants: &[&variant("input_tokens", &[("value", Shape::Scalar)])],
};

static TOOL_USES: Tags = Tags {
    place: "context_management.keep",
    variants: &[&variant("tool_uses", &[("value", Shape::Scalar)])],
};

static TRIGGER: Tags = Tags {
    place: "context_management.trigger",
    variants: &[
        &variant("input_tokens", &[("value", Shape::Scalar)]),
        &variant("tool_uses", &[("value", Shape::Scalar)]),
    ],
};

static THINKING_TURNS: Tags = Tags {
    place: "context_management.keep",
    variants: &[
        &variant("thinking_turns", &[("value", Shape::Scalar)]),
        &variant("all", &[]),
    ],
};

/// The fields of a tool the client runs. Only a direct caller: `code_execution_*` callers are
/// calls from the API's container.
const CLIENT_TOOL: &[(&str, Shape)] = &[
    ("name", Shape::Scalar),
    ("allowed_callers", Shape::List(&Shape::OneOf(&["direct"]))),
    ("cache_control", Shape::Tagged(&CACHE)),
    ("defer_loading", Shape::Scalar),
    ("input_examples", Shape::Data),
    ("strict", Shape::Scalar),
];

/// A tool the provider defines: a name, a description and a schema for its input.
pub(super) static CUSTOM_TOOL: Table = Table {
    place: "tools",
    fields: &[
        ("type", Shape::OneOf(&["custom"])),
        ("name", Shape::Scalar),
        ("description", Shape::Scalar),
        ("input_schema", Shape::Data),
        ("allowed_callers", Shape::List(&Shape::OneOf(&["direct"]))),
        ("cache_control", Shape::Tagged(&CACHE)),
        ("defer_loading", Shape::Scalar),
        ("eager_input_streaming", Shape::Scalar),
        ("input_examples", Shape::Data),
        ("strict", Shape::Scalar),
    ],
};

/// The tool types the API defines and the client runs: the shell, the file editor, the screen,
/// and the memory directory. The API only describes them to the model.
pub(super) static CLIENT_TOOLS: Tags = Tags {
    place: "tools",
    variants: &[
        &variant("bash_20241022", CLIENT_TOOL),
        &variant("bash_20250124", CLIENT_TOOL),
        &variant("text_editor_20241022", CLIENT_TOOL),
        &variant("text_editor_20250124", CLIENT_TOOL),
        &variant("text_editor_20250429", CLIENT_TOOL),
        &variant(
            "text_editor_20250728",
            &[
                ("name", Shape::Scalar),
                ("allowed_callers", Shape::List(&Shape::OneOf(&["direct"]))),
                ("cache_control", Shape::Tagged(&CACHE)),
                ("defer_loading", Shape::Scalar),
                ("input_examples", Shape::Data),
                ("strict", Shape::Scalar),
                ("max_characters", Shape::Scalar),
            ],
        ),
        &variant("computer_20241022", COMPUTER),
        &variant("computer_20250124", COMPUTER),
        &variant(
            "computer_20251124",
            &[
                ("name", Shape::Scalar),
                ("allowed_callers", Shape::List(&Shape::OneOf(&["direct"]))),
                ("cache_control", Shape::Tagged(&CACHE)),
                ("defer_loading", Shape::Scalar),
                ("input_examples", Shape::Data),
                ("strict", Shape::Scalar),
                ("display_height_px", Shape::Scalar),
                ("display_width_px", Shape::Scalar),
                ("display_number", Shape::Scalar),
                ("enable_zoom", Shape::Scalar),
            ],
        ),
        &variant("memory_20250818", CLIENT_TOOL),
    ],
};

const COMPUTER: &[(&str, Shape)] = &[
    ("name", Shape::Scalar),
    ("allowed_callers", Shape::List(&Shape::OneOf(&["direct"]))),
    ("cache_control", Shape::Tagged(&CACHE)),
    ("defer_loading", Shape::Scalar),
    ("input_examples", Shape::Data),
    ("strict", Shape::Scalar),
    ("display_height_px", Shape::Scalar),
    ("display_width_px", Shape::Scalar),
    ("display_number", Shape::Scalar),
];

/// Names the reference documents that the rule refuses wherever they appear: fields, block,
/// source and tool types, and callers. A refusal names one of these, or one the tables allow
/// elsewhere, and logs any other name as `unknown`.
pub(super) const REFUSED_NAMES: &[&str] = &[
    // Fields of the body.
    "mcp_servers",
    "container",
    "compaction",
    "fallbacks",
    "fallback_credit_token",
    "billing_policy",
    "thread",
    // Blocks and sources.
    "url",
    "file",
    "file_id",
    "container_upload",
    "mcp_tool_use",
    "mcp_tool_result",
    "mcp_tool_listing",
    "fallback",
    "advisor_tool_result",
    "browser_state",
    "mcp_tool_reference",
    "mcp_toolset_reference",
    "compact_20260112",
    // Tools and callers.
    "mcp_toolset",
    "advisor_20260301",
    "browser_toolset_20260801",
    "computer_toolset_20260801",
    "wait_20261101",
    "code_execution_20250825",
    "code_execution_20260120",
    "code_execution_20260521",
];
