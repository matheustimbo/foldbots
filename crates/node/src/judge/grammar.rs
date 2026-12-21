//! What a model-call body may hold, as tables. Every object has a closed set of fields, and every
//! object told apart by its `type` has a closed set of types. Taken from the Messages API
//! reference (`/docs/en/api/beta/messages/create` and `/docs/en/api/beta/messages`, read on
//! 2026-12-21) and from the shape of a request Claude Code 2.1.347 sends; see the crate docs.

use super::ServerTool;

/// What a value must be.
pub(super) enum Shape {
    /// A boolean, a number or a string.
    Scalar,
    /// Any JSON: data the model reads, such as a tool's input or schema, never an instruction to
    /// the API.
    Data,
    /// A string from this set.
    OneOf(&'static [&'static str]),
    /// A string, or the shape.
    Text(&'static Shape),
    /// `null`, or the shape: only where the reference says "or null". Everywhere else `null`
    /// is refused.
    Nullable(&'static Shape),
    /// An array of the first shape, or the second.
    ListOr(&'static Shape, &'static Shape),
    /// A string from this set, each allowed while its gate is open.
    Gated(&'static [(&'static str, Gate)]),
    /// A scalar, or the shape.
    ScalarOr(&'static Shape),
    List(&'static Shape),
    Object(&'static Table),
    Tagged(&'static Tags),
    /// A tool definition, judged by the tool rule.
    Tool,
    /// A string that names a tool the body declares.
    Declared,
    /// A string that names a tool where the name can outlive the tool in the history: one the
    /// body declares, or an undeclared name that is not a server tool's.
    Reference,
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
    /// A web tool whose results the API filters by running code, unless `allowed_callers`
    /// names only `direct`. Without code execution opened, it must.
    pub(super) filters_with_code: bool,
}

/// When a variant is allowed. Its fields are judged either way.
#[derive(Clone, Copy)]
pub(super) enum Gate {
    Open,
    /// Only while this server tool is open.
    Server(ServerTool),
    /// Only while the server tool its `name` belongs to is open.
    ServerByName,
}

const fn variant(tag: &'static str, fields: &'static [(&'static str, Shape)]) -> Variant {
    Variant {
        tag,
        gate: Gate::Open,
        fields,
        filters_with_code: false,
    }
}

const fn server(
    tag: &'static str,
    tool: ServerTool,
    fields: &'static [(&'static str, Shape)],
) -> Variant {
    Variant {
        tag,
        gate: Gate::Server(tool),
        fields,
        filters_with_code: false,
    }
}

/// A web tool version that filters its results with code.
const fn filtering(
    tag: &'static str,
    tool: ServerTool,
    fields: &'static [(&'static str, Shape)],
) -> Variant {
    Variant {
        tag,
        gate: Gate::Server(tool),
        fields,
        filters_with_code: true,
    }
}

/// The body of `POST /v1/messages` and `POST /v1/messages/count_tokens`.
pub(super) static BODY: Table = Table {
    place: "body",
    fields: &[
        ("model", Shape::Scalar),
        ("max_tokens", Shape::Scalar),
        ("messages", Shape::List(&Shape::Object(&MESSAGE))),
        ("system", Shape::Text(&Shape::List(&Shape::Tagged(&SYSTEM)))),
        ("stream", Shape::Scalar),
        ("stop_sequences", Shape::List(&Shape::Scalar)),
        ("metadata", Shape::Object(&METADATA)),
        ("tools", Shape::List(&Shape::Tool)),
        ("tool_choice", Shape::Tagged(&TOOL_CHOICE)),
        ("thinking", Shape::Tagged(&THINKING)),
        ("output_config", Shape::Object(&OUTPUT_CONFIG)),
        ("output_format", Shape::Nullable(&Shape::Tagged(&FORMAT))),
        CACHE_FIELD,
        (
            "context_management",
            Shape::Nullable(&Shape::Object(&CONTEXT_MANAGEMENT)),
        ),
        ("service_tier", Shape::Scalar),
        ("speed", Shape::Nullable(&Shape::Scalar)),
        ("inference_geo", Shape::Nullable(&Shape::Scalar)),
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
        (
            "output_config",
            Shape::Nullable(&Shape::Object(&MESSAGE_OUTPUT_CONFIG)),
        ),
        ("clear_at", Shape::Nullable(&Shape::Scalar)),
    ],
};

static MESSAGE_OUTPUT_CONFIG: Table = Table {
    place: "message.output_config",
    fields: &[("effort", Shape::Nullable(&Shape::Scalar))],
};

static METADATA: Table = Table {
    place: "metadata",
    fields: &[("user_id", Shape::Nullable(&Shape::Scalar))],
};

/// `ttl` is in the reference's body as it is, with no beta.
static CACHE: Tags = Tags {
    place: "cache_control",
    variants: &[&variant(
        "ephemeral",
        &[("ttl", Shape::OneOf(&["5m", "1h"]))],
    )],
};

/// What `system` may hold: text, nothing else.
static SYSTEM: Tags = Tags {
    place: "system",
    variants: &[&TEXT],
};

/// Every `cache_control` the reference lists may be `null`.
const CACHE_FIELD: (&str, Shape) = ("cache_control", Shape::Nullable(&Shape::Tagged(&CACHE)));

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
                ("toolset_name", Shape::Nullable(&Shape::Scalar)),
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
                ("toolset_name", Shape::Nullable(&Shape::Scalar)),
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
        &server(
            "web_search_tool_result",
            ServerTool::WebSearch,
            &[
                (
                    "content",
                    Shape::ListOr(
                        &Shape::Tagged(&WEB_SEARCH_RESULTS),
                        &Shape::Tagged(&WEB_SEARCH_ERROR),
                    ),
                ),
                ("tool_use_id", Shape::Scalar),
                CACHE_FIELD,
                ("caller", Shape::Tagged(&CALLER)),
            ],
        ),
        &server(
            "web_fetch_tool_result",
            ServerTool::WebFetch,
            &[
                ("content", Shape::Tagged(&WEB_FETCH_CONTENT)),
                ("tool_use_id", Shape::Scalar),
                CACHE_FIELD,
                ("caller", Shape::Tagged(&CALLER)),
            ],
        ),
        &server(
            "code_execution_tool_result",
            ServerTool::CodeExecution,
            &[
                ("content", Shape::Tagged(&CODE_EXECUTION_CONTENT)),
                ("tool_use_id", Shape::Scalar),
                CACHE_FIELD,
            ],
        ),
        &server(
            "bash_code_execution_tool_result",
            ServerTool::CodeExecution,
            &[
                ("content", Shape::Tagged(&BASH_CONTENT)),
                ("tool_use_id", Shape::Scalar),
                CACHE_FIELD,
            ],
        ),
        &server(
            "text_editor_code_execution_tool_result",
            ServerTool::CodeExecution,
            &[
                ("content", Shape::Tagged(&TEXT_EDITOR_CONTENT)),
                ("tool_use_id", Shape::Scalar),
                CACHE_FIELD,
            ],
        ),
        &server(
            "tool_search_tool_result",
            ServerTool::ToolSearch,
            &[
                ("content", Shape::Tagged(&TOOL_SEARCH_CONTENT)),
                ("tool_use_id", Shape::Scalar),
                CACHE_FIELD,
            ],
        ),
        // A server tool call in an assistant turn. The API resumes one that has no result yet.
        &Variant {
            tag: "server_tool_use",
            gate: Gate::ServerByName,
            fields: &[
                ("id", Shape::Scalar),
                ("name", Shape::Scalar),
                ("input", Shape::Data),
                CACHE_FIELD,
                ("caller", Shape::Tagged(&CALLER)),
            ],
            filters_with_code: false,
        },
    ],
};

// The results of server tools, as a later request sends them back. Nothing in them may name a
// file, a container, or content by address, whatever is opened: an output's `file_id` and a
// fetched document's `file` or `url` source are refused.

static WEB_SEARCH_RESULTS: Tags = Tags {
    place: "web_search_tool_result.content",
    variants: &[&variant(
        "web_search_result",
        &[
            ("encrypted_content", Shape::Scalar),
            ("title", Shape::Scalar),
            ("url", Shape::Scalar),
            ("page_age", Shape::Nullable(&Shape::Scalar)),
        ],
    )],
};

static WEB_SEARCH_ERROR: Tags = Tags {
    place: "web_search_tool_result.content",
    variants: &[&variant(
        "web_search_tool_result_error",
        &[(
            "error_code",
            Shape::OneOf(&[
                "invalid_tool_input",
                "unavailable",
                "max_uses_exceeded",
                "too_many_requests",
                "query_too_long",
                "request_too_large",
            ]),
        )],
    )],
};

static WEB_FETCH_CONTENT: Tags = Tags {
    place: "web_fetch_tool_result.content",
    variants: &[
        &variant(
            "web_fetch_tool_result_error",
            &[(
                "error_code",
                Shape::OneOf(&[
                    "invalid_tool_input",
                    "url_too_long",
                    "url_not_allowed",
                    "url_not_in_prior_context",
                    "url_not_accessible",
                    "unsupported_content_type",
                    "too_many_requests",
                    "max_uses_exceeded",
                    "unavailable",
                    "content_too_large",
                ]),
            )],
        ),
        &variant(
            "web_fetch_result",
            &[
                ("content", Shape::Tagged(&FETCHED)),
                ("url", Shape::Scalar),
                ("retrieved_at", Shape::Nullable(&Shape::Scalar)),
            ],
        ),
    ],
};

/// A fetched page, sent back: a document with inline data only, as anywhere else.
static FETCHED: Tags = Tags {
    place: "web_fetch_result.content",
    variants: &[&DOCUMENT],
};

static CODE_EXECUTION_CONTENT: Tags = Tags {
    place: "code_execution_tool_result.content",
    variants: &[
        &variant(
            "code_execution_tool_result_error",
            &[(
                "error_code",
                Shape::OneOf(&[
                    "invalid_tool_input",
                    "unavailable",
                    "too_many_requests",
                    "execution_time_exceeded",
                ]),
            )],
        ),
        &variant(
            "code_execution_result",
            &[
                (
                    "content",
                    Shape::List(&Shape::Tagged(&CODE_EXECUTION_OUTPUT)),
                ),
                ("return_code", Shape::Scalar),
                ("stderr", Shape::Scalar),
                ("stdout", Shape::Scalar),
            ],
        ),
        &variant(
            "encrypted_code_execution_result",
            &[
                (
                    "content",
                    Shape::List(&Shape::Tagged(&CODE_EXECUTION_OUTPUT)),
                ),
                ("encrypted_stdout", Shape::Scalar),
                ("return_code", Shape::Scalar),
                ("stderr", Shape::Scalar),
            ],
        ),
    ],
};

/// A file the code wrote, named by `file_id`: refused, so the field list is empty.
static CODE_EXECUTION_OUTPUT: Tags = Tags {
    place: "code_execution_output",
    variants: &[&variant("code_execution_output", &[])],
};

static BASH_CONTENT: Tags = Tags {
    place: "bash_code_execution_tool_result.content",
    variants: &[
        &variant(
            "bash_code_execution_tool_result_error",
            &[(
                "error_code",
                Shape::OneOf(&[
                    "invalid_tool_input",
                    "unavailable",
                    "too_many_requests",
                    "execution_time_exceeded",
                    "output_file_too_large",
                ]),
            )],
        ),
        &variant(
            "bash_code_execution_result",
            &[
                ("content", Shape::List(&Shape::Tagged(&BASH_OUTPUT))),
                ("return_code", Shape::Scalar),
                ("stderr", Shape::Scalar),
                ("stdout", Shape::Scalar),
            ],
        ),
    ],
};

/// As for [`CODE_EXECUTION_OUTPUT`].
static BASH_OUTPUT: Tags = Tags {
    place: "bash_code_execution_output",
    variants: &[&variant("bash_code_execution_output", &[])],
};

static TEXT_EDITOR_CONTENT: Tags = Tags {
    place: "text_editor_code_execution_tool_result.content",
    variants: &[
        &variant(
            "text_editor_code_execution_tool_result_error",
            &[
                (
                    "error_code",
                    Shape::OneOf(&[
                        "invalid_tool_input",
                        "unavailable",
                        "too_many_requests",
                        "execution_time_exceeded",
                        "file_not_found",
                    ]),
                ),
                ("error_message", Shape::Nullable(&Shape::Scalar)),
            ],
        ),
        &variant(
            "text_editor_code_execution_view_result",
            &[
                ("content", Shape::Scalar),
                ("file_type", Shape::OneOf(&["text", "image", "pdf"])),
                ("num_lines", Shape::Nullable(&Shape::Scalar)),
                ("start_line", Shape::Nullable(&Shape::Scalar)),
                ("total_lines", Shape::Nullable(&Shape::Scalar)),
            ],
        ),
        &variant(
            "text_editor_code_execution_create_result",
            &[("is_file_update", Shape::Scalar)],
        ),
        &variant(
            "text_editor_code_execution_str_replace_result",
            &[
                ("lines", Shape::Nullable(&Shape::List(&Shape::Scalar))),
                ("new_lines", Shape::Nullable(&Shape::Scalar)),
                ("new_start", Shape::Nullable(&Shape::Scalar)),
                ("old_lines", Shape::Nullable(&Shape::Scalar)),
                ("old_start", Shape::Nullable(&Shape::Scalar)),
            ],
        ),
    ],
};

static TOOL_SEARCH_CONTENT: Tags = Tags {
    place: "tool_search_tool_result.content",
    variants: &[
        &variant(
            "tool_search_tool_result_error",
            &[
                (
                    "error_code",
                    Shape::OneOf(&[
                        "invalid_tool_input",
                        "unavailable",
                        "too_many_requests",
                        "execution_time_exceeded",
                    ]),
                ),
                ("error_message", Shape::Nullable(&Shape::Scalar)),
            ],
        ),
        &variant(
            "tool_search_tool_search_result",
            &[(
                "tool_references",
                Shape::List(&Shape::Tagged(&TOOL_REFERENCES)),
            )],
        ),
    ],
};

static TOOL_REFERENCES: Tags = Tags {
    place: "tool_search_tool_search_result.tool_references",
    variants: &[&TOOL_REFERENCE],
};

static TOOL_REFERENCE: Variant = variant(
    "tool_reference",
    &[("tool_name", Shape::Reference), CACHE_FIELD],
);

/// The blocks a `tool_result` may hold.
static RESULT_BLOCKS: Tags = Tags {
    place: "tool_result.content",
    variants: &[&TEXT, &IMAGE, &DOCUMENT, &SEARCH_RESULT, &TOOL_REFERENCE],
};

static TEXT: Variant = variant(
    "text",
    &[
        ("text", Shape::Scalar),
        CACHE_FIELD,
        (
            "citations",
            Shape::Nullable(&Shape::List(&Shape::Tagged(&CITATIONS))),
        ),
    ],
);

static IMAGE: Variant = variant(
    "image",
    &[
        ("source", Shape::Tagged(&IMAGE_SOURCE)),
        CACHE_FIELD,
        (
            "transformations",
            Shape::Nullable(&Shape::Object(&TRANSFORMATIONS)),
        ),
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
        (
            "citations",
            Shape::Nullable(&Shape::Object(&CITATIONS_CONFIG)),
        ),
        ("context", Shape::Nullable(&Shape::Scalar)),
        ("title", Shape::Nullable(&Shape::Scalar)),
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
                ("document_title", Shape::Nullable(&Shape::Scalar)),
                ("end_char_index", Shape::Scalar),
                ("start_char_index", Shape::Scalar),
            ],
        ),
        &variant(
            "page_location",
            &[
                ("cited_text", Shape::Scalar),
                ("document_index", Shape::Scalar),
                ("document_title", Shape::Nullable(&Shape::Scalar)),
                ("end_page_number", Shape::Scalar),
                ("start_page_number", Shape::Scalar),
            ],
        ),
        &variant(
            "content_block_location",
            &[
                ("cited_text", Shape::Scalar),
                ("document_index", Shape::Scalar),
                ("document_title", Shape::Nullable(&Shape::Scalar)),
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
                ("title", Shape::Nullable(&Shape::Scalar)),
            ],
        ),
        // A citation of an earlier search: its `url` is text the model quotes, not fetched.
        &variant(
            "web_search_result_location",
            &[
                ("cited_text", Shape::Scalar),
                ("encrypted_index", Shape::Scalar),
                ("title", Shape::Nullable(&Shape::Scalar)),
                ("url", Shape::Scalar),
            ],
        ),
    ],
};

/// Who made a call: the model directly, or code in the API's code execution container, which
/// only code execution opened allows.
static CALLER: Tags = Tags {
    place: "caller",
    variants: &[
        &variant("direct", &[]),
        &server(
            "code_execution_20250825",
            ServerTool::CodeExecution,
            &[("tool_id", Shape::Scalar)],
        ),
        &server(
            "code_execution_20260120",
            ServerTool::CodeExecution,
            &[("tool_id", Shape::Scalar)],
        ),
    ],
};

/// Who may call a tool: the model, or code in the API's container, which only code execution
/// opened allows.
const ALLOWED_CALLERS: (&str, Shape) = (
    "allowed_callers",
    Shape::List(&Shape::Gated(&[
        ("direct", Gate::Open),
        (
            "code_execution_20250825",
            Gate::Server(ServerTool::CodeExecution),
        ),
        (
            "code_execution_20260120",
            Gate::Server(ServerTool::CodeExecution),
        ),
        (
            "code_execution_20260521",
            Gate::Server(ServerTool::CodeExecution),
        ),
    ])),
);

/// A tool by the name the model calls it. A tool given by its definition here needs
/// `inline-tools-2026-09-15`, which is refused, so `tool_definition` is too.
static TOOL_ADDITION: Tags = Tags {
    place: "tool_addition.tool",
    variants: &[&variant("tool_reference", &[("name", Shape::Declared)])],
};

static TOOL_REMOVAL: Tags = Tags {
    place: "tool_removal.tool",
    variants: &[&variant("tool_reference", &[("name", Shape::Reference)])],
};

static TOOL_CHOICE: Tags = Tags {
    place: "tool_choice",
    variants: &[
        &variant("auto", &[("disable_parallel_tool_use", Shape::Scalar)]),
        &variant("any", &[("disable_parallel_tool_use", Shape::Scalar)]),
        &variant(
            "tool",
            &[
                ("name", Shape::Declared),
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
                (
                    "block_binding",
                    Shape::Nullable(&Shape::Object(&BLOCK_BINDING)),
                ),
                ("display", Shape::Nullable(&Shape::Scalar)),
            ],
        ),
        &variant("disabled", &[]),
        &variant(
            "adaptive",
            &[
                (
                    "block_binding",
                    Shape::Nullable(&Shape::Object(&BLOCK_BINDING)),
                ),
                ("display", Shape::Nullable(&Shape::Scalar)),
            ],
        ),
        &variant("between_tools", &[]),
    ],
};

static BLOCK_BINDING: Table = Table {
    place: "thinking.block_binding",
    fields: &[("prefix_mismatch_behavior", Shape::Nullable(&Shape::Scalar))],
};

static OUTPUT_CONFIG: Table = Table {
    place: "output_config",
    fields: &[
        ("effort", Shape::Nullable(&Shape::Scalar)),
        ("format", Shape::Nullable(&Shape::Tagged(&FORMAT))),
        ("task_budget", Shape::Nullable(&Shape::Tagged(&TASK_BUDGET))),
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
        &[
            ("total", Shape::Scalar),
            ("remaining", Shape::Nullable(&Shape::Scalar)),
        ],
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
                (
                    "clear_at_least",
                    Shape::Nullable(&Shape::Tagged(&INPUT_TOKENS)),
                ),
                (
                    "clear_tool_inputs",
                    Shape::Nullable(&Shape::ScalarOr(&Shape::List(&Shape::Scalar))),
                ),
                (
                    "exclude_tools",
                    Shape::Nullable(&Shape::List(&Shape::Scalar)),
                ),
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
    ALLOWED_CALLERS,
    CACHE_FIELD,
    ("defer_loading", Shape::Scalar),
    ("input_examples", Shape::Data),
    ("strict", Shape::Scalar),
];

/// A tool the provider defines: a name, a description and a schema for its input.
pub(super) static CUSTOM_TOOL: Table = Table {
    place: "tools",
    fields: &[
        ("type", Shape::Nullable(&Shape::OneOf(&["custom"]))),
        ("name", Shape::Scalar),
        ("description", Shape::Scalar),
        ("input_schema", Shape::Data),
        ALLOWED_CALLERS,
        CACHE_FIELD,
        ("defer_loading", Shape::Scalar),
        ("eager_input_streaming", Shape::Nullable(&Shape::Scalar)),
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
                ALLOWED_CALLERS,
                CACHE_FIELD,
                ("defer_loading", Shape::Scalar),
                ("input_examples", Shape::Data),
                ("strict", Shape::Scalar),
                ("max_characters", Shape::Nullable(&Shape::Scalar)),
            ],
        ),
        &variant("computer_20241022", COMPUTER),
        &variant("computer_20250124", COMPUTER),
        &variant(
            "computer_20251124",
            &[
                ("name", Shape::Scalar),
                ALLOWED_CALLERS,
                CACHE_FIELD,
                ("defer_loading", Shape::Scalar),
                ("input_examples", Shape::Data),
                ("strict", Shape::Scalar),
                ("display_height_px", Shape::Scalar),
                ("display_width_px", Shape::Scalar),
                ("display_number", Shape::Nullable(&Shape::Scalar)),
                ("enable_zoom", Shape::Scalar),
            ],
        ),
        &variant("memory_20250818", CLIENT_TOOL),
    ],
};

const COMPUTER: &[(&str, Shape)] = &[
    ("name", Shape::Scalar),
    ALLOWED_CALLERS,
    CACHE_FIELD,
    ("defer_loading", Shape::Scalar),
    ("input_examples", Shape::Data),
    ("strict", Shape::Scalar),
    ("display_height_px", Shape::Scalar),
    ("display_width_px", Shape::Scalar),
    ("display_number", Shape::Nullable(&Shape::Scalar)),
];

/// The tools the API runs on its own servers, each allowed only while the policy opens it, and
/// then judged field by field like any other.
pub(super) static SERVER_TOOLS: Tags = Tags {
    place: "tools",
    variants: &[
        &server("web_search_20250305", ServerTool::WebSearch, WEB_SEARCH),
        &filtering("web_search_20260209", ServerTool::WebSearch, WEB_SEARCH),
        &filtering(
            "web_search_20260318",
            ServerTool::WebSearch,
            WEB_SEARCH_20260318,
        ),
        &server("web_fetch_20250910", ServerTool::WebFetch, WEB_FETCH),
        &filtering("web_fetch_20260209", ServerTool::WebFetch, WEB_FETCH),
        &filtering(
            "web_fetch_20260309",
            ServerTool::WebFetch,
            WEB_FETCH_20260309,
        ),
        &filtering(
            "web_fetch_20260318",
            ServerTool::WebFetch,
            WEB_FETCH_20260318,
        ),
        &server(
            "code_execution_20250522",
            ServerTool::CodeExecution,
            CODE_EXECUTION,
        ),
        &server(
            "code_execution_20250825",
            ServerTool::CodeExecution,
            CODE_EXECUTION,
        ),
        &server(
            "code_execution_20260120",
            ServerTool::CodeExecution,
            CODE_EXECUTION,
        ),
        &server(
            "code_execution_20260521",
            ServerTool::CodeExecution,
            CODE_EXECUTION,
        ),
        &server("tool_search_tool_bm25", ServerTool::ToolSearch, BM25),
        &server(
            "tool_search_tool_bm25_20251119",
            ServerTool::ToolSearch,
            BM25,
        ),
        &server("tool_search_tool_regex", ServerTool::ToolSearch, REGEX),
        &server(
            "tool_search_tool_regex_20251119",
            ServerTool::ToolSearch,
            REGEX,
        ),
    ],
};

/// The domain lists of the web tools, each a list or `null`.
const DOMAINS: ((&str, Shape), (&str, Shape)) = (
    (
        "allowed_domains",
        Shape::Nullable(&Shape::List(&Shape::Scalar)),
    ),
    (
        "blocked_domains",
        Shape::Nullable(&Shape::List(&Shape::Scalar)),
    ),
);

const WEB_SEARCH: &[(&str, Shape)] = &[
    ("name", Shape::OneOf(&["web_search"])),
    ALLOWED_CALLERS,
    DOMAINS.0,
    DOMAINS.1,
    CACHE_FIELD,
    ("defer_loading", Shape::Scalar),
    ("max_uses", Shape::Nullable(&Shape::Scalar)),
    ("strict", Shape::Scalar),
    (
        "user_location",
        Shape::Nullable(&Shape::Tagged(&USER_LOCATION)),
    ),
];

const WEB_SEARCH_20260318: &[(&str, Shape)] = &[
    ("name", Shape::OneOf(&["web_search"])),
    ALLOWED_CALLERS,
    DOMAINS.0,
    DOMAINS.1,
    CACHE_FIELD,
    ("defer_loading", Shape::Scalar),
    ("max_uses", Shape::Nullable(&Shape::Scalar)),
    ("response_inclusion", Shape::OneOf(&["full", "excluded"])),
    ("strict", Shape::Scalar),
    (
        "user_location",
        Shape::Nullable(&Shape::Tagged(&USER_LOCATION)),
    ),
];

static USER_LOCATION: Tags = Tags {
    place: "user_location",
    variants: &[&variant(
        "approximate",
        &[
            ("city", Shape::Nullable(&Shape::Scalar)),
            ("country", Shape::Nullable(&Shape::Scalar)),
            ("region", Shape::Nullable(&Shape::Scalar)),
            ("timezone", Shape::Nullable(&Shape::Scalar)),
        ],
    )],
};

const WEB_FETCH: &[(&str, Shape)] = &[
    ("name", Shape::OneOf(&["web_fetch"])),
    ALLOWED_CALLERS,
    DOMAINS.0,
    DOMAINS.1,
    CACHE_FIELD,
    (
        "citations",
        Shape::Nullable(&Shape::Object(&CITATIONS_CONFIG)),
    ),
    ("defer_loading", Shape::Scalar),
    ("max_content_tokens", Shape::Nullable(&Shape::Scalar)),
    ("max_uses", Shape::Nullable(&Shape::Scalar)),
    ("strict", Shape::Scalar),
    ("url_sources", Shape::Nullable(&Shape::Object(&URL_SOURCES))),
];

const WEB_FETCH_20260309: &[(&str, Shape)] = &[
    ("name", Shape::OneOf(&["web_fetch"])),
    ALLOWED_CALLERS,
    DOMAINS.0,
    DOMAINS.1,
    CACHE_FIELD,
    (
        "citations",
        Shape::Nullable(&Shape::Object(&CITATIONS_CONFIG)),
    ),
    ("defer_loading", Shape::Scalar),
    ("max_content_tokens", Shape::Nullable(&Shape::Scalar)),
    ("max_uses", Shape::Nullable(&Shape::Scalar)),
    ("strict", Shape::Scalar),
    ("url_sources", Shape::Nullable(&Shape::Object(&URL_SOURCES))),
    ("use_cache", Shape::Scalar),
];

const WEB_FETCH_20260318: &[(&str, Shape)] = &[
    ("name", Shape::OneOf(&["web_fetch"])),
    ALLOWED_CALLERS,
    DOMAINS.0,
    DOMAINS.1,
    CACHE_FIELD,
    (
        "citations",
        Shape::Nullable(&Shape::Object(&CITATIONS_CONFIG)),
    ),
    ("defer_loading", Shape::Scalar),
    ("max_content_tokens", Shape::Nullable(&Shape::Scalar)),
    ("max_uses", Shape::Nullable(&Shape::Scalar)),
    ("response_inclusion", Shape::OneOf(&["full", "excluded"])),
    ("strict", Shape::Scalar),
    ("url_sources", Shape::Nullable(&Shape::Object(&URL_SOURCES))),
    ("use_cache", Shape::Scalar),
];

/// Which earlier results web fetch may take URLs from. Each source narrows that set.
static URL_SOURCES: Table = Table {
    place: "url_sources",
    fields: &[
        ("client_tool_results", Shape::Tagged(&URL_SOURCE_FILTER)),
        ("server_tool_results", Shape::Tagged(&URL_SOURCE_FILTER)),
        ("user_input", Shape::Tagged(&URL_SOURCE_ALL_OR_NONE)),
    ],
};

static URL_SOURCE_FILTER: Tags = Tags {
    place: "url_sources",
    variants: &[
        &variant("all", &[]),
        &variant("none", &[]),
        &variant(
            "only",
            &[("tools", Shape::List(&Shape::Tagged(&URL_SOURCE_TOOLS)))],
        ),
        &variant(
            "except",
            &[("tools", Shape::List(&Shape::Tagged(&URL_SOURCE_TOOLS)))],
        ),
    ],
};

static URL_SOURCE_ALL_OR_NONE: Tags = Tags {
    place: "url_sources",
    variants: &[&variant("all", &[]), &variant("none", &[])],
};

static URL_SOURCE_TOOLS: Tags = Tags {
    place: "url_sources.tools",
    variants: &[&variant("tool_reference", &[("name", Shape::Declared)])],
};

const CODE_EXECUTION: &[(&str, Shape)] = &[
    ("name", Shape::OneOf(&["code_execution"])),
    ALLOWED_CALLERS,
    CACHE_FIELD,
    ("defer_loading", Shape::Scalar),
    ("strict", Shape::Scalar),
];

const BM25: &[(&str, Shape)] = &[
    ("name", Shape::OneOf(&["tool_search_tool_bm25"])),
    ALLOWED_CALLERS,
    CACHE_FIELD,
    ("defer_loading", Shape::Scalar),
    ("strict", Shape::Scalar),
];

const REGEX: &[(&str, Shape)] = &[
    ("name", Shape::OneOf(&["tool_search_tool_regex"])),
    ALLOWED_CALLERS,
    CACHE_FIELD,
    ("defer_loading", Shape::Scalar),
    ("strict", Shape::Scalar),
];

/// The names server tools go by. A reference may name one of these, or one of these followed by
/// `_` and a digit, only when the body declares it, so an opened tool is reached only through
/// its own entry.
pub(super) const SERVER_TOOL_NAMES: &[&str] = &[
    "web_search",
    "web_fetch",
    "code_execution",
    "bash_code_execution",
    "text_editor_code_execution",
    "tool_search_tool_regex",
    "tool_search_tool_bm25",
    "advisor",
];

/// Names the reference documents that the rule refuses wherever they appear: fields, block,
/// source and tool types, and callers. A refusal names one of these, or one the tables allow
/// elsewhere, and logs any other name as `unknown`.
pub(super) const REFUSED_NAMES: &[&str] = &[
    // Fields of the body.
    "mcp_servers",
    "diagnostics",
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
    "tool_definition",
    // Tools and callers.
    "mcp_toolset",
    "advisor_20260301",
    "advisor",
    "browser_toolset_20260801",
    "computer_toolset_20260801",
    "wait_20261101",
    "code_execution_20250825",
    "code_execution_20260120",
    "code_execution_20260521",
];
