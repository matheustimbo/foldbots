//! The tools a bot sees, one row each: name, description, schema, and the parse from a call's
//! arguments to a `Call`. Another tool family is more rows here and more `Call` variants.

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::engine::{Launch, ProjectId, ThreadId};
use crate::git::{BranchName, MAX_BRANCH_LEN, MAX_REMOTE_LEN, RemoteName};
use crate::log::Operation;

/// The longest prompt a launch takes, in characters.
pub const MAX_PROMPT: usize = 4000;
/// The longest title a launch takes, in characters.
pub const MAX_TITLE: usize = 80;
/// The longest title of a task, and the longest of its steps, in characters.
pub const MAX_STEP: usize = 120;
/// The most steps of a task.
pub const MAX_STEPS: usize = 12;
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
    Git(GitCall),
    /// The steps of the work the bot is at, which fit. They go no further than this.
    TaskSteps,
}

/// A git call: the project, what the bot asks, and the owner's authorization if it has one.
#[derive(Debug)]
pub(crate) struct GitCall {
    pub(crate) project: ProjectId,
    pub(crate) request: GitRequest,
    pub(crate) authorization: Option<String>,
}

/// What a bot asks of git, before the broker knows the commit.
#[derive(Debug)]
pub(crate) enum GitRequest {
    Import {
        branch: BranchName,
        force: bool,
    },
    Publish {
        branch: BranchName,
        remote: RemoteName,
        target: BranchName,
        force: bool,
    },
}

impl Call {
    pub(crate) fn operation(&self) -> Operation {
        match self {
            Call::ListProjects => Operation::ListProjects,
            Call::ListThreads { .. } => Operation::ListThreads,
            Call::ReadThread { .. } => Operation::ReadThread,
            Call::Launch { .. } => Operation::LaunchThread,
            Call::Git(GitCall {
                request: GitRequest::Import { .. },
                ..
            }) => Operation::ImportBranch,
            Call::Git(GitCall {
                request: GitRequest::Publish { .. },
                ..
            }) => Operation::PublishBranch,
            Call::TaskSteps => Operation::TaskSteps,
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

const TOOLS: [Tool; 7] = [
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
                    "authorization": authorization(),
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
    Tool {
        name: "git_import",
        operation: Operation::ImportBranch,
        description: "Bring one of this bot's branches, at the commit it names now, to the owner's \
                      repository, in this bot's own namespace there. The commits are checked \
                      first. Unless this bot's rule allows it, the answer says it waits for the \
                      owner, whose authorization then allows exactly that commit once.",
        schema: || {
            object(
                json!({
                    "projectId": id(),
                    "branch": text(MAX_BRANCH_LEN),
                    "force": { "type": "boolean" },
                    "authorization": authorization(),
                }),
                &["projectId", "branch"],
            )
        },
        parse: |args| {
            let ImportArgs {
                project_id,
                branch,
                force,
                authorization,
            } = strict(args)?;
            granted(&authorization)?;
            Some(Call::Git(GitCall {
                project: project_id,
                request: GitRequest::Import { branch, force },
                authorization,
            }))
        },
    },
    Tool {
        name: "git_publish",
        operation: Operation::PublishBranch,
        description: "Push a branch this bot imported to a branch of one of the owner's remotes, \
                      by the remote's name. Unless this bot's rule allows it, the answer says it \
                      waits for the owner, whose authorization then allows exactly that commit \
                      and target once.",
        schema: || {
            object(
                json!({
                    "projectId": id(),
                    "branch": text(MAX_BRANCH_LEN),
                    "remote": text(MAX_REMOTE_LEN),
                    "target": text(MAX_BRANCH_LEN),
                    "force": { "type": "boolean" },
                    "authorization": authorization(),
                }),
                &["projectId", "branch", "remote", "target"],
            )
        },
        parse: |args| {
            let PublishArgs {
                project_id,
                branch,
                remote,
                target,
                force,
                authorization,
            } = strict(args)?;
            granted(&authorization)?;
            Some(Call::Git(GitCall {
                project: project_id,
                request: GitRequest::Publish {
                    branch,
                    remote,
                    target,
                    force,
                },
                authorization,
            }))
        },
    },
    Tool {
        name: "task_steps",
        operation: Operation::TaskSteps,
        description: "Show your owner the steps of the work they asked for. Call it before you \
                      begin, when the work takes several steps: a short title, and all the steps in \
                      order, in the language your owner writes in. Call it again each time a step is \
                      done, with the whole list. Your owner follows the work by it and sees no other \
                      list of yours, and it is what you get back if you are cut in the middle. Say \
                      that a step is done only once it is, and say it of the last one before your \
                      last answer: steps that are left tell your owner that you stopped early. Do \
                      not call it for a question, however much you read to answer it, or for work \
                      of one step.",
        schema: || {
            let line = || json!({ "type": "string", "minLength": 1, "maxLength": MAX_STEP });
            let step = object(
                json!({ "text": line(), "done": { "type": "boolean" } }),
                &["text", "done"],
            );
            object(
                json!({
                    "title": line(),
                    "steps": {
                        "type": "array", "minItems": 1, "maxItems": MAX_STEPS, "items": step
                    },
                }),
                &["title", "steps"],
            )
        },
        parse: |args| {
            let StepsArgs { title, steps } = strict(args)?;
            // The central service has the same rule, and would drop what it refuses unheard.
            let line =
                |text: &str| text.chars().count() <= MAX_STEP && client_contract::is_label(text);
            let fine = line(&title)
                && (1..=MAX_STEPS).contains(&steps.len())
                && steps.iter().all(|step| line(&step.text));
            fine.then_some(Call::TaskSteps)
        },
    },
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepsArgs {
    title: String,
    steps: Vec<StepArgs>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepArgs {
    text: String,
    /// Only its type is checked.
    #[serde(rename = "done")]
    _done: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ImportArgs {
    project_id: ProjectId,
    branch: BranchName,
    #[serde(default)]
    force: bool,
    #[serde(default)]
    authorization: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PublishArgs {
    project_id: ProjectId,
    branch: BranchName,
    remote: RemoteName,
    target: BranchName,
    #[serde(default)]
    force: bool,
    #[serde(default)]
    authorization: Option<String>,
}

/// An authorization of the length any tool takes, or none.
fn granted(authorization: &Option<String>) -> Option<()> {
    authorization
        .as_deref()
        .is_none_or(|a| (1..=MAX_AUTHORIZATION).contains(&a.len()))
        .then_some(())
}

fn authorization() -> Value {
    json!({ "type": "string", "minLength": 1, "maxLength": MAX_AUTHORIZATION })
}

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
                let value = match (schema["type"].as_str(), schema.get("pattern")) {
                    (Some("boolean"), _) => json!(true),
                    (Some("array"), _) => json!([{ "text": "x", "done": true }]),
                    (_, Some(_)) => json!("p1"),
                    _ => json!("x"),
                };
                full.insert(key.clone(), value);
            }
            assert!(
                parse(name, Some(Value::Object(full.clone()))).is_ok(),
                "{name}"
            );
            // A schema that allows an empty string where the parse refuses one, or the other
            // way round, would tell a client a call is valid when it is not.
            for key in properties.keys() {
                if properties[key]["type"] != "string" {
                    continue;
                }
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
