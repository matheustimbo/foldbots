//! `task_steps`: what a bot says of the work it is at. The steps go no further than the call: whoever
//! follows the bot's turn reads them there.

use serde::Deserialize;
use serde_json::{Value, json};

pub const NAME: &str = "task_steps";

/// The longest title of a task, and the longest of its steps, in characters.
pub const MAX_STEP: usize = 120;
/// The most steps of a task.
pub const MAX_STEPS: usize = 12;

/// When and how a bot is to call it.
pub const DESCRIPTION: &str = "Show your owner the steps of the work they asked for. Call it before you \
     begin, when the work takes several steps: a short title, and all the steps in \
     order, in the language your owner writes in. Call it again each time a step is \
     done, with the whole list. Your owner follows the work by it and sees no other \
     list of yours, and it is what you get back if you are cut in the middle. Say \
     that a step is done only once it is, and say it of the last one before your \
     last answer: steps that are left tell your owner that you stopped early. Do \
     not call it for a question, however much you read to answer it, or for work \
     of one step.";

pub fn schema() -> Value {
    let line = || json!({ "type": "string", "minLength": 1, "maxLength": MAX_STEP });
    let object = |properties: Value, required: &[&str]| {
        json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        })
    };
    let step = object(
        json!({ "text": line(), "done": { "type": "boolean" } }),
        &["text", "done"],
    );
    object(
        json!({
            "title": line(),
            "steps": { "type": "array", "minItems": 1, "maxItems": MAX_STEPS, "items": step },
        }),
        &["title", "steps"],
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Steps {
    title: String,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    text: String,
    /// Only its type is checked.
    #[serde(rename = "done")]
    _done: bool,
}

/// Whether these arguments are steps within the limits: exactly the fields of [`schema`], each of its type.
pub fn fit(arguments: Value) -> bool {
    let Ok(Steps { title, steps }) = serde_json::from_value(arguments) else {
        return false;
    };
    // The central service has the same rule, and would drop what it refuses unheard.
    let line = |text: &str| text.chars().count() <= MAX_STEP && client_contract::is_label(text);
    line(&title)
        && (1..=MAX_STEPS).contains(&steps.len())
        && steps.iter().all(|step| line(&step.text))
}

/// What a bot is told of steps that [`fit`].
pub fn noted() -> Value {
    json!({ "noted": true })
}
