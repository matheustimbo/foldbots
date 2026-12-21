//! The tools a bot sees, one row each: name, description, schema, and the parse from a call's
//! arguments to a `Call`. Another tool family is more rows here and more `Call` variants.

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::engine::{Launch, ProjectId, ThreadId};
use crate::log::Operation;

/// The longest prompt a launch takes, in characters.
pub const MAX_PROMPT: usize = 4000;
/// The longest title a launch takes, in characters.
pub const MAX_TITLE: usize = 80;
/// The longest authorization a launch takes, in bytes.
const MAX_AUTHORIZATION: usize = 64;

/// A tool call the broker understood. Every field is typed and bounded; nothing else of what the
/// bot sent survives the parse.
#[derive(Debug)]
pub(crate) enum Call {
    ListProjects,
    ListThreads {
        project: Option<ProjectId>,
    },
    ReadThread {
        thread: ThreadId,
    },
    Launch {
        launch: Launch,
        authorization: Option<String>,
    },
}

impl Call {
    pub(crate) fn operation(&self) -> Operation {
        match self {
            Call::ListProjects => Operation::ListProjects,
            Call::ListThreads { .. } => Operation::ListThreads,
            Call::ReadThread { .. } => Operation::ReadThread,
            Call::Launch { .. } => Operation::LaunchThread,
        }
    }
}

struct Tool {
    name: &'static str,
    operation: Operation,
    description: &'static str,
    schema: fn() -> Value,
    parse: fn(Value) -> Option<Call>,
}

const TOOLS: [Tool; 4] = [
    Tool {
        name: "project_list",
        operation: Operation::ListProjects,
        description: "List the projects this bot may reach, with what it may do in each.",
        schema: || object(json!({}), &[]),
        parse: |args| {
            let NoArgs {} = strict(args)?;
            Some(Call::ListProjects)
        },
    },
    Tool {
        name: "thread_list",
        operation: Operation::ListThreads,
        description: "List the threads of one project this bot may read, or of all of them.",
        schema: || object(json!({ "projectId": id() }), &[]),
        parse: |args| {
            let ListArgs { project_id } = strict(args)?;
            Some(Call::ListThreads {
                project: project_id,
            })
        },
    },
    Tool {
        name: "thread_read",
        operation: Operation::ReadThread,
        description: "Read one thread's title and its newest messages.",
        schema: || object(json!({ "threadId": id() }), &["threadId"]),
        parse: |args| {
            let ReadArgs { thread_id } = strict(args)?;
            Some(Call::ReadThread { thread: thread_id })
        },
    },
    Tool {
        name: "thread_launch",
        operation: Operation::LaunchThread,
        description: "Start a new thread in a project this bot may launch in. It runs as this \
                      bot, with no more reach than this bot. An authorization from the owner \
                      allows one launch with exactly the values it was made for.",
        schema: || {
            object(
                json!({
                    "projectId": id(),
                    "prompt": text(MAX_PROMPT),
                    "title": text(MAX_TITLE),
                    "authorization": {
                        "type": "string", "minLength": 1, "maxLength": MAX_AUTHORIZATION,
                    },
                }),
                &["projectId", "prompt"],
            )
        },
        parse: |args| {
            let LaunchArgs {
                project_id,
                prompt,
                title,
                authorization,
            } = strict(args)?;
            let fits = |text: &str, max| (1..=max).contains(&text.chars().count());
            let fine = fits(&prompt, MAX_PROMPT)
                && title.as_deref().is_none_or(|t| fits(t, MAX_TITLE))
                && authorization
                    .as_deref()
                    .is_none_or(|a| (1..=MAX_AUTHORIZATION).contains(&a.len()));
            fine.then_some(Call::Launch {
                launch: Launch {
                    project: project_id,
                    title,
                    prompt,
                },
                authorization,
            })
        },
    },
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArgs {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ListArgs {
    #[serde(default)]
    project_id: Option<ProjectId>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ReadArgs {
    thread_id: ThreadId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct LaunchArgs {
    project_id: ProjectId,
    prompt: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    authorization: Option<String>,
}

/// Arguments that fit `T` exactly: no unknown key and no wrong type. A key the bot repeated was
/// already folded to its last value when the message was read, and that value is the one checked
/// and used.
fn strict<T: DeserializeOwned>(args: Value) -> Option<T> {
    serde_json::from_value(args).ok()
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn id() -> Value {
    json!({ "type": "string", "pattern": "^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$" })
}

fn text(max: usize) -> Value {
    json!({ "type": "string", "minLength": 1, "maxLength": max })
}

/// The `tools/list` result.
pub(crate) fn list() -> Value {
    let tools: Vec<Value> = TOOLS
        .iter()
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": (tool.schema)(),
            })
        })
        .collect();
    json!({ "tools": tools })
}

/// Why a tool call did not parse.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unparsed {
    NotATool,
    BadArguments(Operation),
}

/// Reads a tool call. Missing arguments read as an empty object.
pub(crate) fn parse(name: &str, arguments: Option<Value>) -> Result<Call, Unparsed> {
    let tool = TOOLS
        .iter()
        .find(|tool| tool.name == name)
        .ok_or(Unparsed::NotATool)?;
    let arguments = arguments.unwrap_or_else(|| json!({}));
    (tool.parse)(arguments).ok_or(Unparsed::BadArguments(tool.operation))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_schema_names_exactly_the_fields_its_parse_takes() {
        let listed = list();
        let tools = listed["tools"].as_array().expect("tools");
        assert_eq!(tools.len(), TOOLS.len());
        for tool in tools {
            let name = tool["name"].as_str().expect("name");
            let properties = tool["inputSchema"]["properties"]
                .as_object()
                .expect("properties");
            let mut full = serde_json::Map::new();
            for (key, schema) in properties {
                // An id where the schema has a pattern, plain text elsewhere.
                let value = if schema.get("pattern").is_some() {
                    "p1"
                } else {
                    "x"
                };
                full.insert(key.clone(), json!(value));
            }
            assert!(
                parse(name, Some(Value::Object(full.clone()))).is_ok(),
                "{name}"
            );
            // A schema that allows an empty string where the parse refuses one, or the other
            // way round, would tell a client a call is valid when it is not.
            for key in properties.keys() {
                let mut empty = full.clone();
                empty.insert(key.clone(), json!(""));
                let parsed = parse(name, Some(Value::Object(empty))).is_ok();
                let schema = &properties[key];
                let schema_allows = schema.get("pattern").is_none()
                    && schema.get("minLength").is_none_or(|min| *min == json!(0));
                assert_eq!(parsed, schema_allows, "{name}.{key}");
            }
            full.insert("extra".into(), json!("x"));
            assert!(parse(name, Some(Value::Object(full))).is_err(), "{name}");
        }
    }
}
