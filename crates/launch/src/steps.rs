//! The one tool of a bot with no wall: `foldbots-launch steps`, a tool server on standard input and output
//! that [`crate::open`] names to the provider. A bot with a wall has it from the broker, through its exit. Here there
//! is no exit, and none of the broker's other tools: no thread to start, nothing to publish, no permission.
//!
//! The name, the words and the limits are the broker's own ([`bot_tools::steps`]). The server keeps nothing and
//! tells nobody: whoever follows the bot's turn reads the steps in the call.

use std::io::{self, BufRead, Write};
use std::path::Path;

use bot_tools::message::{self, CallParams, Message};
use bot_tools::{SERVER, pictures, steps};
use serde_json::{Map, Value, json};

/// The word that has this program be the server.
pub const COMMAND: &str = "steps";

/// Where an administrator says which tool servers Claude Code has. While it is there, Claude Code takes none from
/// an argument, and does not start with one.
pub const MANAGED: &str = "/etc/claude-code/managed-mcp.json";

/// The server as the provider is told of it, or none where `managed` is there. `me` is this program. In the
/// provider it takes the place of one of the owner's with the same name.
pub fn servers(me: &str, managed: &Path) -> Map<String, Value> {
    let mut servers = Map::new();
    if managed.symlink_metadata().is_err() {
        // Without `alwaysLoad` the provider may keep back what the tool is for until the bot searches for it.
        let ours = json!({ "type": "stdio", "command": me, "args": [COMMAND], "alwaysLoad": true });
        servers.insert(SERVER.to_owned(), ours);
    }
    servers
}

/// Answers each line until the input ends. A line has no limit of its own: it comes from the bot's own provider,
/// and what it takes is the bot's own memory.
pub fn serve(input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    for line in input.split(b'\n') {
        if let Some(answer) = answer(&line?) {
            writeln!(output, "{answer}")?;
            output.flush()?;
        }
    }
    Ok(())
}

fn answer(line: &[u8]) -> Option<String> {
    if line.trim_ascii().is_empty() {
        return None;
    }
    let Some(asked) = Message::read(line) else {
        return Some(message::REFUSED.to_owned());
    };
    // A notification has no answer.
    let id = asked.id?;
    let result = match asked.method.as_str() {
        "initialize" => {
            message::initialize(asked.params.as_ref(), "foldbots-steps", pictures::OPEN)
        }
        "ping" => json!({}),
        "tools/list" => {
            let only = message::tool(steps::NAME, steps::DESCRIPTION, steps::schema());
            json!({ "tools": [only] })
        }
        "tools/call" => message::tool_result(noted(asked.params)),
        _ => {
            let error = json!({ "code": -32601, "message": "refused" });
            return Some(json!({ "jsonrpc": "2.0", "id": id, "error": error }).to_string());
        }
    };
    Some(message::envelope(&id, result).to_string())
}

fn noted(params: Option<Value>) -> Option<Value> {
    let call: CallParams = serde_json::from_value(params?).ok()?;
    let fits = call.name == steps::NAME && steps::fit(call.arguments.unwrap_or_default());
    fits.then(steps::noted)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Claude Code would not start at all with a server of ours there.
    #[test]
    fn an_administrators_list_of_servers_leaves_ours_out() {
        let dir = tempfile::tempdir().expect("a folder");
        let managed = dir.path().join("managed-mcp.json");
        assert_eq!(servers("/me", &managed).len(), 1);
        std::fs::write(&managed, "{}").expect("written");
        assert!(servers("/me", &managed).is_empty());
    }
}
