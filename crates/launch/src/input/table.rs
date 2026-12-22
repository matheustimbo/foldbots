//! Every message the provider may receive on its standard input, field by field. It names the
//! provider's protocol: what is not here ends the session.
//!
//! Observed in recorded sessions, or, where no session showed it, read in the sender's code; the
//! research that made the table says which.

use super::shape::Fields;
use super::shape::Need::{May, Must};
use super::shape::Shape::{
    self, Bool, Digits, Dropped, Emptied, Free, List, Map, Null, Object, One, OneOf, Tagged, Text,
    Whole, Word,
};

/// The longest line, in bytes: a `user` line, whose attachments take up to 28 MiB.
pub const LINE: usize = 34 << 20;

/// The longest line of any other type.
pub const CONTROL: usize = 1 << 20;

const ID: Shape = Text(128);
const TITLE: Shape = Text(4096);
const HOOKS: Shape = List(&Object(&[("hookCallbackIds", Must, List(&ID, 8))]), 8);
/// The provider's effort levels.
pub const EFFORTS: &[&str] = &["low", "medium", "high", "xhigh", "max"];
const EFFORT: Shape = Word(EFFORTS);
const SWITCH: Shape = OneOf(&[Bool, Null]);

/// The provider's permission modes.
pub const MODES: &[&str] = &[
    "default",
    "acceptEdits",
    "plan",
    "bypassPermissions",
    "dontAsk",
    "auto",
];
const MODE: Shape = Word(MODES);

pub static MESSAGE: Shape = Tagged(
    "type",
    &[
        (
            "control_request",
            &[("request_id", Must, ID), ("request", Must, REQUEST)],
        ),
        ("control_response", &[("response", Must, RESPONSE)]),
        (
            "user",
            &[
                (
                    "message",
                    Must,
                    Object(&[("role", Must, Word(&["user"])), ("content", Must, CONTENT)]),
                ),
                ("parent_tool_use_id", Must, Null),
                ("uuid", May, ID),
                ("priority", May, Word(&["next"])),
                ("client_composed", May, Bool),
            ],
        ),
    ],
);

const REQUEST: Shape = Tagged(
    "subtype",
    &[
        (
            "initialize",
            &[
                (
                    "hooks",
                    May,
                    Object(&[("SubagentStart", May, HOOKS), ("Stop", May, HOOKS)]),
                ),
                // Instructions about tools the bot does not have. Its own come with our settings.
                ("appendSystemPrompt", May, Dropped),
                ("systemPrompt", May, One(&Text(0))),
                ("title", May, TITLE),
                ("promptSuggestions", May, Bool),
                (
                    "supportedDialogKinds",
                    May,
                    List(&Word(&["resume_return"]), 1),
                ),
            ],
        ),
        // The engine's tool servers and the owner's, with their credentials. The bot's own come
        // in the provider's arguments, and an empty list leaves those as they are.
        ("mcp_set_servers", &[("servers", Must, Emptied)]),
        ("interrupt", &[]),
        ("get_settings", &[]),
        ("mcp_status", &[]),
        ("list_permission_rules", &[]),
        ("get_usage", &[("skip_behaviors", May, Bool)]),
        ("get_context_usage", &[("detail", May, Word(&["summary"]))]),
        ("set_model", &[("model", May, Text(256))]),
        ("set_permission_mode", &[("mode", Must, MODE)]),
        (
            "apply_flag_settings",
            &[(
                "settings",
                Must,
                Object(&[
                    ("effortLevel", May, EFFORT),
                    ("fastMode", May, SWITCH),
                    ("ultracode", May, SWITCH),
                    ("precomputeCompactionEnabled", May, Bool),
                ]),
            )],
        ),
        (
            "rename_session",
            &[("title", Must, TITLE), ("source", Must, Word(&["host"]))],
        ),
        ("stop_task", &[("task_id", Must, ID)]),
        ("background_tasks", &[("tool_use_id", May, ID)]),
    ],
);

/// The window past which the provider compacts a session, in tokens.
const WINDOW: (u64, u64) = (100_000, 1_000_000);

/// The settings the provider's `--settings` argument may carry: the live ones above, and those
/// only a start has.
pub static START_SETTINGS: Shape = Object(&[
    ("effortLevel", May, EFFORT),
    ("fastMode", May, SWITCH),
    ("ultracode", May, SWITCH),
    ("precomputeCompactionEnabled", May, Bool),
    ("showThinkingSummaries", May, Bool),
    ("disableAllHooks", May, Bool),
    ("alwaysThinkingEnabled", May, Bool),
    ("autoCompactWindow", May, Whole(WINDOW.0, WINDOW.1)),
    // Skills the owner switched off.
    ("skillOverrides", May, Map(&Word(&["off"]), 1024)),
    // Names of the owner's tool servers, none of which the bot gets.
    ("deniedMcpServers", May, Dropped),
    // No other variable: one can carry a credential, or name a program or another host.
    (
        "env",
        May,
        Object(&[
            // The engine writes each family's own name there, and nothing else.
            ("ANTHROPIC_DEFAULT_OPUS_MODEL", May, Word(&["opus"])),
            ("ANTHROPIC_DEFAULT_SONNET_MODEL", May, Word(&["sonnet"])),
            ("ANTHROPIC_DEFAULT_HAIKU_MODEL", May, Word(&["haiku"])),
            ("ANTHROPIC_DEFAULT_FABLE_MODEL", May, Word(&["fable"])),
            ("ENABLE_TOOL_SEARCH", May, Word(&["true"])),
            (
                "CLAUDE_CODE_AUTO_COMPACT_WINDOW",
                May,
                Digits(WINDOW.0, WINDOW.1),
            ),
        ]),
    ),
]);

const RESPONSE: Shape = Tagged(
    "subtype",
    &[
        (
            "success",
            &[("request_id", Must, ID), ("response", Must, REPLY)],
        ),
        (
            "error",
            &[("request_id", Must, ID), ("error", Must, Text(1 << 16))],
        ),
    ],
);

const DECISION: Shape = Word(&["user_temporary", "user_permanent", "user_reject"]);

/// What a reply answers is not in it, so any of these may answer any request.
const REPLY: Shape = OneOf(&[
    // A permission, or a dialog.
    Tagged(
        "behavior",
        &[
            (
                "allow",
                &[
                    ("updatedInput", Must, Free(CONTROL)),
                    ("toolUseID", Must, ID),
                    ("decisionClassification", May, DECISION),
                    ("updatedPermissions", May, List(&PERMISSION, 64)),
                ],
            ),
            (
                "deny",
                &[
                    ("message", Must, Text(CONTROL)),
                    ("toolUseID", May, ID),
                    ("decisionClassification", May, DECISION),
                    ("interrupt", May, Bool),
                ],
            ),
            ("cancelled", &[]),
            (
                "completed",
                &[("result", Must, Word(&["continue", "compact", "never"]))],
            ),
        ],
    ),
    // A question a tool server asked the owner.
    Tagged(
        "action",
        &[
            ("accept", &[("content", May, Free(1 << 16))]),
            ("decline", &[("content", May, Free(1 << 16))]),
            ("cancel", &[("content", May, Free(1 << 16))]),
        ],
    ),
    // A hook.
    Object(&[("continue", Must, Bool)]),
    Object(&[(
        "hookSpecificOutput",
        Must,
        Object(&[
            ("hookEventName", Must, Word(&["SubagentStart"])),
            // As `appendSystemPrompt`, for a subagent.
            ("additionalContext", Must, Dropped),
        ]),
    )]),
    Object(&[]),
]);

const RULE_CHANGE: Fields = &[
    (
        "rules",
        Must,
        List(
            &Object(&[
                ("toolName", Must, Text(256)),
                ("ruleContent", May, Text(1 << 16)),
            ]),
            256,
        ),
    ),
    ("behavior", Must, Word(&["allow", "deny", "ask"])),
    ("destination", Must, SESSION),
];
const FOLDER_CHANGE: Fields = &[
    ("directories", Must, List(&Text(4096), 256)),
    ("destination", Must, SESSION),
];
/// Any other destination is a settings file, which outlives the session.
const SESSION: Shape = Word(&["session"]);

const PERMISSION: Shape = Tagged(
    "type",
    &[
        ("addRules", RULE_CHANGE),
        ("replaceRules", RULE_CHANGE),
        ("removeRules", RULE_CHANGE),
        ("addDirectories", FOLDER_CHANGE),
        ("removeDirectories", FOLDER_CHANGE),
        (
            "setMode",
            &[("mode", Must, MODE), ("destination", Must, SESSION)],
        ),
    ],
);

const CONTENT: Shape = OneOf(&[Text(LINE), List(&BLOCK, 256)]);

const BLOCK: Shape = Tagged(
    "type",
    &[
        ("text", &[("text", Must, Text(LINE))]),
        (
            "image",
            &[(
                "source",
                Must,
                Tagged(
                    "type",
                    &[(
                        "base64",
                        &[
                            (
                                "media_type",
                                Must,
                                Word(&["image/png", "image/jpeg", "image/gif", "image/webp"]),
                            ),
                            ("data", Must, Text(LINE)),
                        ],
                    )],
                ),
            )],
        ),
        (
            "document",
            &[(
                "source",
                Must,
                Tagged(
                    "type",
                    &[(
                        "base64",
                        &[
                            ("media_type", Must, Word(&["application/pdf"])),
                            ("data", Must, Text(LINE)),
                        ],
                    )],
                ),
            )],
        ),
    ],
);
