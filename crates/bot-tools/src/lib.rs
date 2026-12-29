//! What the two that give a bot tools have in common. The broker gives them through the exit of a bot
//! with a wall, over HTTP. The launcher gives a bot with no wall [`steps`] alone, over standard input and output.
//!
//! - [`steps`]: the tool by which a bot tells its owner the steps of its work. Both have it by the same
//!   name, words and limits, since whoever follows the bot's turn knows it by them.
//! - [`message`]: MCP's JSON-RPC messages, less how they travel.

pub mod message;
pub mod pictures;
pub mod steps;

/// The name under which the provider knows either one: a tool is `mcp__foldbots__<name>` to it.
pub const SERVER: &str = "foldbots";
