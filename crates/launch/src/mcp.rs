//! Removes named MCP servers from a provider's `--mcp-config` arguments before it starts, so a
//! credential the engine put there never enters the jail.

use std::fmt;

use serde_json::Value;

const FLAG: &str = "--mcp-config";

/// Why the arguments cannot be filtered. The launcher refuses to start the provider then.
#[derive(Debug, PartialEq, Eq)]
pub enum McpError {
    /// A `--mcp-config` value is not an inline JSON object, such as a file path. The launcher
    /// cannot tell what it names, so it does not pass it on.
    NotInline(usize),
    /// A `--mcp-config` value is a JSON object whose `mcpServers` is not an object.
    BadServers(usize),
    /// A `--mcp-config` flag with no value after it: the last argument, or one followed by `--`
    /// or another option. What the provider would take as its value is not the launcher's to
    /// guess.
    NoValue(usize),
}

impl fmt::Display for McpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            McpError::NotInline(at) => write!(
                f,
                "the provider's argument {at} is a {FLAG} value that is not an inline JSON object, so the servers to remove cannot be found in it"
            ),
            McpError::BadServers(at) => write!(
                f,
                "the provider's argument {at} is a {FLAG} value whose mcpServers is not an object"
            ),
            McpError::NoValue(at) => write!(
                f,
                "the provider's argument {at} is {FLAG} with no value after it, so the servers to remove cannot be found"
            ),
        }
    }
}

impl std::error::Error for McpError {}

/// Returns `args` with every server named in `strip` removed from each `--mcp-config` value.
///
/// The provider is assumed to read `--mcp-config` as a variadic option: a value follows the
/// flag as the next arguments up to one that starts with `-`, or comes in one argument as
/// `--mcp-config=VALUE`, which bare arguments after it extend the same way. Each must be a JSON
/// object; its `mcpServers` object loses the named keys and the rest is passed on. A flag with
/// no value after it stops the start, as does a value that is not such an object.
///
/// Every occurrence of the flag is read so, wherever it stands: after `--`, or as what looks
/// like another option's value. The launcher does not know which options of the provider take
/// a value, and a `--` can be one (`--prompt -- --mcp-config {...}` passed a server through
/// when scanning stopped at `--`). The price: a legitimate argument that is literally
/// `--mcp-config`, such as a prompt, stops the start unless inline JSON config follows it.
/// The flag and the server names match by their exact bytes. With nothing to strip, the
/// arguments pass unchanged and unread.
pub fn strip_servers(args: &[String], strip: &[String]) -> Result<Vec<String>, McpError> {
    if strip.is_empty() {
        return Ok(args.to_vec());
    }
    let mut out = Vec::with_capacity(args.len());
    // After the flag or its `=` form: bare arguments are values.
    let mut in_values = false;
    // After the bare flag, until its first value: where that flag is.
    let mut owed: Option<usize> = None;
    for (at, arg) in args.iter().enumerate() {
        let value = arg.strip_prefix(&format!("{FLAG}="));
        let bare = !arg.starts_with('-');
        if let Some(flag) = owed.filter(|_| !(in_values && bare)) {
            return Err(McpError::NoValue(flag));
        }
        if arg == FLAG {
            owed = Some(at);
            in_values = true;
            out.push(arg.clone());
        } else if let Some(value) = value {
            in_values = true;
            out.push(format!("{FLAG}={}", strip_one(value, strip, at)?));
        } else if in_values && bare {
            owed = None;
            out.push(strip_one(arg, strip, at)?);
        } else {
            in_values = false;
            out.push(arg.clone());
        }
    }
    match owed {
        Some(flag) => Err(McpError::NoValue(flag)),
        None => Ok(out),
    }
}

fn strip_one(value: &str, strip: &[String], at: usize) -> Result<String, McpError> {
    let Ok(Value::Object(mut config)) = serde_json::from_str::<Value>(value) else {
        return Err(McpError::NotInline(at));
    };
    match config.get_mut("mcpServers") {
        None => {}
        Some(Value::Object(servers)) => {
            for name in strip {
                servers.remove(name);
            }
        }
        Some(_) => return Err(McpError::BadServers(at)),
    }
    Ok(Value::Object(config).to_string())
}

#[cfg(test)]
mod tests {
    use super::{McpError, strip_servers};

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    fn strip(items: &[&str]) -> Vec<String> {
        strip_servers(&args(items), &args(&["engine"])).expect("filtered")
    }

    const BOTH: &str = r#"{"mcpServers":{"engine":{"type":"http","headers":{"Authorization":"Bearer secret-token"}},"own":{"command":"x"}}}"#;

    fn servers(value: &str) -> Vec<String> {
        let parsed: serde_json::Value = serde_json::from_str(value).expect("JSON");
        let mut names: Vec<String> = parsed["mcpServers"]
            .as_object()
            .expect("servers")
            .keys()
            .cloned()
            .collect();
        names.sort();
        names
    }

    #[test]
    fn the_named_server_is_removed_and_the_others_stay() {
        let out = strip(&["-p", "--mcp-config", BOTH, "--verbose"]);
        assert_eq!(out[..2], args(&["-p", "--mcp-config"]));
        assert_eq!(servers(&out[2]), ["own"]);
        assert!(!out[2].contains("secret-token"));
        assert_eq!(out[3], "--verbose");
    }

    #[test]
    fn the_equals_form_and_several_values_are_filtered() {
        let out = strip(&[&format!("--mcp-config={BOTH}")]);
        let value = out[0].strip_prefix("--mcp-config=").expect("kept the flag");
        assert_eq!(servers(value), ["own"]);
        let out = strip(&["--mcp-config", BOTH, BOTH, "--x", BOTH]);
        assert_eq!(servers(&out[1]), ["own"]);
        assert_eq!(servers(&out[2]), ["own"]);
        assert_eq!(out[4], BOTH, "after the next option a value is no config");
    }

    #[test]
    fn a_value_that_is_not_inline_json_is_refused() {
        let error = strip_servers(
            &args(&["--mcp-config", "/home/u/mcp.json"]),
            &args(&["engine"]),
        )
        .expect_err("a path");
        assert_eq!(error, McpError::NotInline(1));
        let error = strip_servers(&args(&["--mcp-config=[1]"]), &args(&["engine"]))
            .expect_err("not an object");
        assert_eq!(error, McpError::NotInline(0));
        let error = strip_servers(
            &args(&["--mcp-config", r#"{"mcpServers":[]}"#]),
            &args(&["engine"]),
        )
        .expect_err("servers not an object");
        assert_eq!(error, McpError::BadServers(1));
    }

    /// A flag whose value the launcher did not parse never passes: at the end, before `--` or
    /// another option, or followed by bare values after its `=` form that are not config.
    #[test]
    fn a_flag_without_a_value_the_launcher_parsed_stops_the_start() {
        let refused = |items: &[&str]| strip_servers(&args(items), &args(&["engine"]));
        assert_eq!(refused(&["-p", "--mcp-config"]), Err(McpError::NoValue(1)));
        assert_eq!(
            refused(&["--mcp-config", "--", BOTH]),
            Err(McpError::NoValue(0))
        );
        assert_eq!(
            refused(&["--mcp-config", "--strict", BOTH]),
            Err(McpError::NoValue(0))
        );
        assert_eq!(
            refused(&["--mcp-config", BOTH, "--mcp-config"]),
            Err(McpError::NoValue(2))
        );
        let out = strip(&[&format!("--mcp-config={BOTH}"), BOTH, "--x"]);
        assert_eq!(servers(&out[1]), ["own"], "a bare value after the = form");
        assert_eq!(out[2], "--x");
        assert_eq!(
            refused(&[&format!("--mcp-config={BOTH}"), "hello"]),
            Err(McpError::NotInline(1))
        );
        assert_eq!(
            refused(&["--MCP-CONFIG", BOTH]).expect("not the flag"),
            args(&["--MCP-CONFIG", BOTH]),
            "names match by their exact bytes"
        );
    }

    /// Every occurrence of the flag is parsed, `--` or not: a reviewer passed a server through
    /// as `--prompt -- --mcp-config {...}`, where `--` was the prompt's value.
    #[test]
    fn every_flag_is_parsed_after_the_end_of_options_too() {
        let out = strip(&["--prompt", "--", "--mcp-config", BOTH]);
        assert_eq!(out[..3], args(&["--prompt", "--", "--mcp-config"]));
        assert_eq!(servers(&out[3]), ["own"]);
        assert!(!out[3].contains("secret-token"));
        let refused = |items: &[&str]| strip_servers(&args(items), &args(&["engine"]));
        assert_eq!(
            refused(&["--mcp-config", BOTH, "--", "--mcp-config", "not json"]),
            Err(McpError::NotInline(4))
        );
        assert_eq!(
            refused(&["--", "--mcp-config"]),
            Err(McpError::NoValue(1)),
            "a prompt that is the flag's name stops the start"
        );
        assert_eq!(
            refused(&["--mcp-config", "--", BOTH]),
            Err(McpError::NoValue(0))
        );
        let out = strip(&["--mcp-config", BOTH, "--", "x"]);
        assert_eq!(out[2..], args(&["--", "x"]), "an operand after -- passes");
    }

    #[test]
    fn with_nothing_to_strip_the_arguments_pass_unread() {
        let given = args(&["--mcp-config", "/a/path", "x"]);
        assert_eq!(strip_servers(&given, &[]).expect("unread"), given);
    }

    #[test]
    fn other_arguments_are_untouched() {
        let given = args(&["--model", "m", "--", BOTH]);
        assert_eq!(
            strip(
                &args(&["--model", "m", "--", BOTH])
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
            ),
            given
        );
    }
}
