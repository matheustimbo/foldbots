//! The filter from outside: lines in, lines or refusals out. Every credential is made up.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::dropped::{Dropped, MOST_BYTES, MOST_VALUES};
use super::shape::{Fields, Shape};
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
    let text = Value::from(rows()).to_string();
    let missing: Vec<_> = names
        .iter()
        .filter(|name| !text.contains(&format!("\"{name}\"")))
        .collect();
    assert!(missing.is_empty(), "no row tests {missing:?}");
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
    judge(&padded(prompt(json!("hi")), table::LINE)).expect("at the bound");
    assert_eq!(
        judge(&padded(prompt(json!("hi")), table::LINE + 1))
            .expect_err("refused")
            .rule,
        Rule::TooLarge
    );
}

#[test]
fn each_text_and_list_has_its_bound() {
    let long = |n: usize| "x".repeat(n);
    let rename =
        |n| request(json!({"subtype": "rename_session", "source": "host", "title": long(n)}));
    let model = |n| request(json!({"subtype": "set_model", "model": long(n)}));
    let task = |n| request(json!({"subtype": "stop_task", "task_id": long(n)}));
    let error = |n| json!({"type": "control_response", "response": {"subtype": "error", "request_id": "r", "error": long(n)}});
    let answer = |n| success(json!({"action": "accept", "content": {"a": long(n - 8)}}));
    let blocks = |n| prompt(Value::from(vec![json!({"type": "text", "text": "x"}); n]));
    let cases: [(&dyn Fn(usize) -> Value, usize); 6] = [
        (&rename, 4096),
        (&model, 256),
        (&task, 128),
        (&error, 1 << 16),
        (&answer, 1 << 16),
        (&blocks, 256),
    ];
    for (message, bound) in cases {
        passed(&message(bound));
        assert_eq!(refused(&message(bound + 1)), Rule::TooLarge, "{bound}");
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

fn came_back(filter: &mut Filter, message: &Value) -> bool {
    match filter.line(message.to_string().as_bytes()) {
        Ok(_) => false,
        Err(refusal) => {
            assert!(!format!("{refusal} {refusal:?} {filter:?}").contains(SECRET));
            assert_eq!(refusal.rule, Rule::DroppedCameBack);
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
    // As a new name it is refused and withheld, even when it is all letters.
    let letters = "abcdefghijklmnopqrst";
    let mut message = servers(json!({"x": {"headers": {"A": letters}}}));
    message["request"][letters] = json!(1);
    assert_eq!(refused(&message), withheld("field"));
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
    // A value of several words is remembered whole.
    let mut filter =
        after(json!({"x": {"env": {"A": "several words, one of them long-enough-alone"}}}));
    pass(&mut filter, &prompt(json!("long-enough-alone")));
    assert!(came_back(
        &mut filter,
        &prompt(json!("several words, one of them long-enough-alone"))
    ));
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

    let half = |c: &str| json!({"x": {"env": {"A": c.repeat(MOST_BYTES / 2)}}});
    let mut filter = after(half("a"));
    pass(&mut filter, &servers(half("b")));
    let one_more = filter.line(servers(json!({"x": server()})).to_string().as_bytes());
    assert_eq!(one_more.expect_err("refused").rule, Rule::TooManyDropped);
}

// The reason.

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
        shown.contains("Dropped(1 values)") && !shown.contains(SECRET),
        "{shown}"
    );
    assert_eq!(format!("{:?}", Dropped::default()), "Dropped(0 values)");
}

/// The rule of `crates/broker/tests/neutral.rs`, held here by the files that must follow it.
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
