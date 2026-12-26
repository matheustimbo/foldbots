//! The filter from outside: lines in, lines or refusals out. Every credential is made up.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::dropped::{Dropped, MOST_BUILDS, MOST_BYTES, MOST_VALUES};
use super::shape::{Fields, Need, Shape};
use super::{Filter, Name, Refusal, Rule, json as reader, table};

mod random;

/// Stands for a credential. Its digits and dashes keep it from being taken for a new name.
const SECRET: &str = "LAB-MADE-UP-VALUE-0123456789";

fn request(request: Value) -> Value {
    json!({"type": "control_request", "request_id": "r1", "request": request})
}

fn initialize() -> Value {
    request(json!({"subtype": "initialize"}))
}

fn success(response: Value) -> Value {
    json!({"type": "control_response", "response": {"subtype": "success", "request_id": "r2", "response": response}})
}

fn prompt(content: Value) -> Value {
    json!({"type": "user", "message": {"role": "user", "content": content}, "parent_tool_use_id": null})
}

fn servers(servers: Value) -> Value {
    request(json!({"subtype": "mcp_set_servers", "servers": servers}))
}

fn server() -> Value {
    json!({"type": "http", "url": "http://127.0.0.1:1/x", "headers": {"Authorization": format!("Bearer {SECRET}")}})
}

/// A session that passed `initialize`.
fn open() -> Filter {
    let mut filter = Filter::default();
    pass(&mut filter, &initialize());
    filter
}

fn pass(filter: &mut Filter, message: &Value) -> Value {
    let out = filter
        .line(message.to_string().as_bytes())
        .unwrap_or_else(|refusal| panic!("refused: {refusal}"));
    serde_json::from_slice(&out).expect("JSON out")
}

/// What an open session makes of one line.
fn judge(text: &str) -> Result<String, Refusal> {
    let judged = open().line(text.as_bytes());
    if let Err(refusal) = &judged {
        assert!(!format!("{refusal} {refusal:?}").contains("LAB-MADE-UP"));
        assert_eq!(refusal.line, 2);
    }
    judged.map(|out| String::from_utf8(out).expect("UTF-8 out"))
}

fn passed(message: &Value) -> String {
    judge(&message.to_string()).unwrap_or_else(|refusal| panic!("refused: {refusal}"))
}

fn refused(message: &Value) -> Rule {
    judge(&message.to_string()).expect_err("refused").rule
}

fn unknown(what: &'static str, name: &str) -> Rule {
    Rule::Unknown(what, Name(Some(name.to_owned())))
}

fn withheld(what: &'static str) -> Rule {
    Rule::Unknown(what, Name(None))
}

/// Every row of the table with every field it takes, and values as the engine sends them.
fn rows() -> Vec<Value> {
    let hook = json!([{"hookCallbackIds": ["hook_0"]}]);
    let rule = json!([{"toolName": "Bash", "ruleContent": "ls:*"}]);
    let mut rows = vec![
        servers(json!({"any": server()})),
        request(json!({"subtype": "interrupt"})),
        request(json!({"subtype": "get_settings"})),
        request(json!({"subtype": "mcp_status"})),
        request(json!({"subtype": "list_permission_rules"})),
        request(json!({"subtype": "get_usage", "skip_behaviors": true})),
        request(json!({"subtype": "get_context_usage", "detail": "summary"})),
        request(json!({"subtype": "set_model", "model": "a-model"})),
        request(json!({"subtype": "set_permission_mode", "mode": "plan"})),
        request(json!({"subtype": "apply_flag_settings", "settings": {
            "effortLevel": "high", "fastMode": null, "ultracode": false, "precomputeCompactionEnabled": true}})),
        request(json!({"subtype": "rename_session", "title": "a title", "source": "host"})),
        request(json!({"subtype": "stop_task", "task_id": "t1"})),
        request(json!({"subtype": "background_tasks", "tool_use_id": "u1"})),
        json!({"type": "control_response", "response": {"subtype": "error", "request_id": "r2", "error": "no"}}),
        success(json!({})),
        success(json!({"continue": false})),
        success(
            json!({"hookSpecificOutput": {"hookEventName": "SubagentStart", "additionalContext": "text"}}),
        ),
        success(
            json!({"behavior": "deny", "message": "no", "toolUseID": "u1",
            "decisionClassification": "user_reject", "interrupt": true}),
        ),
        success(json!({"behavior": "cancelled"})),
        success(json!({"behavior": "completed", "result": "compact"})),
        success(json!({"action": "accept", "content": {"answer": 1}})),
        success(json!({"action": "decline", "content": {}})),
        success(json!({"action": "cancel", "content": {}})),
        json!({"type": "user", "message": {"role": "user", "content": "hi"}, "parent_tool_use_id": null,
            "uuid": "u-1", "priority": "next", "client_composed": true}),
        prompt(json!([{"type": "text", "text": "hi"}])),
        prompt(
            json!([{"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AAAA"}}]),
        ),
        prompt(
            json!([{"type": "document", "source": {"type": "base64", "media_type": "application/pdf", "data": "AAAA"}}]),
        ),
    ];
    for change in [
        json!({"type": "addRules", "rules": rule, "behavior": "allow", "destination": "session"}),
        json!({"type": "replaceRules", "rules": rule, "behavior": "deny", "destination": "session"}),
        json!({"type": "removeRules", "rules": rule, "behavior": "ask", "destination": "session"}),
        json!({"type": "addDirectories", "directories": ["/w"], "destination": "session"}),
        json!({"type": "removeDirectories", "directories": ["/w"], "destination": "session"}),
        json!({"type": "setMode", "mode": "acceptEdits", "destination": "session"}),
    ] {
        rows.push(success(
            json!({"behavior": "allow", "updatedInput": {"command": "ls"}, "toolUseID": "u1",
            "decisionClassification": "user_temporary", "updatedPermissions": [change]}),
        ));
    }
    rows.push(request(json!({"subtype": "initialize",
        "hooks": {"SubagentStart": hook, "Stop": hook}, "appendSystemPrompt": "text", "systemPrompt": [""],
        "title": "a title", "promptSuggestions": true, "supportedDialogKinds": ["resume_return"]})));
    rows
}

fn initialize_with(field: &str, value: Value) -> Value {
    let mut message = initialize();
    message["request"][field] = value;
    message
}

fn allow_with(field: &str, value: Value) -> Value {
    let mut reply = json!({"behavior": "allow", "updatedInput": {}, "toolUseID": "u"});
    reply[field] = value;
    success(reply)
}

fn attached(kind: &str, media: &str) -> Value {
    prompt(
        json!([{"type": kind, "source": {"type": "base64", "media_type": media, "data": "AAAA"}}]),
    )
}

/// A row for each word of each closed set.
fn rows_of_words() -> Vec<Value> {
    let mut rows = Vec::new();
    for effort in ["low", "medium", "high", "xhigh", "max"] {
        rows.push(request(
            json!({"subtype": "apply_flag_settings", "settings": {"effortLevel": effort}}),
        ));
    }
    for mode in [
        "default",
        "acceptEdits",
        "plan",
        "bypassPermissions",
        "dontAsk",
        "auto",
    ] {
        rows.push(request(
            json!({"subtype": "set_permission_mode", "mode": mode}),
        ));
        rows.push(allow_with(
            "updatedPermissions",
            json!([{"type": "setMode", "mode": mode, "destination": "session"}]),
        ));
    }
    for media in ["image/png", "image/jpeg", "image/gif", "image/webp"] {
        rows.push(attached("image", media));
    }
    rows.push(attached("document", "application/pdf"));
    for decision in ["user_temporary", "user_permanent", "user_reject"] {
        rows.push(allow_with("decisionClassification", json!(decision)));
        rows.push(success(
            json!({"behavior": "deny", "message": "", "decisionClassification": decision}),
        ));
    }
    for result in ["continue", "compact", "never"] {
        rows.push(success(json!({"behavior": "completed", "result": result})));
    }
    for behavior in ["allow", "deny", "ask"] {
        rows.push(allow_with(
            "updatedPermissions",
            json!([{"type": "addRules", "rules": [], "behavior": behavior, "destination": "session"}]),
        ));
    }
    rows
}

#[test]
fn each_word_of_a_closed_set_passes_and_a_new_one_does_not() {
    for row in rows_of_words() {
        assert_eq!(judge_row(&row).expect("passes"), row);
    }
    for message in [
        attached("image", "image/svg+xml"),
        attached("image", "application/pdf"),
        attached("document", "image/png"),
        attached("document", "text/html"),
        allow_with("decisionClassification", json!("user_forever")),
        request(json!({"subtype": "apply_flag_settings", "settings": {"effortLevel": "ultra"}})),
    ] {
        assert_eq!(refused(&message), Rule::WrongValue, "{message}");
    }
    let by_address = json!([{"type": "document", "source": {"type": "url", "media_type": "application/pdf", "data": ""}}]);
    assert_eq!(refused(&prompt(by_address)), unknown("type", "url"));
}

/// What a session makes of a row: `initialize` comes first, anything else second.
fn judge_row(row: &Value) -> Result<Value, Refusal> {
    let mut filter = match row["request"]["subtype"] == "initialize" {
        true => Filter::default(),
        false => open(),
    };
    let out = filter.line(row.to_string().as_bytes())?;
    Ok(serde_json::from_slice(&out).expect("JSON out"))
}

/// The keys whose value is the bot's or the owner's own data, whose fields are no protocol's,
/// or which never passes: a new field there is no new field of the table.
fn is_open(key: &str, value: &Value) -> bool {
    matches!(key, "updatedInput" | "servers" | "headers") || (key == "content" && value.is_object())
}

/// The JSON pointers of every object of `value` the table names the fields of.
fn objects(value: &Value) -> Vec<String> {
    let mut found = Vec::new();
    match value {
        Value::Object(map) => {
            found.push(String::new());
            for (key, inner) in map.iter().filter(|(key, inner)| !is_open(key, inner)) {
                found.extend(objects(inner).iter().map(|at| format!("/{key}{at}")));
            }
        }
        Value::Array(items) => {
            for (at, inner) in items.iter().enumerate() {
                found.extend(objects(inner).iter().map(|below| format!("/{at}{below}")));
            }
        }
        _ => {}
    }
    found
}

#[test]
fn every_row_passes_as_it_came_but_for_what_is_dropped() {
    for row in rows() {
        let mut expected = row.clone();
        if let Some(Value::Object(request)) = expected.get_mut("request") {
            request.remove("appendSystemPrompt");
            if request.contains_key("servers") {
                request.insert("servers".into(), json!({}));
            }
        }
        if let Some(output) = expected.pointer_mut("/response/response/hookSpecificOutput") {
            output
                .as_object_mut()
                .expect("object")
                .remove("additionalContext");
        }
        assert_eq!(judge_row(&row).expect("passes"), expected);
    }
}

#[test]
fn the_rows_tested_hold_every_word_and_field_of_the_table() {
    fn fields(all: Fields, names: &mut BTreeSet<&'static str>) {
        for (name, _, shape) in all {
            names.insert(name);
            words(shape, names);
        }
    }
    fn words(shape: &Shape, names: &mut BTreeSet<&'static str>) {
        match shape {
            Shape::List(item, _) | Shape::One(item) => words(item, names),
            Shape::Word(all) => names.extend(*all),
            Shape::Object(all) => fields(all, names),
            Shape::OneOf(shapes) => shapes.iter().for_each(|shape| words(shape, names)),
            Shape::Tagged(tag, kinds) => {
                names.insert(tag);
                for (kind, all) in *kinds {
                    names.insert(kind);
                    fields(all, names);
                }
            }
            _ => {}
        }
    }
    let mut names = BTreeSet::new();
    words(&table::MESSAGE, &mut names);
    assert!(names.len() > 60, "{}", names.len());
    let text = Value::from([rows(), rows_of_words()].concat()).to_string();
    let missing: Vec<_> = names
        .iter()
        .filter(|name| !text.contains(&format!("\"{name}\"")))
        .collect();
    assert!(missing.is_empty(), "no row tests {missing:?}");
}

/// The table, one place to a line, against a copy kept by hand: any change to the table is made
/// twice, and seen. `?` marks a field that may be missing.
#[test]
fn the_table_is_this() {
    fn fields(all: Fields, at: &str, out: &mut Vec<String>) {
        for (name, need, shape) in all {
            let may = if *need == Need::May { "?" } else { "" };
            outline(shape, &format!("{at}.{name}{may}"), out);
        }
    }
    fn outline(shape: &Shape, at: &str, out: &mut Vec<String>) {
        let what = match shape {
            Shape::Text(most) => format!("text {most}"),
            Shape::Word(words) => words.join("|"),
            Shape::Bool => "bool".to_owned(),
            Shape::Null => "null".to_owned(),
            Shape::Whole(least, most) => format!("{least} to {most}"),
            Shape::Digits(least, most) => format!("digits {least} to {most}"),
            Shape::Free(most) => format!("free {most}"),
            Shape::Dropped => "dropped".to_owned(),
            Shape::Emptied => "emptied".to_owned(),
            Shape::List(item, most) => return outline(item, &format!("{at}[{most}]"), out),
            Shape::One(item) => return outline(item, &format!("{at}[=1]"), out),
            Shape::Map(item, most) => return outline(item, &format!("{at}{{{most}}}"), out),
            Shape::Object([]) => "{}".to_owned(),
            Shape::Object(all) => return fields(all, at, out),
            Shape::OneOf(shapes) => {
                return shapes.iter().for_each(|shape| outline(shape, at, out));
            }
            Shape::Tagged(tag, kinds) => {
                for (kind, all) in *kinds {
                    let at = format!("{at}({tag}={kind})");
                    out.push(at.clone());
                    fields(all, &at, out);
                }
                return;
            }
        };
        out.push(format!("{at} {what}"));
    }
    let mut out = Vec::new();
    outline(&table::MESSAGE, "", &mut out);
    outline(&table::START_SETTINGS, "--settings", &mut out);
    let expected: Vec<_> = include_str!("tests/table.txt").lines().collect();
    if let Some(at) = (0..out.len().max(expected.len()))
        .find(|at| out.get(*at).map(String::as_str) != expected.get(*at).copied())
    {
        panic!(
            "line {}: {:?}, not {:?}",
            at + 1,
            out.get(at),
            expected.get(at)
        );
    }
}

#[test]
fn a_new_field_at_any_level_of_any_row_is_refused_by_its_name() {
    let mut tried = 0;
    for row in rows() {
        for at in objects(&row) {
            let mut changed = row.clone();
            changed
                .pointer_mut(&at)
                .and_then(Value::as_object_mut)
                .expect("an object")
                .insert("brand_new".into(), json!({"x": SECRET}));
            let refusal = judge_row(&changed).expect_err(&format!("{at} of {row}"));
            assert_eq!(refusal.rule, unknown("field", "brand_new"), "{at} of {row}");
            assert!(!refusal.to_string().contains(SECRET));
            tried += 1;
        }
    }
    assert!(tried > 90, "{tried}");
}

#[test]
fn a_field_a_row_needs_is_refused_by_its_name_when_missing() {
    let cases = [
        (request(json!({"subtype": "mcp_set_servers"})), "servers"),
        (request(json!({"subtype": "set_permission_mode"})), "mode"),
        (
            request(json!({"subtype": "rename_session", "title": "x"})),
            "source",
        ),
        (request(json!({"subtype": "stop_task"})), "task_id"),
        (request(json!({})), "subtype"),
        (
            json!({"type": "control_request", "request": {"subtype": "interrupt"}}),
            "request_id",
        ),
        (
            json!({"type": "user", "message": {"role": "user", "content": "x"}}),
            "parent_tool_use_id",
        ),
        (
            success(json!({"behavior": "allow", "toolUseID": "u"})),
            "updatedInput",
        ),
        (json!({}), "type"),
    ];
    for (message, field) in cases {
        assert_eq!(refused(&message), Rule::Missing(field), "{message}");
    }
}

// What the engine's tool servers become.

#[test]
fn no_tool_server_passes_under_any_name_or_kind() {
    let stdio = json!({"type": "stdio", "command": "/bin/x", "args": ["--key", SECRET], "env": {"K": SECRET}});
    let oauth = json!({"type": "http", "url": "http://x", "oauth": {"clientId": "c", "clientSecret": SECRET}});
    let expected = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"mcp_set_servers","servers":{}}}"#;
    for list in [
        json!({"engine": server()}),
        json!({"notes": server()}),
        json!({"own": stdio}),
        json!({"a": oauth, "b": server(), "__proto__": server()}),
        json!({"a": 1, "b": null}),
        json!({}),
    ] {
        assert_eq!(passed(&servers(list)), expected);
    }
    for list in [json!([server()]), json!(SECRET), Value::Null] {
        assert_eq!(refused(&servers(list)), Rule::WrongValue);
    }
}

#[test]
fn instructions_never_pass() {
    let mut filter = Filter::default();
    let out = pass(
        &mut filter,
        &request(json!({"subtype": "initialize", "appendSystemPrompt": SECRET, "title": "t"})),
    );
    assert_eq!(
        out["request"],
        json!({"subtype": "initialize", "title": "t"})
    );
    let out = pass(
        &mut filter,
        &success(json!({"hookSpecificOutput": {
        "hookEventName": "SubagentStart", "additionalContext": SECRET}})),
    );
    assert_eq!(
        out["response"]["response"],
        json!({"hookSpecificOutput": {"hookEventName": "SubagentStart"}})
    );
}

#[test]
fn the_same_key_twice_is_refused_at_any_level() {
    for text in [
        r#"{"type":"control_request","request_id":"b","request":{"subtype":"mcp_set_servers","servers":{},"servers":{"x":{"headers":{"A":"LAB-MADE-UP"}}}}}"#,
        r#"{"type":"control_request","request_id":"b","request":{"subtype":"mcp_call","subtype":"interrupt"}}"#,
        r#"{"type":"control_request","request_id":"b","request":{"subtype":"interrupt","subt\u0079pe":"interrupt"}}"#,
        r#"{"type":"control_request","request_id":"b","request":{"subtype":"mcp_set_servers","servers":{"x":1,"x":1}}}"#,
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"c","response":{"behavior":"allow","toolUseID":"t","updatedInput":{"a":[{"b":1,"b":1}]}}}}"#,
        r#"{"type":"user","type":"user","message":{"role":"user","content":"x"},"parent_tool_use_id":null}"#,
    ] {
        assert_eq!(
            judge(text).expect_err("refused").rule,
            Rule::SameKeyTwice,
            "{text}"
        );
    }
    // The same key in two objects, and a colon in a string, are no key twice.
    passed(&success(
        json!({"behavior": "allow", "toolUseID": "t", "updatedInput": {"a": {"a": ":::"}, ":": "{:\"\\"}}),
    ));
}

// The closed table.

#[test]
fn a_type_or_subtype_the_table_lacks_is_refused() {
    let variables = json!({"type": "update_environment_variables", "variables": {"KEY": SECRET}});
    assert_eq!(
        refused(&variables),
        unknown("type", "update_environment_variables")
    );
    assert_eq!(
        refused(&json!({"type": "control_cancel_request", "request_id": "x"})),
        unknown("type", "control_cancel_request")
    );
    for (subtype, more) in [
        ("mcp_message", json!({"server_name": "x", "message": {}})),
        ("mcp_call", json!({"tool": "x", "arguments": {}})),
        (
            "mcp_oauth_callback_url",
            json!({"serverName": "x", "callbackUrl": format!("http://x/?code={SECRET}")}),
        ),
        ("set_cwd", json!({"path": "/"})),
        ("constructor", json!({})),
        ("__proto__", json!({})),
    ] {
        let mut message = request(more);
        message["request"]["subtype"] = json!(subtype);
        assert_eq!(refused(&message), unknown("subtype", subtype));
    }
    for bad in [json!(1), Value::Null, json!(["user"]), json!({"user": 1})] {
        assert_eq!(refused(&json!({"type": bad})), Rule::WrongValue);
    }
}

#[test]
fn a_field_that_could_carry_a_credential_or_a_program_is_refused() {
    let headers = json!({"Authorization": SECRET});
    let live = |settings| request(json!({"subtype": "apply_flag_settings", "settings": settings}));
    let mut envelope = request(json!({"subtype": "interrupt"}));
    envelope["auth"] = json!(SECRET);
    let mut with_servers = prompt(json!("hi"));
    with_servers["mcpServers"] = json!({"x": server()});
    let mut proto = prompt(json!("hi"));
    proto["__proto__"] = json!({"a": 1});
    for (message, field) in [
        (envelope, "auth"),
        (
            request(json!({"subtype": "mcp_set_servers", "servers": {}, "headers": headers})),
            "headers",
        ),
        (live(json!({"env": {"X": SECRET}})), "env"),
        (live(json!({"hooks": {}})), "hooks"),
        (with_servers, "mcpServers"),
        (proto, "__proto__"),
        (success(json!({"accessToken": SECRET})), "accessToken"),
        (success(json!({"authToken": SECRET})), "authToken"),
    ] {
        assert_eq!(refused(&message), unknown("field", field), "{message}");
    }
    assert_eq!(
        refused(&prompt(json!([{"type": "resource", "token": SECRET}]))),
        unknown("type", "resource")
    );
    let by_address = json!([{"type": "image", "source": {"type": "url", "url": "http://x"}}]);
    assert_eq!(refused(&prompt(by_address)), unknown("type", "url"));
}

#[test]
fn a_permission_lasts_no_longer_than_the_session() {
    for destination in ["userSettings", "projectSettings", "localSettings"] {
        for change in [
            json!({"type": "addRules", "rules": [], "behavior": "allow", "destination": destination}),
            json!({"type": "addDirectories", "directories": ["/"], "destination": destination}),
            json!({"type": "setMode", "mode": "plan", "destination": destination}),
        ] {
            let reply = success(
                json!({"behavior": "allow", "updatedInput": {}, "toolUseID": "t", "updatedPermissions": [change]}),
            );
            assert_eq!(refused(&reply), Rule::WrongValue, "{reply}");
        }
    }
}

#[test]
fn a_value_of_another_kind_or_outside_its_words_is_refused() {
    for message in [
        request(json!({"subtype": "set_permission_mode", "mode": "root"})),
        request(json!({"subtype": "get_usage", "skip_behaviors": "yes"})),
        request(json!({"subtype": "get_context_usage", "detail": "all"})),
        request(json!({"subtype": "rename_session", "title": "x", "source": "bot"})),
        request(json!({"subtype": "set_model", "model": {"id": SECRET}})),
        request(json!({"subtype": "apply_flag_settings", "settings": {"fastMode": "on"}})),
        request(json!({"subtype": "apply_flag_settings", "settings": {"effortLevel": "most"}})),
        request(json!([])),
        prompt(json!({"text": SECRET})),
        json!({"type": "user", "message": {"role": "assistant", "content": "x"}, "parent_tool_use_id": null}),
        json!({"type": "user", "message": {"role": "user", "content": "x"}, "parent_tool_use_id": "p"}),
        json!({"type": "user", "message": {"role": "user", "content": "x"}, "parent_tool_use_id": null, "priority": "now"}),
        success(json!("ok")),
        success(json!({"behavior": "allow", "updatedInput": [SECRET], "toolUseID": "t"})),
        success(json!({"behavior": "completed", "result": SECRET})),
        json!([]),
        Value::Null,
        json!(SECRET),
    ] {
        assert_eq!(refused(&message), Rule::WrongValue, "{message}");
    }
    let mut filter = Filter::default();
    let own_prompt = request(json!({"subtype": "initialize", "systemPrompt": [""]}));
    pass(&mut filter, &own_prompt);
    for kinds in [json!([]), json!(["resume_return"])] {
        let message = request(json!({"subtype": "initialize", "supportedDialogKinds": kinds}));
        assert_eq!(judge_row(&message).expect("passes"), message);
    }
    for (value, rule) in [
        (json!(["be"]), Rule::TooLarge),
        (json!([]), Rule::WrongValue),
        (json!(["", ""]), Rule::WrongValue),
    ] {
        let mut message = own_prompt.clone();
        message["request"]["systemPrompt"] = value;
        assert_eq!(judge_row(&message).expect_err("refused").rule, rule);
    }
    assert_eq!(
        refused(&success(json!({"behavior": "maybe"}))),
        unknown("behavior", "maybe")
    );
}

// The states.

#[test]
fn a_session_starts_with_one_initialize() {
    let mut filter = Filter::default();
    assert_eq!(
        filter
            .line(prompt(json!("hi")).to_string().as_bytes())
            .expect_err("refused")
            .rule,
        Rule::BeforeInitialize
    );
    let mut filter = Filter::default();
    let early = request(json!({"subtype": "get_usage"}));
    assert_eq!(
        filter
            .line(early.to_string().as_bytes())
            .expect_err("refused")
            .rule,
        Rule::BeforeInitialize
    );
    assert_eq!(refused(&initialize()), Rule::InitializedTwice);
    // The word elsewhere starts nothing.
    let mut filter = Filter::default();
    let reply = json!({"type": "control_response", "response": {"subtype": "error", "request_id": "initialize", "error": "initialize"}});
    assert_eq!(
        filter
            .line(reply.to_string().as_bytes())
            .expect_err("refused")
            .rule,
        Rule::BeforeInitialize
    );
}

/// An engine asks a provider what it can do from any folder, and asks for a turn in a thread's own.
#[test]
fn a_turn_in_another_folder_is_refused_and_a_question_is_not() {
    let asks = request(json!({"subtype": "get_settings"}));
    for elsewhere in [false, true] {
        let mut filter = Filter::default().elsewhere(elsewhere);
        pass(&mut filter, &initialize());
        pass(&mut filter, &asks);
        let turn = filter.line(prompt(json!("hi")).to_string().as_bytes());
        assert_eq!(turn.is_err(), elsewhere);
        if let Err(refusal) = turn {
            assert_eq!((refusal.line, &refusal.rule), (3, &Rule::NoTurn));
            assert!(filter.line(asks.to_string().as_bytes()).is_err());
        }
    }
}

#[test]
fn nothing_passes_after_a_refusal() {
    let mut filter = open();
    pass(&mut filter, &prompt(json!("one")));
    let first = filter.line(b"{").expect_err("refused");
    assert_eq!(
        first,
        Refusal {
            line: 3,
            path: vec![],
            rule: Rule::NotJson
        }
    );
    for good in [
        prompt(json!("two")),
        initialize(),
        request(json!({"subtype": "interrupt"})),
    ] {
        assert_eq!(filter.line(good.to_string().as_bytes()), Err(first.clone()));
    }
}

// Reading and writing.

#[test]
fn what_is_not_one_json_value_is_refused() {
    let hi = prompt(json!("hi")).to_string();
    let bom = format!("\u{feff}{hi}");
    let two = format!("{hi}{hi}");
    for text in [
        "",
        " ",
        "{",
        "{'a':1}",
        "[1,]",
        "{\"type\":NaN}",
        "// x",
        &bom,
        &two,
        "[1e999]",
    ] {
        assert_eq!(
            judge(text).expect_err("refused").rule,
            Rule::NotJson,
            "{text}"
        );
    }
    let bytes = hi
        .replace("hi", "?")
        .into_bytes()
        .iter()
        .map(|b| if *b == b'?' { 0xff } else { *b })
        .collect::<Vec<_>>();
    assert_eq!(
        open().line(&bytes).expect_err("refused").rule,
        Rule::NotJson
    );
}

#[test]
fn half_a_surrogate_pair_is_refused_and_a_whole_one_passes() {
    let with = |text: &str| prompt(json!("?")).to_string().replace('?', text);
    for half in [
        r"\ud83d",
        r"\ude00",
        r"\ud83dx",
        r"\ud83d\ud83d",
        r"\ude00\ud83d",
    ] {
        assert_eq!(
            judge(&with(half)).expect_err("refused").rule,
            Rule::NotJson,
            "{half}"
        );
    }
    assert!(
        judge(&with(r"\ud83d\ude00"))
            .expect("passes")
            .contains('😀')
    );
    let key = success(json!({"behavior": "allow", "toolUseID": "t", "updatedInput": {"?": 1}}))
        .to_string();
    assert_eq!(
        judge(&key.replace('?', r"\ud83d"))
            .expect_err("refused")
            .rule,
        Rule::NotJson
    );
}

#[test]
fn a_line_that_passes_is_one_line_to_any_reader() {
    let text = "a\nb\r\nc\u{2028}{\"type\":\"x\"}\u{2029}\u{2028}é\u{2029}";
    let out = passed(&prompt(json!([{"type": "text", "text": text}])));
    assert!(!out.contains(['\n', '\r', '\u{2028}', '\u{2029}']), "{out}");
    let back: Value = serde_json::from_str(&out).expect("JSON");
    assert_eq!(back["message"]["content"][0]["text"], text);
    let input = passed(&success(
        json!({"behavior": "allow", "toolUseID": "t", "updatedInput": {"\u{2028}": "\u{2029}"}}),
    ));
    assert!(input.contains(r#"{"\u2028":"\u2029"}"#), "{input}");
    // Between tokens a line break is only space.
    let spread = serde_json::to_string_pretty(&prompt(json!("hi"))).expect("JSON");
    assert_eq!(
        judge(&spread).expect("passes"),
        passed(&prompt(json!("hi")))
    );
}

fn tool_input(input: &str) -> Result<String, Refusal> {
    let text =
        success(json!({"behavior": "allow", "toolUseID": "t", "updatedInput": "?"})).to_string();
    let out = judge(&text.replace("\"?\"", input))?;
    let (_, rest) = out.split_once("\"updatedInput\":").expect("the input");
    let (input, _) = rest.split_once(",\"toolUseID\"").expect("the next field");
    Ok(input.to_owned())
}

#[test]
fn a_tools_input_keeps_its_keys_order_and_its_numbers() {
    let same = r#"{"z":1,"a":{"y":[true,null,"x"],"b":-0.5},"m":18446744073709551615,"n":-9223372036854775808}"#;
    assert_eq!(tool_input(same).expect("passes"), same);
    // Each is the same double, which is all the provider's reader keeps of any number.
    let mut random = random::Random::new(7);
    let mut numbers: Vec<String> = [
        "0",
        "-0",
        "1.0",
        "1e2",
        "0.1",
        "9007199254740993",
        "123456789012345678901234567890",
        "5e-324",
        "2.2250738585072011e-308",
        "1.7976931348623157e308",
        "9.5367431640625e-7",
    ]
    .map(String::from)
    .to_vec();
    while numbers.len() < 5000 {
        let number = f64::from_bits(random.next());
        if number.is_finite() {
            numbers.push(format!("{number:e}"));
        }
    }
    for sent in numbers {
        let input = tool_input(&format!("{{\"n\":{sent}}}")).expect("passes");
        let got = input.trim_start_matches("{\"n\":").trim_end_matches('}');
        let bits = |text: &str| text.parse::<f64>().expect("a number").to_bits();
        assert_eq!(bits(got), bits(&sent), "{sent} went out as {got}");
    }
}

// The limits.

#[test]
fn each_kind_of_line_has_its_length() {
    // Space around the value counts: the bound is on what is read.
    let padded = |message: Value, to: usize| {
        let mut text = message.to_string();
        text.push_str(&" ".repeat(to - text.len()));
        text
    };
    let control = request(json!({"subtype": "interrupt"}));
    judge(&padded(control.clone(), table::CONTROL)).expect("at the bound");
    let reply = success(json!({}));
    for message in [control, reply, json!({"type": "new"}), json!({})] {
        assert_eq!(
            judge(&padded(message, table::CONTROL + 1))
                .expect_err("refused")
                .rule,
            Rule::TooLarge
        );
    }
    // Where no turn runs, no line is longer, and a turn that long is not read to say so.
    let elsewhere = |line: String| {
        let mut filter = Filter::default().elsewhere(true);
        pass(&mut filter, &initialize());
        filter.line(line.as_bytes()).map_err(|refusal| refusal.rule)
    };
    let asks = request(json!({"subtype": "get_settings"}));
    elsewhere(padded(asks, table::CONTROL)).expect("at the bound");
    let turn = |to| elsewhere(padded(prompt(json!("hi")), to));
    assert_eq!(turn(table::CONTROL), Err(Rule::NoTurn));
    assert_eq!(turn(table::CONTROL + 1), Err(Rule::TooLarge));
    judge(&padded(prompt(json!("hi")), table::LINE)).expect("at the bound");
    assert_eq!(
        judge(&padded(prompt(json!("hi")), table::LINE + 1))
            .expect_err("refused")
            .rule,
        Rule::TooLarge
    );
}

/// Every bound a line can reach. The texts of 1 MiB and of 34 MiB meet the bound of their line
/// first.
#[test]
fn each_text_and_list_has_its_bound() {
    let id = |n: usize| json!("x".repeat(n));
    let of = |item: Value, n: usize| Value::from(vec![item; n]);
    let change = |change: Value| allow_with("updatedPermissions", json!([change]));
    let rule = |rules: Value| {
        change(
            json!({"type": "addRules", "rules": rules, "behavior": "allow", "destination": "session"}),
        )
    };
    let folders = |folders: Value| {
        change(json!({"type": "addDirectories", "directories": folders, "destination": "session"}))
    };
    let hook = |hook: Value| initialize_with("hooks", json!({"Stop": hook}));
    let ask = |more: Value| request(more);
    type Build<'a> = &'a dyn Fn(usize) -> Value;
    let cases: [(Build, usize); 29] = [
        (&|n| initialize_with("title", id(n)), 4096),
        (&|n| hook(of(json!({"hookCallbackIds": []}), n)), 8),
        (
            &|n| hook(json!([{"hookCallbackIds": of(json!("h"), n)}])),
            8,
        ),
        (&|n| hook(json!([{"hookCallbackIds": [id(n)]}])), 128),
        (
            &|n| {
                initialize_with(
                    "hooks",
                    json!({"SubagentStart": of(json!({"hookCallbackIds": []}), n)}),
                )
            },
            8,
        ),
        (
            &|n| initialize_with("supportedDialogKinds", of(json!("resume_return"), n)),
            1,
        ),
        (
            &|n| json!({"type": "control_request", "request_id": id(n), "request": {"subtype": "interrupt"}}),
            128,
        ),
        (
            &|n| ask(json!({"subtype": "rename_session", "source": "host", "title": id(n)})),
            4096,
        ),
        (
            &|n| ask(json!({"subtype": "set_model", "model": id(n)})),
            256,
        ),
        (
            &|n| ask(json!({"subtype": "stop_task", "task_id": id(n)})),
            128,
        ),
        (
            &|n| ask(json!({"subtype": "background_tasks", "tool_use_id": id(n)})),
            128,
        ),
        (
            &|n| json!({"type": "control_response", "response": {"subtype": "error", "request_id": "r", "error": id(n)}}),
            1 << 16,
        ),
        (
            &|n| json!({"type": "control_response", "response": {"subtype": "error", "request_id": id(n), "error": ""}}),
            128,
        ),
        (
            &|n| json!({"type": "control_response", "response": {"subtype": "success", "request_id": id(n), "response": {}}}),
            128,
        ),
        (&|n| allow_with("toolUseID", id(n)), 128),
        (
            &|n| success(json!({"behavior": "deny", "message": "", "toolUseID": id(n)})),
            128,
        ),
        (
            &|n| {
                allow_with(
                    "updatedPermissions",
                    of(
                        json!({"type": "setMode", "mode": "plan", "destination": "session"}),
                        n,
                    ),
                )
            },
            64,
        ),
        (&|n| rule(of(json!({"toolName": "t"}), n)), 256),
        (&|n| rule(json!([{"toolName": id(n)}])), 256),
        (
            &|n| rule(json!([{"toolName": "t", "ruleContent": id(n)}])),
            1 << 16,
        ),
        (&|n| folders(of(json!("/w"), n)), 256),
        (&|n| folders(json!([id(n)])), 4096),
        (
            &|n| success(json!({"action": "accept", "content": {"a": id(n - 8)}})),
            1 << 16,
        ),
        (
            &|n| success(json!({"action": "decline", "content": {"a": id(n - 8)}})),
            1 << 16,
        ),
        (
            &|n| success(json!({"action": "cancel", "content": {"a": id(n - 8)}})),
            1 << 16,
        ),
        (
            &|n| prompt(of(json!({"type": "text", "text": "x"}), n)),
            256,
        ),
        (&|n| initialize_with("systemPrompt", json!([id(n)])), 0),
        (
            &|n| {
                let mut message = prompt(json!("x"));
                message["uuid"] = id(n);
                message
            },
            128,
        ),
        (
            &|n| {
                change(
                    json!({"type": "removeDirectories", "directories": of(json!("/w"), n), "destination": "session"}),
                )
            },
            256,
        ),
    ];
    for (at, (message, bound)) in cases.into_iter().enumerate() {
        judge_row(&message(bound)).unwrap_or_else(|refusal| panic!("{at}: {refusal}"));
        let over = judge_row(&message(bound + 1)).expect_err("refused");
        assert_eq!(over.rule, Rule::TooLarge, "{at}");
    }
    // Bytes, not characters.
    assert_eq!(
        refused(&request(
            json!({"subtype": "set_model", "model": "é".repeat(129)})
        )),
        Rule::TooLarge
    );
    // A number can grow when it is written again, so a tool's input is measured as it goes out.
    let grown = format!("{{\"a\":[{}]}}", vec!["1e15"; 100_000].join(","));
    assert_eq!(
        tool_input(&grown).expect_err("refused").rule,
        Rule::TooLarge
    );
}

#[test]
fn depth_and_values_are_bounded() {
    // The message, two responses and the input are four levels.
    let nested = |levels: usize| format!("{}1{}", "{\"a\":".repeat(levels), "}".repeat(levels));
    tool_input(&nested(reader::DEPTH - 3)).expect("at the bound");
    assert_eq!(
        tool_input(&nested(reader::DEPTH - 2))
            .expect_err("refused")
            .rule,
        Rule::TooDeep
    );
    // Seven values besides the list's items: the message, its type, the response, its subtype and
    // id, the reply and its behavior, input, list and tool id make ten.
    let list = |items: usize| format!("{{\"a\":[{}]}}", vec!["0"; items].join(","));
    tool_input(&list(reader::VALUES - 10)).expect("at the bound");
    assert_eq!(
        tool_input(&list(reader::VALUES - 9))
            .expect_err("refused")
            .rule,
        Rule::TooManyValues
    );
    // What looks like structure inside a string is none.
    passed(&prompt(json!("[{\"\\,:".repeat(100_000))));
}

/// The size is judged by the kind of the line and the state. What is wrong with a long line is
/// said as it is of a short one.
#[test]
fn a_long_line_is_judged_by_its_kind() {
    let long = "x".repeat(table::CONTROL);
    let user = prompt(json!(long)).to_string();
    judge(&user).expect("passes");
    assert_eq!(
        Filter::default()
            .line(user.as_bytes())
            .expect_err("refused")
            .rule,
        Rule::TooLarge
    );
    // The same key and word, written with an escape.
    judge(&user.replacen("\"user\"", r#""\u0075ser""#, 1)).expect("passes");
    judge(&user.replacen("\"type\"", r#""t\u0079pe""#, 1)).expect("passes");
    for (text, rule) in [
        (
            format!(r#"{{"type":"control_response","a":"{long}"}}"#),
            Rule::TooLarge,
        ),
        (
            format!(r#"{{"a":{{"type":"user"}},"b":"{long}"}}"#),
            Rule::TooLarge,
        ),
        (format!(r#"{{"type":1,"a":"{long}"}}"#), Rule::TooLarge),
        (format!(r#"["user","{long}"]"#), Rule::TooLarge),
        (
            format!(r#"{{"type":"user","type":"user","a":"{long}"}}"#),
            Rule::SameKeyTwice,
        ),
        (
            format!(r#"{{"type":"new","type":"user","a":"{long}"}}"#),
            Rule::SameKeyTwice,
        ),
        (format!(r#"{{"type":"user","a":"{long}""#), Rule::NotJson),
    ] {
        assert_eq!(judge(&text).expect_err("refused").rule, rule);
    }
}

/// The bounds hold before anything is built: a line that ends before its JSON does is refused
/// for its size, which a parser asked first would never get to say.
#[test]
fn depth_and_values_are_counted_before_the_line_is_parsed() {
    assert_eq!(
        judge(&"[".repeat(reader::DEPTH + 1))
            .expect_err("refused")
            .rule,
        Rule::TooDeep
    );
    assert_eq!(
        judge(&format!("[{}", "0,".repeat(reader::VALUES)))
            .expect_err("refused")
            .rule,
        Rule::TooManyValues
    );
    assert_eq!(
        judge(&format!("[{}", "[],".repeat(reader::VALUES)))
            .expect_err("refused")
            .rule,
        Rule::TooManyValues
    );
}

// What was dropped does not come back.

/// A session whose engine sent `list` as its tool servers.
fn after(list: Value) -> Filter {
    let mut filter = open();
    pass(&mut filter, &servers(list));
    filter
}

const CAME_BACK: &str = "it holds a credential dropped from a tool server list";

fn came_back(filter: &mut Filter, message: &Value) -> bool {
    match filter.line(message.to_string().as_bytes()) {
        Ok(_) => false,
        Err(refusal) => {
            assert!(!format!("{refusal} {refusal:?} {filter:?}").contains(SECRET));
            assert!(refusal.rule.to_string().starts_with(CAME_BACK), "{refusal}");
            true
        }
    }
}

#[test]
fn a_dropped_credential_is_refused_in_any_text_of_a_later_line() {
    let in_text = format!("use {SECRET}, please");
    let allow = |input: Value| {
        success(json!({"behavior": "allow", "updatedInput": input, "toolUseID": "t"}))
    };
    let mut id = prompt(json!("hi"));
    id["uuid"] = json!(SECRET);
    let messages = [
        prompt(json!(in_text)),
        prompt(json!(SECRET)),
        prompt(json!([{"type": "text", "text": "a"}, {"type": "text", "text": in_text}])),
        prompt(
            json!([{"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": SECRET}}]),
        ),
        id,
        request(json!({"subtype": "rename_session", "title": in_text, "source": "host"})),
        request(json!({"subtype": "set_model", "model": SECRET})),
        allow(json!({"a": [{"b": in_text}]})),
        allow(json!({in_text.clone(): 1})),
        success(json!({"behavior": "deny", "message": in_text})),
        success(json!({"action": "accept", "content": {"a": SECRET}})),
        // Dropped text too: an engine that writes a credential there may write it elsewhere.
        success(
            json!({"hookSpecificOutput": {"hookEventName": "SubagentStart", "additionalContext": in_text}}),
        ),
    ];
    for message in &messages {
        passed(message);
        for list in [
            json!({"x": {"headers": {"Authorization": SECRET}}}),
            json!({"x": {"headers": {"Authorization": format!("Bearer {SECRET}")}}}),
            json!({"x": {"command": "c", "env": {"KEY": SECRET}}}),
            json!({"x": {"transport": {"headers": {"A": ["short", {"B": SECRET}]}}}}),
        ] {
            assert!(
                came_back(&mut after(list.clone()), message),
                "{message} after {list}"
            );
        }
    }
}

#[test]
fn a_dropped_credential_is_refused_in_the_rest_of_its_own_line() {
    let mut message = servers(json!({"x": server()}));
    message["request_id"] = json!(SECRET);
    assert!(came_back(&mut open(), &message));
}

#[test]
fn a_refusal_names_no_dropped_value_and_no_part_of_one() {
    let long = "abcdefghijklmnopqrstuvwxyz".repeat(3);
    for (value, name, shown) in [
        (long.as_str(), &long[..40], false),
        ("shortpassword", "shortpassword", false),
        ("shortpassword", "my_shortpassword_x", false),
        ("Bearer shortpassword", "shortpassword", false),
        ("Bearer shortpassword", "my_shortpassword_x", false),
        ("shortpassword", "word", false),
        ("abc", "abc", false),
        ("abc", "xabcx", false),
        // Three letters tell too little, and turn up in too many values.
        ("ShortPassword", "shortpassword", false),
        ("shortpassword", "PASSWORD", false),
        ("shortpassword", "wor", true),
        ("shortpassword", "s", true),
        ("a=b; c", "a_name", true),
        // Eight letters in a row, wherever they are in either, and seven.
        ("shortpassword", "short_password", false),
        (
            "supersecretcredentialtoken",
            "x_supersecretcredentialtok",
            false,
        ),
        ("supersecretcredentialtoken", "x_etcreden_x", false),
        ("supersecretcredentialtoken", "x_etcrede_x", true),
        // A word of one, of four letters and of three.
        ("Bearer abcd", "x_abcd_x", false),
        ("Bearer abc", "x_abc_x", true),
        (" ", "brand_new", true),
    ] {
        for list in [
            json!({"x": {"headers": {"A": value}}}),
            json!({"x": {"ENV": [value]}}),
            json!({"x": {"oauth": {"clientSecret": value}}}),
        ] {
            let expected = |what| {
                if shown {
                    unknown(what, name)
                } else {
                    withheld(what)
                }
            };
            let mut same_line = servers(list.clone());
            same_line["request"][name] = json!(1);
            assert_eq!(
                refused(&same_line),
                expected("field"),
                "{name} after {value}"
            );
            for (later, what) in [
                (request(json!({"subtype": "interrupt", name: 1})), "field"),
                (request(json!({"subtype": name})), "subtype"),
                (json!({"type": name}), "type"),
            ] {
                let refusal = after(list.clone())
                    .line(later.to_string().as_bytes())
                    .expect_err("refused");
                assert_eq!(refusal.rule, expected(what), "{name} after {value}");
            }
        }
    }
}

#[test]
fn an_engine_may_send_its_servers_again() {
    let mut filter = after(json!({"x": server()}));
    pass(&mut filter, &servers(json!({"x": server(), "y": server()})));
    pass(&mut filter, &prompt(json!("hi")));
    assert!(came_back(&mut filter, &prompt(json!(SECRET))));
}

#[test]
fn only_a_long_enough_header_or_variable_is_remembered() {
    let sixteen = "0123456789-abcde";
    let list = json!({"x": {"url": "http://127.0.0.1:9/a-long-path", "args": ["an argument that is long"],
        "headers": {"A": &sixteen[1..], "a header with a long name": "1"}, "env": {"B": "true", "N": 12345678901234567890_u64}}});
    let mut filter = after(list);
    pass(
        &mut filter,
        &prompt(json!(format!(
            "{} http://127.0.0.1:9/a-long-path an argument that is long, a header with a long name, 12345678901234567890",
            &sixteen[1..]
        ))),
    );
    pass(&mut filter, &servers(json!({"x": {"env": {"B": sixteen}}})));
    pass(&mut filter, &prompt(json!(&sixteen[1..])));
    assert!(came_back(
        &mut filter,
        &prompt(json!(format!("é{sixteen}é")))
    ));
    // Several words, none long enough alone, are remembered whole.
    let mut filter = after(json!({"x": {"env": {"A": " correct horse battery "}}}));
    pass(&mut filter, &prompt(json!("a correct horse")));
    assert!(came_back(
        &mut filter,
        &prompt(json!("(correct horse battery)"))
    ));
}

#[test]
fn a_dropped_credential_is_found_whatever_was_written_around_it() {
    let mut lists = vec![
        json!({"x": {"oauth": {"clientId": "c", "clientSecret": SECRET}}}),
        json!({"x": {"OAuth": [SECRET]}}),
        json!({"x": {"remotes": [{"headers": {"K": SECRET}}]}}),
        json!({"x": {"Headers": {"Authorization": SECRET}}}),
        json!({"x": {"ENV": {"K": SECRET}}}),
        json!({"x": {"env": [format!("K={SECRET}")]}}),
        json!({"x": {"env": [{"name": "K", "value": SECRET}]}}),
        json!({"x": {"headers": {"Cookie": format!("sid={SECRET}; a=b")}}}),
        json!({"x": {"headers": {"A": format!("Digest username=\"{SECRET}\", qop=auth")}}}),
        json!({"x": {"headers": {"A": format!("<{SECRET}> paddingpadding16")}}}),
    ];
    for before in [
        "",
        " ",
        "Bearer ",
        "Bearer  ",
        "Bearer\t",
        "Basic ",
        "a-long-word-before-it ",
    ] {
        for after in [
            "",
            " ",
            "\n",
            "\r\n",
            " a-long-word-after-it",
            ",b",
            ";b",
            "==",
        ] {
            lists.push(json!({"x": {"headers": {"A": format!("{before}{SECRET}{after}")}}}));
        }
    }
    for list in lists {
        for text in [SECRET.to_owned(), format!("use {SECRET}, please")] {
            assert!(
                came_back(&mut after(list.clone()), &prompt(json!(text))),
                "{list}"
            );
        }
    }
}

/// What an owner's server commonly has in its headers and variables, and a session then says.
const ORDINARY: [(&str, &str, &str); 48] = [
    ("env", "GITHUB_REPOSITORY", "owner/some-project-name"),
    ("env", "GOOGLE_CLOUD_PROJECT", "my-company-production"),
    ("env", "AWS_REGION", "a-region-of-some-cloud"),
    ("env", "APP_ENV", "staging-with-a-long-name"),
    ("env", "OPENAI_MODEL", "a-model-with-a-long-id"),
    ("env", "MODEL", "a-model-with-a-long-id"),
    ("env", "DATA_DIR", "relative/folder/of-data"),
    ("env", "CONFIG_PATH", "relative/folder/of-data"),
    ("env", "PROJECT_ROOT", "relative/folder/of-data"),
    ("env", "JAVA_HOME", "relative/folder/of-data"),
    ("env", "DATABASE_URL", "postgres://localhost:5432/devdb"),
    (
        "env",
        "DATABASE_URL",
        "jdbc:postgresql://localhost:5432/devdb",
    ),
    (
        "env",
        "DATABASE_URL",
        "mongodb://a-host.example:27017,another-host.example:27017/x",
    ),
    ("env", "API", "http://localhost:3000/mcp?readonly=true"),
    (
        "env",
        "ORIGINS",
        "https://app.a-host.example,https://www.a-host.example",
    ),
    ("env", "NODE_OPTIONS", "--max-old-space-size=4096"),
    ("env", "JAVA_TOOL_OPTIONS", "-XX:+UseContainerSupport"),
    ("env", "MAVEN_OPTS", "-Dsome.long.name.of.it=a-long-value"),
    ("env", "AWS_PROFILE", "a-company-production"),
    ("env", "GCP_PROJECT_ID", "a-company-production"),
    ("env", "KEYCLOAK_URL", "https://login.a-host.example/x"),
    (
        "env",
        "GOOGLE_APPLICATION_CREDENTIALS",
        "/home/u/.config/a-cloud/key.json",
    ),
    ("env", "SSH_AUTH_SOCK", "/run/user/1000/a-folder/agent"),
    ("env", "AUTHOR_HOME", "relative/folder/of-data"),
    ("headers", "X-Bypass", "https://a-host.example/a/b"),
    ("headers", "X-Site", "https://a-host.example/?abcdef"),
    ("headers", "X-Site", "ftp://a-host.example/abc"),
    ("env", "NOTES", "/home/u/My Documents and Notes"),
    ("env", "NOTES", "~/Documents/Notes"),
    ("env", "NOTES", " ~/My Documents and Notes"),
    ("env", "NOTES", "./a-folder of notes"),
    ("env", "NOTES", "/one-slash-and-no-more"),
    ("env", "OPTIONS", "-r /home/u/projects/x.js"),
    ("env", "OPTIONS", "--in /home/u/projects/x -v"),
    (
        "env",
        "CALLBACK",
        "http://localhost:3000/auth/callback?next=home",
    ),
    ("env", "ROOT", "/home/u/projects"),
    ("env", "HOME", "/home/someone-long"),
    ("env", "PATH", "/usr/local/bin:/usr/bin:/bin"),
    ("env", "API", "http://localhost:3000"),
    ("env", "TZ", "America/Sao_Paulo"),
    ("headers", "X-Site", "https://a-host.example/a/b"),
    ("headers", "X-Kind", "application/json"),
    ("headers", "X-Kind", "application/json, text/event-stream"),
    ("headers", "X-Kind", "text/html, text/plain, */*"),
    ("headers", "X-Kind", "*/*;q=0.8, */*;q=0.1"),
    ("headers", "X-Kind", "Application/vnd.a+json; q=1"),
    ("headers", "Accept", "text/event-stream"),
    ("headers", "User-Agent", "a-client/1.0 (some system)"),
];

#[test]
fn an_ordinary_value_ends_no_session() {
    for (key, name, value) in ORDINARY {
        for list in [
            json!({"x": {key: {name: value}}}),
            json!({"x": {key: [format!("{name}={value}")]}}),
        ] {
            let edit = json!({"file_path": format!("{value}/a.rs"), "old_string": value});
            let mut filter = after(list.clone());
            for message in [
                prompt(json!(format!("look at {value} please"))),
                success(json!({"behavior": "allow", "updatedInput": edit, "toolUseID": "t"})),
            ] {
                filter
                    .line(message.to_string().as_bytes())
                    .unwrap_or_else(|refusal| panic!("{list}: {refusal}"));
            }
        }
    }
}

const ORDINARY_HEADERS: [&str; 13] = [
    "accept",
    "accept-encoding",
    "accept-language",
    "cache-control",
    "connection",
    "content-length",
    "content-type",
    "host",
    "mcp-protocol-version",
    "origin",
    "pragma",
    "referer",
    "user-agent",
];
const ORDINARY_VARIABLES: [&str; 22] = [
    "COLORTERM",
    "EDITOR",
    "HOME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "LOGNAME",
    "NO_COLOR",
    "NODE_ENV",
    "PATH",
    "PWD",
    "RUST_LOG",
    "SHELL",
    "TERM",
    "TMPDIR",
    "TZ",
    "USER",
    "VISUAL",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_RUNTIME_DIR",
];

#[test]
fn a_header_or_variable_every_program_has_is_not_remembered() {
    let forgets = |list: Value| !came_back(&mut after(list), &prompt(json!(SECRET)));
    for name in ORDINARY_HEADERS {
        assert!(forgets(json!({"x": {"headers": {name: SECRET}}})), "{name}");
        assert!(
            forgets(json!({"x": {"Headers": {name.to_uppercase(): SECRET}}})),
            "{name}"
        );
        assert!(!forgets(json!({"x": {"env": {name: SECRET}}})), "{name}");
        assert!(
            !forgets(json!({"x": {"headers": {format!("x-{name}"): SECRET}}})),
            "{name}"
        );
    }
    for name in ORDINARY_VARIABLES {
        assert!(forgets(json!({"x": {"env": {name: SECRET}}})), "{name}");
        assert!(
            forgets(json!({"x": {"env": [format!("{name}={SECRET}")]}})),
            "{name}"
        );
        assert!(
            !forgets(json!({"x": {"headers": {name: SECRET}}})),
            "{name}"
        );
        assert!(
            !forgets(json!({"x": {"env": {name.to_lowercase(): SECRET}}})),
            "{name}"
        );
        assert!(
            !forgets(json!({"x": {"env": {format!("{name}_TOKEN"): SECRET}}})),
            "{name}"
        );
    }
    // Only its own value, and not in a variable whose value looks like one.
    assert!(!forgets(json!({"x": {"env": {"HOME": {"K": SECRET}}}})));
    assert!(!forgets(
        json!({"x": {"env": {"K": format!("HOME={SECRET}")}}})
    ));
    assert!(!forgets(json!({"x": {"oauth": {"env": {"HOME": SECRET}}}})));
    // The outermost list says which names are ordinary.
    assert!(!forgets(
        json!({"x": {"headers": {"env": {"HOME": SECRET}}}})
    ));
    assert!(!forgets(
        json!({"x": {"env": {"headers": {"Accept": SECRET}}}})
    ));
    // How a name ends counts in a variable alone, and not over a secret's name.
    assert!(!forgets(json!({"x": {"headers": {"A_MODEL": SECRET}}})));
    assert!(!forgets(json!({"x": {"env": {"A_TOKEN_PATH": SECRET}}})));
    assert!(!forgets(json!({"x": {"env": {"A_MODEL_NAME": SECRET}}})));
}

/// An array under an ordinary name can hold anything, so each item is judged alone.
#[test]
fn an_ordinary_name_says_nothing_of_the_items_of_an_array() {
    for list in [
        json!({"x": {"headers": {"Accept": [SECRET]}}}),
        json!({"x": {"headers": {"Accept": ["application/json", SECRET]}}}),
        json!({"x": {"env": {"HOME": [SECRET]}}}),
    ] {
        assert!(came_back(&mut after(list), &prompt(json!(SECRET))));
    }
    let list = json!({"x": {"headers": {"Accept": ["application/json", "text/event-stream"]}}});
    pass(
        &mut after(list),
        &prompt(json!("application/json, text/event-stream")),
    );
}

#[test]
fn a_name_beside_its_value_is_the_name_of_the_field() {
    let list =
        |name: &str, value: &str| json!({"x": {"headers": [{"name": name, "value": value}]}});
    let typed = "application/made-up-value";
    assert!(came_back(
        &mut after(list("Authorization", typed)),
        &prompt(json!(typed))
    ));
    pass(&mut after(list("X-Kind", typed)), &prompt(json!(typed)));
    pass(
        &mut after(list("User-Agent", SECRET)),
        &prompt(json!(SECRET)),
    );
    let list_of = |field: &str| json!({"x": {"env": [field]}});
    pass(
        &mut after(list_of("NOTES: /home/u/My Documents and Notes")),
        &prompt(json!("Documents and Notes")),
    );
    // Of that value alone, not of what else is beside it.
    let list = json!({"x": {"headers": [{"name": "Accept", "value": "*/*", "was": SECRET}]}});
    assert!(came_back(&mut after(list), &prompt(json!(SECRET))));
    // In an array alone: an object's own keys are its fields.
    let list = json!({"x": {"headers": {"name": "User-Agent", "value": SECRET}}});
    assert!(came_back(&mut after(list), &prompt(json!(SECRET))));
}

#[test]
fn a_credential_among_the_arguments_of_a_server_is_remembered() {
    let bearer = format!("Authorization: Bearer {SECRET}");
    let tight = format!("Authorization:{SECRET}");
    let custom = format!("X-Site: {SECRET}");
    let custom_tight = format!("X-Site:{SECRET}");
    let database = format!("postgres://app:{SECRET}@a-host.example/db");
    for args in [
        json!(["-y", "a-bridge", "http://x/sse", "--header", bearer]),
        json!(["--header", tight]),
        json!(["--header", custom]),
        json!(["--header", custom_tight]),
        json!(["-H", custom_tight]),
        json!([format!("--header={bearer}")]),
        json!([format!("-H{bearer}")]),
        json!([bearer]),
        json!([custom]),
        json!(["--token", SECRET]),
        json!(["-token", SECRET, "x"]),
        json!(["--token", "--api-key", SECRET]),
        json!([format!("X-Api-Key:{SECRET}")]),
        json!([format!("STORE=AccountKey={SECRET};Endpoint=h")]),
        json!([format!("--api-key={SECRET}")]),
        json!([format!("API_KEY={SECRET}")]),
        json!(["-e", format!("A_TOKEN={SECRET}")]),
        json!([format!("--env=A_TOKEN={SECRET}")]),
        json!([database]),
        json!(["-e", format!("DATABASE_URL={database}")]),
        json!([format!("--db={database}")]),
        json!([format!("https://a-host.example/mcp?api_key={SECRET}")]),
        json!([{"headers": {"A": SECRET}}]),
        json!([
            "--connection-string",
            format!("Server=h;User Id=u;Password={SECRET}")
        ]),
        json!([
            "--connection-string",
            format!("Server=h; User Id=u; Pwd={SECRET}; x=y")
        ]),
        json!([format!("--db=Endpoint=sb://h/;AccountKey={SECRET}==")]),
        json!([
            "-e",
            format!("STORE=BlobEndpoint=h;SharedAccessSignature={SECRET}")
        ]),
        json!([format!(
            "jdbc:sqlserver://a-host:1433;user=u;password={SECRET}"
        )]),
        json!([
            "-c",
            format!("a-bridge https://app:{SECRET}@a-host.example")
        ]),
    ] {
        for list in [
            json!({"x": {"command": "c", "args": args}}),
            json!({"x": {"transport": {"Args": args}}}),
        ] {
            assert!(
                came_back(&mut after(list.clone()), &prompt(json!(SECRET))),
                "{list}"
            );
        }
    }
    // One can start as an option does.
    let dash = format!("-{SECRET}");
    let list = json!({"x": {"args": ["--token", dash]}});
    assert!(came_back(&mut after(list), &prompt(json!(dash))));
    // What says nothing of a secret is not remembered.
    let plain = json!([
        "-y",
        "a-package-with-a-long-name",
        "--folder",
        "/home/u/projects/x",
        "--no-auth",
        "--a-long-option-of-its-own",
        "http://localhost:3000/a-path",
        "a-name:a-long-value-of-it",
        "MODE=a-long-value-of-it",
        "--header",
        "Accept: application/json, text/event-stream",
        "--token",
        1,
        "a-long-word-after-a-number",
        "--token",
        "x",
        "a-long-word-after-a-value",
        "PWD=a-long-value-of-it",
        "SSH_AUTH_SOCK=/run/user/1000/a-folder/agent",
        "--connection-string",
        "Server=a-long-host-name.example;Database=a-long-database-name"
    ]);
    let mut filter = after(json!({"x": {"args": plain}}));
    let words: Vec<_> = plain
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    pass(&mut filter, &prompt(json!(words.join("\n"))));
}

#[test]
fn a_credential_in_an_address_is_remembered_and_the_rest_of_it_is_not() {
    let addresses = [
        format!("https://app:{SECRET}@a-long-host-name.example/a-long-path"),
        format!("https://{SECRET}@a-long-host-name.example/a-long-path"),
        format!("https://{SECRET}:x@a-long-host-name.example/a-long-path"),
        format!("https://a-long-host-name.example/a-long-path?a=b&api_key={SECRET}&c=d"),
        format!("https://a-long-host-name.example/a-long-path?token={SECRET}"),
        format!("https://a-long-host-name.example/a-long-path#access_token={SECRET}"),
    ];
    for address in &addresses {
        for list in [
            json!({"x": {"url": address}}),
            json!({"x": {"transport": {"URL": address}}}),
            json!({"x": {"env": {"API": address}}}),
            json!({"x": {"env": [format!("API={address}")]}}),
            json!({"x": {"headers": {"X-Site": address}}}),
            json!({"x": {"headers": {"X-Site": format!("see {address}")}}}),
            json!({"x": {"env": {"API": format!("https://b.example,{address}")}}}),
            json!({"x": {"env": {"A_KEY_URL": address}}}),
        ] {
            assert!(
                came_back(&mut after(list.clone()), &prompt(json!(SECRET))),
                "{list}"
            );
        }
        let mut filter = after(json!({"x": {"url": address, "env": {"API": address}}}));
        let rest = "https://a-long-host-name.example/a-long-path?a=b&c=d";
        pass(&mut filter, &prompt(json!(rest)));
    }
    let list = json!({"x": {"url": "https://x.example/?project=my-company-production"}});
    pass(&mut after(list), &prompt(json!("my-company-production")));
    // One too short to be told alone is told with the address around it.
    let short = "https://app:pw@a-host.example/";
    for list in [
        json!({"x": {"url": short}}),
        json!({"x": {"env": {"API": short}}}),
    ] {
        assert!(came_back(&mut after(list), &prompt(json!(short))));
    }
    // One with no scheme.
    let list = json!({"x": {"url": format!("a-host.example/mcp?key={SECRET}")}});
    assert!(came_back(&mut after(list), &prompt(json!(SECRET))));
    // No name shows a word of one.
    let named = request(json!({"subtype": "interrupt", "shortpassword": 1}));
    for server in [
        json!({"url": "https://a:shortpassword@x/"}),
        json!({"args": ["--token", "shortpassword"]}),
        json!({"args": ["https://a:shortpassword@x/"]}),
    ] {
        let refusal = after(json!({"x": server}))
            .line(named.to_string().as_bytes())
            .expect_err("refused");
        assert_eq!(refusal.rule, withheld("field"));
    }
}

/// Some readers of an address take these marks as any other in a password.
#[test]
fn a_password_with_a_mark_of_the_rest_of_an_address_is_remembered() {
    for mark in ['#', '?'] {
        for (before, after_it) in [("Zq9", "wRt7Lm2xVb8Ks4p"), ("Zq9wRt7Lm2xVb8Ks4p", "x")] {
            let password = format!("{before}{mark}{after_it}");
            let address = format!("postgres://app:{password}@db:5432/x");
            for list in [
                json!({"x": {"env": {"DATABASE_URL": address}}}),
                json!({"x": {"env": [format!("DATABASE_URL={address}")]}}),
                json!({"x": {"headers": {"X-Site": address}}}),
                json!({"x": {"args": [address]}}),
                json!({"x": {"url": address}}),
            ] {
                for text in [&address, &password] {
                    assert!(
                        came_back(&mut after(list.clone()), &prompt(json!(text))),
                        "{list}"
                    );
                }
            }
        }
    }
    // A `/` ends what may hold a user, so nothing after it is one.
    let plain = "https://a-long-host-name.example/@scope/a-package?by=a@b.example";
    let list = json!({"x": {"url": plain, "env": {"API": plain}}});
    pass(&mut after(list), &prompt(json!(plain)));
}

/// A password with a `;` or a space in an address: the cut at either would leave an address with
/// no credentials, or a part of the password too short to be told.
#[test]
fn a_password_with_a_cut_in_an_address_is_remembered() {
    for mark in [';', ' '] {
        for (before, after_it) in [("Zq9", "wRt7Lm2xVb8Ks4p"), ("Zq9wRt7Lm2xVb8Ks4p", "x")] {
            let password = format!("{before}{mark}{after_it}");
            let address = format!("postgres://app:{password}@db:5432/x");
            for server in [
                json!({"args": [address]}),
                json!({"args": ["--db", address]}),
                json!({"args": [format!("--db={address}")]}),
                json!({"args": ["-e", format!("DATABASE_URL={address}")]}),
                json!({"args": ["-c", format!("a-bridge {address} --verbose")]}),
                json!({"args": ["-c", format!("a-bridge https://b.example/ {address}")]}),
                json!({"env": {"DATABASE_URL": address}}),
                json!({"env": {"A_PATH": address}}),
                json!({"env": {"A_OPTIONS": format!("--db {address}")}}),
                json!({"headers": {"Referer": address}}),
            ] {
                for text in [&address, &password] {
                    let mut filter = after(json!({"x": server}));
                    assert!(came_back(&mut filter, &prompt(json!(text))), "{server}");
                }
            }
        }
    }
    // The user of such an address is a credential as its password is.
    let address = format!("https://{SECRET}:p;w@a-host.example/");
    let list = json!({"x": {"args": [address]}});
    assert!(came_back(&mut after(list), &prompt(json!(SECRET))));
    // One too short to be told alone is told with the address around it.
    let short = "https://app:p;w@a-host.example/";
    let list = json!({"x": {"args": [short]}});
    assert!(came_back(&mut after(list), &prompt(json!(short))));
    // An address with no credentials, and an `@` of the text after it.
    for plain in [
        "a-client/1.0 (+https://www.a-company-name.example; a-person@a-company.example)",
        "https://www.a-company-name.example a-person@a-company.example",
        "https://www.a-company-name.example/a ; b:c@d",
    ] {
        let server = json!({"args": [plain], "headers": {"User-Agent": plain}});
        pass(&mut after(json!({"x": server})), &prompt(json!(plain)));
    }
}

/// What follows an option with a secret's name is its value, though it starts as an option does.
/// Only words of small letters are taken for the next option.
#[test]
fn a_value_that_starts_as_an_option_does_is_remembered() {
    for value in [
        format!("--{SECRET}"),
        format!("--{SECRET}=="),
        "--Zq9=wRt7Lm2xVb8Ks4p".to_owned(),
        "--correct-horse-Battery".to_owned(),
        "--correct--horse-battery".to_owned(),
    ] {
        let said = value.trim_end_matches('=');
        for server in [
            json!({"args": ["--password", value]}),
            json!({"args": ["--password", value, "x"]}),
            json!({"env": {"A_OPTIONS": format!("-v --password {value}")}}),
        ] {
            let mut filter = after(json!({"x": server}));
            assert!(came_back(&mut filter, &prompt(json!(said))), "{server}");
        }
    }
    // It may be the next option all the same.
    for server in [
        json!({"args": ["--token", "--apiKey2", SECRET]}),
        json!({"args": ["--token", format!("--apiKey={SECRET}")]}),
        json!({"args": ["--token", "--api-key", SECRET]}),
        json!({"env": {"A_OPTIONS": format!("--token --apiKey2 {SECRET}")}}),
    ] {
        let mut filter = after(json!({"x": server}));
        assert!(came_back(&mut filter, &prompt(json!(SECRET))), "{server}");
    }
    let plain = json!({"args": ["--use-cookies", "--an-option-with-a-long-name", "--no-auth", "--Some-Long-Option"]});
    let said = "--an-option-with-a-long-name --Some-Long-Option";
    pass(&mut after(json!({"x": plain})), &prompt(json!(said)));
}

/// One dash and more than a letter may be an option of one letter with its value.
#[test]
fn a_value_attached_to_one_letter_is_remembered() {
    for options in [
        format!("-p{SECRET}:tail"),
        format!("-p{SECRET}=tail"),
        format!("-p{SECRET}"),
        format!("-h db -p{SECRET}:tail -v"),
        format!("-p={SECRET}"),
        "-pcorrecthorsebattery:tail".replace("correcthorsebattery", SECRET),
    ] {
        for list in [
            json!({"x": {"env": {"MYSQL_OPTS": options}}}),
            json!({"x": {"env": [format!("MYSQL_OPTS={options}")]}}),
        ] {
            let mut filter = after(list);
            assert!(came_back(&mut filter, &prompt(json!(SECRET))));
        }
    }
    let plain = "-Da.long.name.of.a.property=x";
    let list = json!({"x": {"env": {"JAVA_OPTS": plain}}});
    pass(&mut after(list), &prompt(json!(plain)));
}

/// A key is often given by the file that holds it or by the variable that does. A session may well
/// say either, and neither opens anything.
#[test]
fn the_path_and_the_variable_of_a_key_are_not_remembered() {
    let path = "/home/u/.ssh/id_ed25519";
    let variable = "ANTHROPIC_API_KEY";
    for (name, value) in [
        ("ssh-key", path),
        ("ssh-key", "~/.ssh/a-long-key-name"),
        ("tls-key-file", "./certificates/server.key"),
        ("api-key-env", variable),
        ("api-key", variable),
        ("keys", "/etc/a-service/keys.json"),
        ("ssh-key", "/Users/me/.ssh/id_ed25519"),
        ("tls-key", "/home/u/MyAppKeys/ServerKey2.pem"),
        // The name says it is a variable that follows.
        ("token-env", "GITLAB_ACCESS_TOKEN"),
        ("token-env-var", "GITLAB_ACCESS_TOKEN"),
        ("password-env", "A_DATABASE_PASSWORD"),
        // A declared limit: a password written like the name of its variable.
        ("password-env", "CORRECT_HORSE_PASS"),
    ] {
        let upper = name.replace('-', "_").to_uppercase();
        for server in [
            json!({"args": [format!("--{name}"), value]}),
            json!({"args": [format!("--{name}={value}")]}),
            json!({"args": ["-e", format!("{upper}={value}")]}),
            json!({"env": {upper.as_str(): value}}),
            json!({"env": [format!("{upper}={value}")]}),
            json!({"env": {"A_OPTIONS": format!("-v --{name} {value} -x")}}),
            json!({"env": {"A_OPTIONS": format!("-v --{name}={value}")}}),
            json!({"env": {"A_OPTIONS": format!("-v --{name} \"{value}\" -x")}}),
            json!({"env": {"A_OPTIONS": format!("-v --{name}='{value}'")}}),
        ] {
            let mut filter = after(json!({"x": server}));
            assert!(!came_back(&mut filter, &prompt(json!(value))), "{server}");
        }
    }
    let base64 = "/9j4AAQSkZJRgABAQ/EASABIAAD";
    for (name, value) in [
        // Not a path or a name of a variable, though it starts as one.
        ("ssh-key", base64),
        ("ssh-key", "/9j4/AAQSkZJRgA+BAQ"),
        ("ssh-key", "/9j4/AAQSkZJRgABAQ=="),
        ("ssh-key", "/a-long-single-name"),
        ("ssh-key", "/home/u/x y/a-long-name"),
        ("api-key", "AKIAIOSFODNN7EXAMPLE"),
        ("api-key", "SOME_WORDS_IN_CAPITALS"),
        ("api-key", "ONEWORDTHATENDSINKEY"),
        ("api-key", "anthropic_api_key"),
        ("api-key", "_ANTHROPIC__API_KEY"),
        // Random, though each run between two slashes is short.
        ("ssh-key", "/aB3dEf/5gH7iJ2k/Lm4NoP6/qR8sT0uV"),
        ("ssh-key", "/x7Kq/2mP9vB/c4Tz8Wd/Rf5Yh1Ng"),
        // A declared limit: the path of a file, below a volume's id and a container's.
        ("ssh-key", "/media/me/1A2B-3C4D/ssh/id_key"),
        (
            "tls-key",
            "/Users/me/Library/Containers/0F9A7C42-5B1E-4D83-9C6F-2E8B7A1D3C50/Data/tls/key",
        ),
        // The name says a variable follows, and what does is not the name of a secret's.
        ("token-env", "ghp_aB3dEf5gH7iJ2kLm4NoP6"),
        ("token-env", "SOME_WORDS_IN_CAPITALS"),
        ("token-env", path),
        ("token-environment-id", variable),
        // Not a key alone.
        ("password", path),
        ("token", path),
        ("token", variable),
        ("ssh-key-passphrase", path),
        ("webhook-key", "https://a-host.example/x"),
    ] {
        let upper = name.replace('-', "_").to_uppercase();
        for server in [
            json!({"args": [format!("--{name}"), value]}),
            json!({"args": [format!("--{name}={value}")]}),
            json!({"env": {upper.as_str(): value}}),
            json!({"env": {"A_OPTIONS": format!("--{name}=\"{value}\"")}}),
            json!({"env": {"A_OPTIONS": format!("--{name} \"{value}\"")}}),
        ] {
            let mut filter = after(json!({"x": server}));
            assert!(came_back(&mut filter, &prompt(json!(value))), "{server}");
        }
    }
    // A header is sent as it is: what stands in it is the key.
    for value in [path, variable] {
        let list = json!({"x": {"headers": {"X-Api-Key": value}}});
        assert!(came_back(&mut after(list), &prompt(json!(value))));
        let list = json!({"x": {"oauth": {"key": value}}});
        assert!(came_back(&mut after(list), &prompt(json!(value))));
    }
}

/// An address that is signed, or that brings a code to trade for a token, needs nothing more.
#[test]
fn the_signature_of_an_address_is_remembered() {
    let signature = "Ab3dEf6hIj9lMn2pQr5tUv8x";
    for name in [
        "sig",
        "code",
        "Signature",
        "X-Amz-Signature",
        "X-Goog-Signature",
    ] {
        let address = format!("https://a-host.example/c?sv=2024&{name}={signature}&x=y");
        for list in [
            json!({"x": {"env": {"BLOB_SAS_URL": address}}}),
            json!({"x": {"headers": {"X-Site": address}}}),
            json!({"x": {"args": [address]}}),
            json!({"x": {"url": address}}),
        ] {
            for text in [signature, &address] {
                assert!(
                    came_back(&mut after(list.clone()), &prompt(json!(text))),
                    "{list}"
                );
            }
        }
    }
    let plain = "https://a-host.example/c?design=a-long-word-of-it&postcode=a-long-word-of-it";
    let list = json!({"x": {"env": {"API": plain}}});
    pass(&mut after(list), &prompt(json!(plain)));
}

/// No name says that an address of its own has no credential in it.
#[test]
fn a_credential_in_an_address_is_remembered_under_any_name() {
    let user = format!("https://app:{SECRET}@a-host.example/x");
    let parameter = format!("https://a-host.example/x?a=b&token={SECRET}");
    for address in [&user, &parameter] {
        for list in [
            json!({"x": {"headers": {"Referer": address}}}),
            json!({"x": {"headers": {"Origin": format!("see {address}")}}}),
            json!({"x": {"headers": [{"name": "Referer", "value": address}]}}),
            json!({"x": {"env": {"REGISTRY_PATH": address}}}),
            json!({"x": {"env": {"HOME": format!("https://b.example,{address}")}}}),
            json!({"x": {"env": [format!("REGISTRY_PATH={address}")]}}),
            json!({"x": {"env": {"NOTES": format!("/a/path {address}")}}}),
            json!({"x": {"env": {"NODE_OPTIONS": format!("--proxy={address}")}}}),
        ] {
            assert!(
                came_back(&mut after(list.clone()), &prompt(json!(SECRET))),
                "{list}"
            );
        }
    }
    let plain = "https://a-long-host-name.example/x?a=b";
    let list = json!({"x": {"headers": {"Referer": plain}, "env": {"A_PATH": plain}}});
    pass(&mut after(list), &prompt(json!(plain)));
}

/// What comes back is the credential alone, without what stood around it in its field.
#[test]
fn a_credential_is_found_out_of_what_it_was_written_in() {
    for (value, back) in [
        (format!("postgres://app:{SECRET}@db"), SECRET),
        (format!("Token:{SECRET}"), SECRET),
        (format!("?api_key={SECRET}&fmt=json"), SECRET),
        (format!(r#"{{"apiKey":"{SECRET}"}}"#), SECRET),
        (
            format!("sqlserver://a-host:1433;user=a;pwd={SECRET}"),
            SECRET,
        ),
        (format!("someone@{SECRET}"), SECRET),
        (format!("{SECRET}\na-long-word-after-it"), SECRET),
        (format!("https://a-host.example/x {SECRET}"), SECRET),
        // No part between two cuts is long enough.
        ("Basic YWJjZGVmZ2hpams=".into(), "YWJjZGVmZ2hpams="),
        ("Bearer abcdefghij,klmnop".into(), "abcdefghij,klmnop"),
        ("API_KEY=abcdefghij,klmnop".into(), "abcdefghij,klmnop"),
        ("a=1; Bearer abcdefghij,klmnop".into(), "abcdefghij,klmnop"),
        (
            "abcdefghij:klmnop and-a-long-word".into(),
            "abcdefghij:klmnop",
        ),
        ("abcdefgh ijklmnop ;".into(), "abcdefgh ijklmnop"),
        ("ab,abcdefgh,ijklmnop".into(), "abcdefgh,ijklmnop"),
        (
            "abcdefgh,ijklmnop,and-a-longer-word".into(),
            "abcdefgh,ijklmnop",
        ),
        // As long as it must be, and no longer.
        ("abcdefgh ijklmno".into(), "abcdefgh ijklmno"),
        ("abcdefgh:ijklmno".into(), "abcdefgh:ijklmno"),
        // Quotes that are needed to be that long.
        ("<abcdefghijklmn>".into(), "<abcdefghijklmn>"),
    ] {
        for list in [
            json!({"x": {"env": {"A": value}}}),
            json!({"x": {"headers": {"A": value}}}),
            json!({"x": {"env": [value]}}),
        ] {
            assert!(
                came_back(
                    &mut after(list.clone()),
                    &prompt(json!(format!("use {back} now")))
                ),
                "{list}"
            );
        }
    }
    let mut filter = after(json!({"x": {"env": {"A": "abcdefgh ijklmn"}}}));
    pass(&mut filter, &prompt(json!("abcdefgh ijklmn")));
}

#[test]
fn a_servers_own_name_makes_no_credentials_of_the_rest_of_it() {
    for name in ["headers", "env", "oauth", "Env"] {
        let list = json!({name: {"command": "a-long-command-word", "env": {"K": SECRET}}});
        let mut filter = after(list);
        pass(&mut filter, &prompt(json!("a-long-command-word")));
        assert!(came_back(&mut filter, &prompt(json!(SECRET))), "{name}");
    }
}

#[test]
fn a_dropped_credential_is_found_in_either_case() {
    let key = "deadbeef0123456789abcdef01234567";
    for (sent, back) in [
        (key.to_owned(), key.to_uppercase()),
        (key.to_uppercase(), key.to_owned()),
    ] {
        let list = json!({"x": {"headers": {"X-Api-Key": sent}}});
        assert!(came_back(&mut after(list), &prompt(json!(back))));
    }
}

#[test]
fn a_field_named_for_a_secret_has_no_ordinary_value() {
    for word in [
        "key",
        "token",
        "secret",
        "pass",
        "auth",
        "cookie",
        "credential",
        "webhook",
        "dsn",
    ] {
        for name in [
            format!("A_{}_B", word.to_uppercase()),
            format!("x{}{}", word[..1].to_uppercase(), &word[1..]),
        ] {
            for (key, value) in [
                ("env", "/home/u/projects"),
                ("env", "http://localhost:3000"),
                ("env", "~/Documents/Notes"),
                ("headers", "http://localhost:3000"),
                ("headers", "application/json"),
            ] {
                // But the path of a key's own file.
                let path = (word, key) == ("key", "env") && !value.contains("://");
                for (list, remembered) in [
                    (json!({"x": {key: {name.clone(): value}}}), !path),
                    (
                        json!({"x": {key: {name.clone(): {"value": [value]}}}}),
                        true,
                    ),
                    (json!({"x": {key: [format!("{name}={value}")]}}), !path),
                ] {
                    assert_eq!(
                        came_back(&mut after(list.clone()), &prompt(json!(value))),
                        remembered,
                        "{list}"
                    );
                }
            }
        }
    }
    // The name of what is around the list says nothing about what is in it.
    let mut filter = after(json!({"auth-keys": {"env": {"ROOT": "/home/u/projects"}}}));
    pass(&mut filter, &prompt(json!("/home/u/projects")));
}

#[test]
fn what_only_resembles_an_ordinary_value_is_remembered() {
    for (key, value) in [
        ("headers", "http://u:p@a-host.example/"),
        ("headers", "a_b://a-host.example/abc"),
        ("headers", "://a-host.example/abc"),
        ("headers", "*/a-word-of-16-or-more"),
        ("headers", "/home/u/projects"),
        ("env", "home/u/projects/x"),
        ("env", "~someone/projects/x"),
        ("env", "x /one-slash-and-no-more"),
        ("headers", "AbCdEfGh01/23456789xyz"),
        ("headers", "application/json/abcdef"),
        ("headers", "api_key=application/json"),
        ("headers", "application/js:on-abcdef"),
    ] {
        let list = json!({"x": {key: {"A": value}}});
        assert!(
            came_back(&mut after(list.clone()), &prompt(json!(value))),
            "{list}"
        );
    }
}

#[test]
fn credentials_that_start_alike_are_told_apart() {
    let mut filter = after(
        json!({"x": {"env": {"A": "same-start-0123456789-A", "B": "same-start-0123456789-B"}}}),
    );
    pass(&mut filter, &prompt(json!("same-start-0123456789-C")));
    assert!(came_back(
        &mut filter,
        &prompt(json!("same-start-0123456789-C same-start-0123456789-B"))
    ));
}

#[test]
fn past_what_can_be_remembered_the_session_ends() {
    let list = |from: usize, n: usize| {
        let env: serde_json::Map<_, _> = (from..from + n)
            .map(|i| (format!("K{i}"), json!(format!("made-up-value-{i:08}"))))
            .collect();
        servers(json!({"x": {"env": env}}))
    };
    let mut filter = open();
    pass(&mut filter, &list(0, MOST_VALUES));
    pass(&mut filter, &list(0, MOST_VALUES));
    let one_more = filter.line(list(MOST_VALUES, 1).to_string().as_bytes());
    assert_eq!(one_more.expect_err("refused").rule, Rule::TooManyDropped);

    // A value too short to be looked for in a text counts too: no name may show it.
    let short = |from: usize, n: usize| {
        let env: Vec<_> = (from..from + n).map(|i| json!(format!("v{i}"))).collect();
        servers(json!({"x": {"env": env}}))
    };
    let mut filter = open();
    pass(&mut filter, &short(0, MOST_VALUES));
    pass(&mut filter, &short(0, MOST_VALUES));
    let one_more = filter.line(short(MOST_VALUES, 1).to_string().as_bytes());
    assert_eq!(one_more.expect_err("refused").rule, Rule::TooManyDropped);

    let half = |c: &str| json!({"x": {"env": {"A": c.repeat(MOST_BYTES / 2)}}});
    let mut filter = after(half("a"));
    pass(&mut filter, &servers(half("b")));
    let one_more = filter.line(servers(json!({"x": server()})).to_string().as_bytes());
    assert_eq!(one_more.expect_err("refused").rule, Rule::TooManyDropped);
}

/// The search takes the same steps for each byte of the text, whatever is remembered. Trying each
/// value takes a thousand times longer for a thousand of them.
#[test]
fn the_search_takes_no_longer_for_values_made_to_slow_it() {
    let alike = |values: usize, long: usize| {
        let env: Vec<_> = (0..values)
            .map(|i| json!(format!("{}{i:04}", "A".repeat(long - 4))))
            .collect();
        after(json!({"x": {"env": env}}))
    };
    let text = "A".repeat(1 << 20);
    // The least of a few: whatever else runs on the machine only adds.
    let took = |filter: &Filter| {
        let once = || {
            let started = std::time::Instant::now();
            assert!(filter.dropped.check(&text).is_ok());
            started.elapsed()
        };
        once();
        (0..3).map(|_| once()).min().expect("three")
    };
    let one = took(&alike(1, 250));
    println!("one of 250 bytes took {one:?}");
    for (values, long) in [(MOST_VALUES, 250), (256, 1000), (1, MOST_BYTES)] {
        let many = took(&alike(values, long));
        println!("{values} of {long} bytes took {many:?}");
        assert!(
            many < one * 50,
            "{values} of {long} bytes took {many:?}, and one of 250 took {one:?}"
        );
    }
}

/// What finds the values is built once for all a line or a start brings, not once for each.
#[test]
fn a_list_is_made_ready_once() {
    let list = |from: usize, values: usize| {
        let env: Vec<_> = (from..from + values)
            .map(|i| json!(format!("made-up-value-{i:08}")))
            .collect();
        json!({"x": {"env": env}, "y": {"headers": {"A": SECRET}}})
    };
    let mut filter = after(list(0, 500));
    assert_eq!(filter.builds(), 1);
    for _ in 0..100 {
        pass(&mut filter, &servers(list(0, 500)));
        pass(&mut filter, &prompt(json!("hi")));
    }
    assert_eq!(filter.builds(), 1);
    // What a later list brings is found too, after a search that did not know it.
    let mut later = after(list(0, 500));
    pass(&mut later, &prompt(json!("made-up-value-00000900")));
    pass(&mut later, &servers(list(900, 1)));
    assert!(came_back(
        &mut later,
        &prompt(json!("made-up-value-00000900"))
    ));
    // A list with something new makes it once more, so many times and no more.
    for n in 1..MOST_BUILDS {
        pass(&mut filter, &servers(list(500 + n, 1)));
        assert_eq!(filter.builds(), n + 1);
    }
    pass(&mut filter, &servers(list(0, 500)));
    let one_more = filter.line(servers(list(900, 1)).to_string().as_bytes());
    assert_eq!(one_more.expect_err("refused").rule, Rule::TooManyDropped);
}

/// The specification of a secret's name: every name that is one, and every name that sounds like
/// one and is not. A name goes here before the rule changes.
#[test]
fn a_secret_is_told_by_its_name() {
    // What the name alone decides about, in each place a name is read in.
    let address = "http://localhost:3000/a";
    let places = |name: &str| {
        [
            (json!({"args": [format!("--{name}"), SECRET]}), SECRET),
            (json!({"args": [format!("--{name}={SECRET}")]}), SECRET),
            (json!({"args": [format!("{name}={SECRET}")]}), SECRET),
            (
                json!({"url": format!("https://h/?{name}={SECRET}")}),
                SECRET,
            ),
            (json!({"env": {name: address}}), address),
        ]
    };
    let remembers = |server: &Value, text: &str| {
        came_back(&mut after(json!({"x": server})), &prompt(json!(text)))
    };
    for name in [
        // Of the recorded sessions and of what the first rounds found.
        "LAB_KEY",
        "Authorization",
        "Proxy-Authorization",
        "API_KEY",
        "api_key",
        "apiKey",
        "X-Api-Key",
        "access_token",
        "clientSecret",
        "A_TOKEN_PATH",
        "SLACK_WEBHOOK_URL",
        "SENTRY_DSN",
        "Set-Cookie",
        "SSH_KEYS",
        "TOKENS",
        "SECRETS",
        "DB_PASS",
        "DBPassword",
        "PASSWORDS",
        "MYSQL_PASSWD",
        "GPG_PASSPHRASE",
        "OAUTH2_CLIENT",
        "authentication",
        "COOKIES",
        "AWS_CREDENTIALS",
        "CREDS",
        "WEBHOOKS",
        "TOKEN2",
        "API_KEY_1",
        "HTTPToken",
        "AWSAccessKeyId",
        // The number of one, as it counts when written apart. A role's secret id is a secret.
        "token_id",
        "tokenid",
        "secretid",
        "accesskeyid",
        "awsaccesskeyid",
        "apikeyid",
        "APIKEYIDS",
        // Two words written as one.
        "APIKEY",
        "APIKEYS",
        "APITOKEN",
        "accesskey",
        "secretkey",
        "privatekey",
        "authtoken",
        "accesstoken",
        "clientsecret",
        "PGPASSWORD",
        "SSHPASS",
        "TS_AUTHKEY",
        "SQLCMDPASSWORD",
        "hapikey",
        "githubtoken",
        "sessiontoken",
        "refreshtoken",
        "slacktoken",
        "vaulttoken",
        "sastoken",
        "usertoken",
        "idtoken",
        "dbpassword",
        "smtppassword",
        "rootpassword",
        "adminpassword",
        "dbpass",
        "apisecret",
        "appsecret",
        "masterkey",
        "licensekey",
        "openaiapikey",
        "SLACKWEBHOOK",
        "DISCORDWEBHOOK",
        "WEBHOOKURL",
        "SLACK_WEBHOOKURL",
        // Capitals with another word after them.
        "APIKEYId",
        "APITOKENUser",
        // Capitals with a small `s`, and what only starts as `--no-auth` does.
        "apiKEYs",
        "TOKENs",
        "no-proxy-password",
        "no-auth-token",
    ] {
        for (server, text) in places(name) {
            assert!(remembers(&server, text), "{server}");
        }
    }
    // What was remembered when a name was a secret's for holding one of the words anywhere, and is
    // no longer: ordinary words, and a secret's word with another glued after it.
    for name in [
        "BYPASS_CACHE",
        "bypassCache",
        "bypass-cache",
        "COMPASS_URL",
        "author",
        "AUTHORITY_URL",
        "KEYCLOAK_URL",
        "KEYBOARD",
        "MONKEY",
        "hotkey",
        "monkeyid",
        "TOKENIZER",
        "tokenidea",
        "SECRETARY",
        "PASSENGER",
        "tokenvalue",
        "secretvalue",
        "passwordfile",
        "keyfile",
        "authheader",
        "cookiejar",
    ] {
        for (server, text) in places(name) {
            assert!(!remembers(&server, text), "{server}");
        }
    }
    // The same of what is told by more than a name.
    let path = "/run/user/1000/a-folder/agent";
    for (server, text) in [
        (json!({"args": ["--no-auth", SECRET]}), SECRET),
        (json!({"args": ["--noauth", SECRET]}), SECRET),
        (
            json!({"env": {"NODE_OPTIONS": "--max-old-space-size=4096"}}),
            "--max-old-space-size",
        ),
        (
            json!({"env": {"JAVA_TOOL_OPTIONS": "-XX:+UseContainerSupport"}}),
            "-XX:+UseContainerSupport",
        ),
        (
            json!({"env": {"AWS_PROFILE": "a-company-production"}}),
            "a-company-production",
        ),
        (
            json!({"env": {"GCP_PROJECT_ID": "a-company-production"}}),
            "a-company-production",
        ),
        (json!({"env": {"SSH_AUTH_SOCK": path}}), path),
        (
            json!({"env": {"GOOGLE_APPLICATION_CREDENTIALS": path}}),
            path,
        ),
        (
            json!({"args": ["-e", format!("SSH_AUTH_SOCK={path}")]}),
            path,
        ),
        (
            json!({"args": ["-e", format!("GOOGLE_APPLICATION_CREDENTIALS={path}")]}),
            path,
        ),
    ] {
        assert!(!remembers(&server, text), "{server}");
    }
    // With a value attached it takes one, so it turns nothing off.
    assert!(remembers(
        &json!({"args": [format!("--no-auth={SECRET}")]}),
        SECRET
    ));
}

/// Each byte of a long value is read a few times, however it is cut: a value of the engine's can
/// be as long as a line. In a debug build a call for each name in one overflows the stack here.
#[test]
fn a_long_value_is_read_a_few_times() {
    let read = |server: Value| {
        super::dropped::READ.with(|read| read.set(0));
        // Past what can be remembered it ends the session, which is as good here.
        let _ = open().line(servers(json!({"x": server})).to_string().as_bytes());
        super::dropped::READ.with(std::cell::Cell::get)
    };
    for piece in [
        "a=",
        "a:",
        "a: ",
        "a=\"",
        "\"",
        "a=;",
        ";",
        ",",
        "=",
        ":",
        " ",
        "a=,",
        "a,",
        "@",
        "&a=",
        "a?a=",
        "--a=",
        "--a ",
        "-a:",
        "--token ",
        "https://a,",
        "https://a ",
        "https://",
        "a=https://a;",
        "a://a:a@",
        "/a",
        "jdbc:",
        "-XX:",
    ] {
        let long = piece.repeat((16 << 10) / piece.len());
        for server in [
            json!({"args": [long]}),
            json!({"args": ["--header", long]}),
            json!({"args": ["--token", long]}),
            json!({"url": long}),
            json!({"env": {"PATH": long}}),
            json!({"env": {"A": long}}),
            json!({"env": [long]}),
            json!({"env": {"NODE_OPTIONS": long}}),
            json!({"headers": {"A": long}}),
        ] {
            let times = read(server.clone()) / long.len();
            let place = server.to_string();
            assert!(
                times < 40,
                "{piece:?} in {} is read {times} times",
                &place[..40]
            );
        }
    }
}

/// These options take no credential, so what follows one is as any other argument.
#[test]
fn an_option_that_only_sounds_like_a_secret_takes_none() {
    for args in [
        json!(["--no-auth", "@scope/a-long-package"]),
        json!(["--bypass-cache", "/a/path/of-some-length"]),
        json!(["--author", "A-Long-Name Surname"]),
        json!(["-H", "User-Agent: a-client/1.0 (some system)"]),
    ] {
        let said = args[1].clone();
        pass(&mut after(json!({"x": {"args": args}})), &prompt(said));
    }
    // These name a path that holds a credential, and any other value of theirs is one.
    for name in ["GOOGLE_APPLICATION_CREDENTIALS", "SSH_AUTH_SOCK"] {
        for value in [
            SECRET.to_owned(),
            format!(r#"{{"private_key": "{SECRET}"}}"#),
        ] {
            for server in [
                json!({"env": {name: value}}),
                json!({"env": [format!("{name}={value}")]}),
                json!({"args": ["-e", format!("{name}={value}")]}),
            ] {
                let mut filter = after(json!({"x": server}));
                assert!(came_back(&mut filter, &prompt(json!(SECRET))), "{server}");
            }
        }
    }
    // Of a variable of options only their names are not remembered.
    for value in [
        format!("--a-token={SECRET}"),
        format!("--token {SECRET}"),
        format!("-Dstore.keyStorePassword={SECRET} -Dx=y"),
        format!("--max-old-space-size=4096 --token {SECRET}"),
        format!("-H 'Authorization: Bearer {SECRET}'"),
        format!("--header=\"Authorization: Bearer {SECRET}\""),
        format!("-u admin:{SECRET}"),
        format!("--user=admin:{SECRET} -v"),
        format!("{{\"apiKey\":\"{SECRET}\"}}"),
        format!("-Ddb.pwd={SECRET}"),
        SECRET.to_owned(),
    ] {
        for list in [
            json!({"x": {"env": {"JAVA_TOOL_OPTIONS": value}}}),
            json!({"x": {"env": [format!("JAVA_TOOL_OPTIONS={value}")]}}),
        ] {
            assert!(came_back(&mut after(list), &prompt(json!(SECRET))));
        }
    }
    // A secret's name in them has no ordinary value, and short words side by side are one.
    for (value, back) in [
        ("--a-token=/home/u/projects -v", "/home/u/projects"),
        (
            "-v --a-token http://localhost:3000",
            "http://localhost:3000",
        ),
        (
            "-v --with correct horse battery --x",
            "correct horse battery",
        ),
        // One dash may start an option with its value, or the value.
        ("-v -pa-long-password", "-pa-long-password"),
        ("-v -pa-long-password==", "-pa-long-password"),
        ("--token -a-long-password:x", "-a-long-password"),
        // `--no-` with a value turns nothing off.
        ("--no-auth=/home/u/projects -v", "/home/u/projects"),
    ] {
        let list = json!({"x": {"env": {"A_OPTIONS": value}}});
        assert!(came_back(&mut after(list), &prompt(json!(back))), "{value}");
    }
    let plain = "--config=/home/u/projects/x --no-auth /home/u/projects/y \
                 --token --an-option-with-a-long-name --token x -Da.long.name.of.it=y";
    let list = json!({"x": {"env": {"A_OPTIONS": plain}}});
    pass(&mut after(list), &prompt(json!(plain)));
    // Not each item of an array, nor under a secret's name, nor in a header.
    for list in [
        json!({"x": {"env": {"NODE_OPTIONS": [SECRET]}}}),
        json!({"x": {"env": {"AUTH_OPTIONS": SECRET}}}),
        json!({"x": {"headers": {"A_OPTIONS": SECRET}}}),
    ] {
        assert!(came_back(&mut after(list), &prompt(json!(SECRET))));
    }
    let name = "--an-option-with-a-long-name";
    for (list, back) in [
        (json!({"x": {"headers": {"A_OPTIONS": name}}}), name),
        (json!({"x": {"env": {"AUTH_OPTIONS": name}}}), name),
        (
            json!({"x": {"env": {"AUTH_OPTIONS": "--x http://localhost:3000"}}}),
            "http://localhost:3000",
        ),
    ] {
        assert!(came_back(&mut after(list), &prompt(json!(back))));
    }
}

// The reason.

/// The owner has to find what ended the session, and is told no part of the value.
#[test]
fn a_refusal_says_where_the_credential_was_dropped_from() {
    let bearer = format!("Bearer {SECRET}");
    let long = "a".repeat(41);
    for (list, told) in [
        (
            json!({"a server": {"env": {"A_KEY": SECRET}}}),
            ": list `env`, server `a server`, field `A_KEY`",
        ),
        (
            json!({"x": {"headers": {"Authorization": bearer}}}),
            ": list `headers`, server `x`, field `Authorization`",
        ),
        (
            json!({"x": {"headers": [{"name": "A-B", "value": bearer}]}}),
            // The name is a string of the list too.
            ": list `headers`, server `x`",
        ),
        (
            json!({"x": {"oauth": {"clientSecret": SECRET}}}),
            ": list `oauth`, server `x`, field `clientSecret`",
        ),
        (
            json!({"x": {"args": ["--token", SECRET]}}),
            ": list `args`, server `x`, field `--token`",
        ),
        (
            json!({"x": {"args": ["--header", format!("A-B: {SECRET}")]}}),
            ": list `args`, server `x`, field `--header`",
        ),
        // What stands before a `:` or a `=` in a value may be half of it.
        (
            json!({"x": {"args": ["-u", format!("key-9f8a7b6c5d4e:{SECRET}")]}}),
            ": list `args`, server `x`, field `-u`",
        ),
        (
            json!({"x": {"args": [format!("key-9f8a7b6c5d4e={SECRET}")]}}),
            ": list `args`, server `x`",
        ),
        (
            json!({"x": {"args": [format!("key-9f8a7b6c5d4e: {SECRET}")]}}),
            ": list `args`, server `x`",
        ),
        (
            json!({"x": {"args": [format!("Server=h;key-9f8a7b6c5d4e={SECRET}")]}}),
            ": list `args`, server `x`",
        ),
        (
            json!({"x": {"args": ["-pkey-9f8a7b6c5d4e", format!("A_KEY={SECRET}")]}}),
            ": list `args`, server `x`",
        ),
        (
            json!({"x": {"env": [format!("abc={SECRET}")]}}),
            ": list `env`, server `x`",
        ),
        (
            json!({"x": {"env": {"A_OPTIONS": format!("-u key-9f8a7b6c5d4e:{SECRET}")}}}),
            ": list `env`, server `x`, field `A_OPTIONS`",
        ),
        (
            json!({"x": {"url": format!("https://{SECRET}@h/")}}),
            ": list `url`, server `x`",
        ),
        (
            json!({"x": {"env": {"K": {"deeper": SECRET}}}}),
            ": list `env`, server `x`, field `K`",
        ),
        // Of the one that came back, among others.
        (
            json!({"x": {"env": {"A": "made-up-value-one", "B": "made-up-value-two", "K": SECRET,
                "C": "made-up-value-ten"}}}),
            ": list `env`, server `x`, field `K`",
        ),
        // A name that is long, or not plain, or shows some of a value, is left out.
        (json!({&long: {"env": {&long: SECRET}}}), ": list `env`"),
        (
            json!({&long[1..]: {"env": {"é": SECRET}}}),
            &format!(": list `env`, server `{}`", &long[1..]),
        ),
        (json!({"a\nb": {"env": {"a`b": SECRET}}}), ": list `env`"),
        (json!({"": {"env": {"": SECRET}}}), ": list `env`"),
        (
            json!({SECRET: {"env": {&SECRET[..9]: SECRET}}}),
            ": list `env`",
        ),
        (
            json!({"x": {"env": {"K": SECRET, "shortpassword": "Bearer shortpassword"}},
                "shortpass": {}}),
            ": list `env`, server `x`, field `K`",
        ),
        (
            json!({"shortpass": {"env": {"my_shortpassword": SECRET, "K": "shortpassword"}}}),
            ": list `env`",
        ),
        // The whole item is a value, and its start may be one as well.
        (
            json!({"x": {"env": [format!("{SECRET}==")]}}),
            ": list `env`, server `x`",
        ),
    ] {
        let refusal = after(list.clone())
            .line(
                prompt(json!(format!("use {SECRET}")))
                    .to_string()
                    .as_bytes(),
            )
            .expect_err("refused");
        assert_eq!(refusal.rule.to_string(), format!("{CAME_BACK}{told}"));
        let shown = format!("{refusal} {refusal:?}");
        assert!(
            !shown.contains(&SECRET[..8]) && !shown.contains("9f8a"),
            "{list}"
        );
    }
}

#[test]
fn a_refusal_says_where_and_which_rule() {
    let hidden = request(json!({"subtype": "mcp_set_servers", "servers": {}, "x": 1}));
    let mut block = prompt(
        json!([{"type": "text", "text": "a"}, {"type": "image", "source": {
        "type": "base64", "media_type": "image/svg", "data": ""}}]),
    );
    for (message, reason) in [
        (
            hidden,
            "line 2, control_request.request.mcp_set_servers: unknown field `x`",
        ),
        (
            block.take(),
            "line 2, user.message.content.[].image.source.base64.media_type: not a value this place takes",
        ),
        (
            request(json!({"subtype": "new_one"})),
            "line 2, control_request.request: unknown subtype `new_one`",
        ),
        (json!([]), "line 2: not a value this place takes"),
    ] {
        assert_eq!(
            judge(&message.to_string())
                .expect_err("refused")
                .to_string(),
            reason
        );
    }
}

#[test]
fn a_new_name_is_given_only_when_it_is_at_most_40_letters() {
    let named = |name: &str| refused(&request(json!({"subtype": "interrupt", name: 1})));
    let forty = "a_Z".repeat(13) + "b";
    assert_eq!(named(&forty), unknown("field", &forty));
    for name in [
        &format!("{forty}c"),
        "",
        "a1",
        "a-b",
        "a b",
        "é",
        SECRET,
        "http://x",
        "a\nb",
    ] {
        assert_eq!(named(name), withheld("field"), "{name}");
    }
    assert_eq!(refused(&json!({"type": SECRET})), withheld("type"));
    assert_eq!(
        refused(&request(json!({"subtype": SECRET}))),
        withheld("subtype")
    );
}

#[test]
fn a_filter_shows_no_credential_of_its_own() {
    let filter = after(json!({"x": server()}));
    let shown = format!("{filter:?}");
    assert!(
        shown.contains("Dropped(2 values)") && !shown.contains(SECRET),
        "{shown}"
    );
    assert_eq!(format!("{:?}", Dropped::default()), "Dropped(0 values)");
}

/// The rule of `crates/broker/tests/integration/neutral.rs`, held here by the files that must follow it.
#[test]
fn the_filter_names_no_engine() {
    for source in [
        include_str!("../input.rs"),
        include_str!("dropped.rs"),
        include_str!("json.rs"),
        include_str!("shape.rs"),
        include_str!("table.rs"),
    ] {
        assert!(!source.to_lowercase().contains(concat!("t", "3")));
    }
}
