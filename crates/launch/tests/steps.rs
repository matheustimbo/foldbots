//! `foldbots-launch steps`: the one tool of a bot with no wall, spoken to as a provider does. What the
//! bot is told of it is the broker's own (`bot_tools`), whose tests hold the words' limits.

#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::process::{Command, Stdio};

use bot_tools::{message, steps};
use serde_json::{Value, json};

/// What the server answers to these lines, and that it ends with them.
fn answers(lines: &[String]) -> Vec<Value> {
    let mut server = Command::new(env!("CARGO_BIN_EXE_foldbots-launch"))
        .arg("steps")
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    for line in lines {
        writeln!(input, "{line}").unwrap();
    }
    drop(input);
    let out = server.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stdout).unwrap();
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn ask(id: u32, method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

fn call(id: u32, name: &str, arguments: Value) -> String {
    ask(
        id,
        "tools/call",
        json!({"name": name, "arguments": arguments}),
    )
}

#[test]
fn a_provider_finds_one_tool_and_tells_its_steps() {
    let told = json!({"title": "A page", "steps": [{"text": "Read", "done": true}, {"text": "Write", "done": false}]});
    let said = answers(&[
        ask(
            0,
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {}}),
        ),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        ask(1, "ping", json!({})),
        ask(2, "tools/list", json!({})),
        call(3, "task_steps", told),
    ]);
    // A notification has no answer.
    assert_eq!(said.len(), 4, "{said:?}");
    assert_eq!(said[0]["id"], 0);
    assert_eq!(said[0]["result"]["protocolVersion"], "2025-06-18");
    // How the bot shows a picture, which no tool of the server's says.
    let told = said[0]["result"]["instructions"].as_str();
    assert_eq!(told, Some(bot_tools::pictures::OPEN));
    assert_eq!(said[1]["result"], json!({}));
    let only = message::tool("task_steps", steps::DESCRIPTION, steps::schema());
    assert_eq!(said[2]["result"], json!({"tools": [only]}));
    assert_eq!(said[3]["result"]["isError"], false);
    assert_eq!(said[3]["result"]["content"][0]["text"], r#"{"noted":true}"#);
}

/// None of the broker's other tools is here, and steps that the central service would drop are refused.
#[test]
fn anything_else_is_refused_and_the_server_goes_on() {
    let step = |text: &str| json!({"text": text, "done": false});
    let good = json!({"title": "A page", "steps": [step("Read")]});
    let mut lines = vec![];
    for name in [
        "project_list",
        "thread_list",
        "thread_read",
        "thread_launch",
        "git_import",
        "git_publish",
    ] {
        // With what `task_steps` takes, so that the name alone is what is wrong.
        lines.push(call(1, name, good.clone()));
    }
    for bad in [
        json!({}),
        json!({"title": "A page", "steps": []}),
        json!({"title": "A page", "steps": vec![step("Read"); 13]}),
        json!({"title": "A page", "steps": [step(&"x".repeat(121))]}),
        json!({"title": "Two\nlines", "steps": [step("Read")]}),
        json!({"title": "A page", "steps": [step("Read")], "more": 1}),
    ] {
        lines.push(call(1, "task_steps", bad));
    }
    let refused = lines.len();
    lines.push(ask(2, "resources/list", json!({})));
    lines.push("no message".to_owned());
    lines.push(call(3, "task_steps", good));
    let said = answers(&lines);
    assert_eq!(said.len(), refused + 3, "{said:?}");
    for answer in &said[..refused] {
        assert_eq!(answer["result"]["isError"], true, "{answer}");
    }
    // Who asked waits for its own number.
    assert_eq!(
        (&said[refused]["id"], &said[refused]["error"]["code"]),
        (&json!(2), &json!(-32601))
    );
    assert_eq!(said[refused + 1]["error"]["code"], -32600);
    assert_eq!(said[refused + 2]["result"]["isError"], false);
}
