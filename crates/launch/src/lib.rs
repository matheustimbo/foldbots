//! Starts a bot's provider in the jail, over the `.git` filter's view of its project.
//!
//! (Docs: written with the end-to-end results.)

#![cfg_attr(
    not(test),
    deny(
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::unreachable,
        clippy::todo,
        clippy::unimplemented
    )
)]

pub mod botgit;
pub mod inner;
pub mod mcp;
pub mod mounts;
pub mod owner;
pub mod protect;
pub mod run;
pub mod settings;

/// The paths the filter would protect in the settings' project, and why, as JSON. Changes
/// nothing.
pub fn plan(settings: &settings::Settings) -> Result<String, owner::Error> {
    let git = owner::Git {
        program: settings.tools.git.clone(),
        env: Vec::new(),
    };
    owner::read(&git, &settings.project)?;
    let protected = protect::find(&git, &settings.project, &settings.protect)?;
    Ok(serde_json::json!({ "protected": protected }).to_string())
}
