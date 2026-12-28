//! The engine's arguments in, the provider's out. Every credential is made up.

use serde_json::{Map, Value, json};

use super::{OPTIONS, Own, Refusal, Rule, Start, Takes};
use crate::input::{self, Name};

const SECRET: &str = "LAB-MADE-UP-VALUE-0123456789";
const UUID: &str = "01234567-89ab-cdef-0123-456789abcdef";

/// What every session the engine starts has.
const LINES: [&str; 5] = [
    "--output-format",
    "stream-json",
    "--verbose",
    "--input-format",
    "stream-json",
];

fn list(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

fn object(value: Value) -> Map<String, Value> {
    value.as_object().expect("an object").clone()
}

/// The arguments the provider starts with.
fn provider(args: &[String], own: &Own) -> Result<Vec<String>, Refusal> {
    super::provider(args, own).map(|start| start.args)
}

fn unknown(option: &str) -> Rule {
    Rule::Unknown(Name::of_option(option, &Default::default()))
}

/// A server list whose one header is this.
fn config(header: &str) -> String {
    json!({"mcpServers": {"x": {"type": "http", "headers": {"A": header}}}}).to_string()
}

fn own() -> Own {
    Own {
        servers: object(json!({"own": {"type": "http", "url": "http://127.0.0.1:1/mcp"}})),
        settings: object(json!({"ours": true})),
        ..Own::default()
    }
}

/// The arguments that pass of `LINES` and `more`, without `LINES`, and with nothing of our own
/// but the strict flag, which is left out here too.
fn passed(more: &[&str]) -> Vec<String> {
    let args = list(&[&LINES, more].concat());
    let mut out = provider(&args, &Own::default()).unwrap_or_else(|refusal| panic!("{refusal}"));
    assert_eq!(out[..LINES.len()], list(&LINES));
    assert_eq!(out.pop().as_deref(), Some("--strict-mcp-config"));
    out.split_off(LINES.len())
}

fn refused(more: &[&str]) -> Rule {
    let args = list(&[&LINES, more].concat());
    let refusal = provider(&args, &own()).expect_err(&format!("{more:?}"));
    assert!(
        !format!("{refusal} {refusal:?}").contains("LAB-"),
        "{refusal}"
    );
    refusal.rule
}

/// With no wall the owner's own servers load, so the flag that shuts them out goes, the engine's
/// own word of it too. By default it is always there.
#[test]
fn others_servers_load_only_when_asked() {
    let strict = |more: &[&str], own: &Own| {
        let args = list(&[&LINES, more].concat());
        let out = provider(&args, own).unwrap_or_else(|refusal| panic!("{refusal}"));
        out.iter().any(|arg| arg == "--strict-mcp-config")
    };
    let others = Own {
        others: true,
        ..Own::default()
    };
    for more in [&[][..], &["--strict-mcp-config"]] {
        assert!(strict(more, &Own::default()), "{more:?}");
        assert!(!strict(more, &others), "{more:?}");
    }
}

#[test]
fn the_version_alone_passes_as_it_came() {
    let version = list(&["--version"]);
    assert_eq!(provider(&version, &own()), Ok(version.clone()));
    for more in [&["--version"][..], &["--version", "--version"]] {
        assert_eq!(refused(more), unknown("--version"));
    }
    for more in [
        &["--version", "--model"][..],
        &["--model", "--version"],
        &["--version", "x"],
    ] {
        assert!(provider(&list(more), &own()).is_err(), "{more:?}");
    }
}

/// The argument lists of the recorded sessions, their redacted values made up.
#[test]
fn the_engines_own_starts_pass_with_our_servers_and_settings() {
    let ours = [
        "--strict-mcp-config",
        "--mcp-config",
        r#"{"mcpServers":{"own":{"type":"http","url":"http://127.0.0.1:1/mcp"}}}"#,
        "--allowedTools=mcp__own__*",
    ];
    let probe = [
        "--setting-sources=user,project,local",
        "--strict-mcp-config",
        "--no-session-persistence",
        "--settings",
        r#"{"disableAllHooks":true}"#,
    ];
    let out = provider(&list(&[&LINES[..], &probe].concat()), &own()).expect("passes");
    let expected = [
        "--setting-sources=user,project,local",
        "--no-session-persistence",
        "--settings",
        r#"{"disableAllHooks":true,"ours":true}"#,
    ];
    assert_eq!(out, list(&[&LINES[..], &expected, &ours].concat()));

    for session in [format!("--session-id={UUID}"), format!("--resume={UUID}")] {
        let kept = [
            "--thinking=adaptive",
            "--thinking-display=summarized",
            "--effort=high",
            "--model=a-model",
            "--permission-prompt-tool=stdio",
            "--tools=default",
            "--permission-mode=bypassPermissions",
            "--allow-dangerously-skip-permissions",
            "--include-partial-messages",
            "--add-dir=/w/project",
            "--add-dir=/w/files",
            &session,
            "--thinking-display",
            "summarized",
        ];
        let mut sent = kept.to_vec();
        sent.insert(5, "--allowedTools=mcp__engine__*");
        sent.extend([
            "--settings",
            r#"{"fastMode":false,"showThinkingSummaries":true}"#,
        ]);
        let out = provider(&list(&[&LINES[..], &sent].concat()), &own()).expect("passes");
        let settings = [
            "--settings",
            r#"{"fastMode":false,"showThinkingSummaries":true,"ours":true}"#,
        ];
        assert_eq!(out, list(&[&LINES[..], &kept, &settings, &ours].concat()));
    }
}

#[test]
fn the_engines_servers_and_tool_grants_never_pass() {
    let config = json!({"mcpServers": {"own": {"headers": {"Authorization": SECRET}}}}).to_string();
    let attached = format!("--mcp-config={config}");
    for more in [
        &["--mcp-config", &config][..],
        &["--mcp-config", &config, &config, "/etc/servers.json"],
        &[&attached],
        &[&attached, "--mcp-config", &config],
        &["--allowedTools=Bash,mcp__engine__*"],
        &["--allowedTools", "Bash", SECRET],
        &["--strict-mcp-config", "--strict-mcp-config"],
    ] {
        assert_eq!(passed(more), list(&[]), "{more:?}");
        assert_eq!(
            passed(&[more, &["--effort", "low"]].concat()),
            list(&["--effort", "low"])
        );
    }
    assert_eq!(refused(&["--mcp-config"]), Rule::NoValue("--mcp-config"));
    assert_eq!(
        refused(&["--mcp-config", "--model", "m"]),
        Rule::NoValue("--mcp-config")
    );
}

#[test]
fn an_attached_value_is_the_only_one() {
    for option in ["--mcp-config", "--allowedTools"] {
        for value in ["x", ""] {
            assert_eq!(
                refused(&[&format!("{option}={value}"), "a prompt"]),
                Rule::NoOption
            );
        }
    }
}

const CAME_BACK: &str = "it holds a credential dropped from a tool server list";

/// The owner is told where to look when a start is refused.
#[test]
fn a_refused_start_says_where_the_credential_was_dropped_from() {
    let servers = json!({"mcpServers": {"x": {"env": {"A_KEY": SECRET}}}}).to_string();
    let args = list(&[&LINES[..], &["--mcp-config", &servers, "--model", SECRET]].concat());
    let refusal = provider(&args, &own()).expect_err("refused").to_string();
    let told = format!("--model: {CAME_BACK}: list `env`, server `x`, field `A_KEY`");
    assert!(refusal.ends_with(&told), "{refusal}");
}

#[test]
fn a_credential_of_a_dropped_server_list_comes_back_in_no_argument() {
    // Which option it is in and where, once the rule is told.
    let place = |rule: Rule| match rule {
        Rule::Inside(name, path, rule) if rule.to_string().starts_with(CAME_BACK) => (name, path),
        rule => panic!("{rule:?}"),
    };
    let came_back = |name: &'static str, path: Vec<&'static str>| (name, path);
    let sent = config(&format!("Bearer {SECRET}"));
    let folder = format!("/{SECRET}");
    let skill = json!({"skillOverrides": {SECRET: "off"}}).to_string();
    let denied = json!({"deniedMcpServers": [{"serverName": SECRET}]}).to_string();
    for (argument, rule) in [
        (["--model", SECRET], came_back("--model", vec![])),
        (["--add-dir", &folder], came_back("--add-dir", vec![])),
        (
            ["--settings", &skill],
            came_back("--settings", vec!["skillOverrides", "[]"]),
        ),
        (
            ["--settings", &denied],
            came_back("--settings", vec!["deniedMcpServers"]),
        ),
    ] {
        passed(&argument);
        let attached = format!("--mcp-config={sent}");
        for list in [
            &["--mcp-config", sent.as_str()][..],
            &["--mcp-config", "{}", &sent],
            &[&attached],
        ] {
            assert_eq!(place(refused(&[list, &argument].concat())), rule);
            assert_eq!(place(refused(&[&argument, list].concat())), rule);
        }
    }
    // Below the configuration's own keys, in the values of a second option, and after one attached.
    let own = json!({"env": {"K": SECRET}, "mcpServers": {}}).to_string();
    let attached = format!("--mcp-config={own}");
    for list in [
        &["--mcp-config", own.as_str()][..],
        &["--mcp-config=x", "--mcp-config", "x", &own],
        &["--mcp-config", "x", &attached],
    ] {
        assert_eq!(
            place(refused(&[list, &["--model", SECRET]].concat())),
            came_back("--model", vec![])
        );
    }
    // A server's own name says nothing of what is in it.
    let named = json!({"mcpServers": {"env": {"command": "a-long-command-word"}}}).to_string();
    passed(&["--mcp-config", &named, "--model", "a-long-command-word"]);
    // Nor as the name of an option.
    let short = config("Bearer shortpassword");
    for option in ["--shortpassword", "--word", "--x-shortpassword"] {
        let rule = refused(&[option, "--mcp-config", &short]);
        assert_eq!(
            rule,
            Rule::Unknown(Name::of_option("--1", &Default::default()))
        );
    }
}

#[test]
fn the_input_filter_knows_the_credentials_the_arguments_held() {
    let lines = |more: &[&str]| {
        let args = list(&[&LINES, more].concat());
        let Start { mut input, .. } = super::provider(&args, &own()).expect("passes");
        let start = json!({"type": "control_request", "request_id": "r",
            "request": {"subtype": "initialize", "title": SECRET}});
        input.line(start.to_string().as_bytes())
    };
    let came_back = lines(&["--mcp-config", &config(SECRET)]).expect_err("refused");
    assert!(came_back.rule.to_string().starts_with(CAME_BACK));
    // Of a file nothing is known but its path.
    for file in ["/etc/servers.json", "servers.json"] {
        lines(&["--mcp-config", file]).expect("passes");
    }
    lines(&[]).expect("passes");
}

/// An owner's server may well name the model the session runs on.
#[test]
fn the_model_of_a_server_ends_no_start() {
    let model = "a-model-with-a-long-id";
    for server in [
        json!({"env": {"ANTHROPIC_MODEL": model}}),
        json!({"env": {"MODEL": model}}),
        json!({"args": ["--model", model]}),
    ] {
        let servers = json!({"mcpServers": {"x": server}}).to_string();
        assert_eq!(
            passed(&["--mcp-config", &servers, "--model", model]),
            list(&["--model", model])
        );
    }
}

#[test]
fn the_server_lists_of_one_start_are_made_ready_once() {
    let lists: Vec<String> = (0..60)
        .map(|i| format!("--mcp-config={}", config(&format!("made-up-value-{i:08}"))))
        .collect();
    let more: Vec<&str> = lists.iter().map(String::as_str).collect();
    let args = list(&[&LINES[..], &more, &["--model", "m"]].concat());
    let start = super::provider(&args, &own()).expect("passes");
    assert_eq!(start.input.builds(), 1);
}

#[test]
fn a_server_list_that_cannot_be_read_is_refused() {
    let deep = format!("{}1{}", "{\"a\":".repeat(33), "}".repeat(33));
    let too_long = format!("{{}}{}", " ".repeat((1 << 20) - 1));
    passed(&["--mcp-config", &too_long[..1 << 20]]);
    // What is no value of that option is not read as one.
    passed(&["--mcp-config", "{}", "--add-dir", "/w/{a"]);
    assert_eq!(
        refused(&["--mcp-config", "{}", "--mcp-config={}", "{"]),
        Rule::NoOption
    );
    for (text, rule) in [
        ("{", input::Rule::NotJson),
        (r#" {"a":1,"a":2}"#, input::Rule::SameKeyTwice),
        (&deep, input::Rule::TooDeep),
        ("\u{feff}{}", input::Rule::NotJson),
        ("[\"Authorization: x\"", input::Rule::NotJson),
        ("// a comment\n{}", input::Rule::NotJson),
        (&too_long, input::Rule::TooLarge),
    ] {
        let rule = Rule::Inside("--mcp-config", vec![], rule);
        assert_eq!(refused(&["--mcp-config", text]), rule);
        assert_eq!(refused(&[&format!("--mcp-config={text}")]), rule);
    }
}

#[test]
fn only_json_lines_start() {
    let try_these = |args: &[&str]| provider(&list(args), &own()).expect_err("refused").rule;
    for print in ["-p", "--print", "--print=1", "-pfoo"] {
        assert_eq!(refused(&[print]), Rule::PrintMode);
        assert_eq!(
            try_these(&[print, "--output-format", "json"]),
            Rule::PrintMode
        );
    }
    assert_eq!(try_these(&[]), Rule::NotJsonLines("--input-format"));
    assert_eq!(
        try_these(&["--output-format", "stream-json"]),
        Rule::NotJsonLines("--input-format")
    );
    assert_eq!(
        try_these(&["--input-format=stream-json"]),
        Rule::NotJsonLines("--output-format")
    );
    assert_eq!(
        try_these(&["--input-format", "text"]),
        Rule::WrongValue("--input-format")
    );
}

#[test]
fn an_option_not_on_the_list_is_refused() {
    for option in [
        "--plugin-dir",
        "--append-system-prompt",
        "--managed-settings",
        "--agents",
        "--debug-file",
        "--dangerously-skip-permissions",
        "--continue",
        "--system-prompt-file",
        "--permission-prompts",
    ] {
        let rule = unknown(option);
        assert_eq!(refused(&[option, SECRET]), rule);
        assert_eq!(refused(&[&format!("{option}={SECRET}")]), rule);
        assert!(rule_text(&rule).contains(&option[2..]), "{option}");
    }
    // Ours to name, though one has a capital and a dropped value is in the other.
    let plugin = config("plugin");
    assert_eq!(
        refused(&["--plugin-dir=x", "--mcp-config", &plugin]),
        unknown("--plugin-dir")
    );
    let reason = rule_text(&refused(&["--disallowedTools=Bash"]));
    assert_eq!(reason, "argument 0: unknown option `disallowedTools`");
    let withheld = unknown("--1");
    let token = format!("--{SECRET}");
    let long = format!("--{}", "a".repeat(41));
    for option in [
        token.as_str(),
        &long,
        "--Settings",
        "-",
        "--=",
        "--e\u{301}",
    ] {
        assert_eq!(refused(&[option]), withheld, "{option}");
        assert!(rule_text(&withheld).contains("withheld"));
    }
    // Names match whole, by their exact bytes.
    for option in ["--mode", "--models", "--set", "-model"] {
        assert_eq!(refused(&[option, "x"]), unknown(option));
    }
}

fn rule_text(rule: &Rule) -> String {
    Refusal {
        at: 0,
        rule: rule.clone(),
    }
    .to_string()
}

#[test]
fn what_is_no_option_is_refused() {
    for more in [
        &["a prompt"][..],
        &["--"],
        &["--verbose-not", "x"][1..],
        &["--model", "m", "n"],
        &[""],
    ] {
        assert_eq!(refused(more), Rule::NoOption, "{more:?}");
    }
}

#[test]
fn each_option_takes_its_own_values_and_no_other() {
    let long = "m".repeat(257);
    let far = format!("/{}", "d".repeat(4096));
    let bad_group = "0123456789ab-cdef-0123-4567-89abcdef";
    let not_hex = UUID.replace('a', "g");
    for (option, good, bad) in [
        ("--output-format", &[][..], &["json", "text", ""][..]),
        ("--thinking", &["adaptive"], &["disabled", ""]),
        ("--thinking-display", &["summarized"], &["full"]),
        ("--effort", &["low", "max"], &["most", "LOW"]),
        (
            "--model",
            &[
                "m",
                "a/b[1m]",
                "us.a-maker.a-model-v1:0",
                "arn:aws:bedrock:a-region:1:inference-profile/a_b",
                "a-model@20250929",
                &long[1..],
            ],
            &[
                "",
                long.as_str(),
                "a\nb",
                "a b",
                "é",
                "/etc/passwd",
                "../m",
                "[1m]",
                "http://x/y",
                "a?b",
                "a=b",
            ],
        ),
        (
            "--permission-prompt-tool",
            &["stdio"],
            &["mcp__engine__ask"],
        ),
        (
            "--tools",
            &["default", "Read", "Read,Glob,Grep"],
            &[
                "",
                "Bash",
                "read",
                "Read,",
                "Read, Glob",
                "Read,Bash",
                "Read,default",
                "Read(/etc/**)",
                "mcp__engine__ask",
            ],
        ),
        (
            "--setting-sources",
            &["", "user", "project,local"],
            &["user,", "managed", "user, local"],
        ),
        ("--permission-mode", &["plan", "auto"], &["root"]),
        (
            "--add-dir",
            &["/w", "/w w/é", &far[..4096]],
            &[
                "w",
                "",
                "../w",
                far.as_str(),
                "/w\nx",
                "/\t",
                "/\0",
                "/\u{7f}",
                "/a\u{1f}b",
            ],
        ),
        (
            "--session-id",
            &[UUID],
            &["", SECRET, bad_group, not_hex.as_str()],
        ),
        ("--resume", &[UUID], &["", "last"]),
        ("--resume-session-at", &[UUID], &["", "last", SECRET]),
    ] {
        for good in good {
            let attached = format!("{option}={good}");
            assert_eq!(passed(&[option, good]), list(&[option, good]));
            assert_eq!(passed(&[&attached]), list(&[&attached]));
        }
        for bad in bad {
            let attached = format!("{option}={bad}");
            // `--output-format` is already there once, so it is judged alone.
            let rule = |args: &[&str]| {
                provider(&list(args), &own())
                    .expect_err(&format!("{args:?}"))
                    .rule
            };
            assert_eq!(rule(&[&attached]), Rule::WrongValue(option), "{bad}");
            assert_eq!(rule(&[option, bad]), Rule::WrongValue(option), "{bad}");
        }
        if option != "--output-format" {
            assert_eq!(refused(&[option]), Rule::NoValue(option));
            // The next option is no value, whichever of the two the provider would take it for.
            assert_eq!(
                refused(&[option, "--mcp-config", "{}"]),
                Rule::NoValue(option)
            );
        }
    }
    assert_eq!(refused(&["--model=-m"]), Rule::WrongValue("--model"));
    for flag in [
        "--verbose",
        "--include-partial-messages",
        "--strict-mcp-config",
    ] {
        let args = list(&[&format!("{flag}={SECRET}")]);
        assert_eq!(
            provider(&args, &own()).expect_err("refused").rule,
            Rule::WrongValue(flag_name(flag))
        );
    }
}

/// The list's own copy of a name, which a refusal holds.
fn flag_name(name: &str) -> &'static str {
    OPTIONS
        .iter()
        .find(|(known, ..)| *known == name)
        .expect("on the list")
        .0
}

#[test]
fn an_option_comes_once_unless_the_engine_repeats_it() {
    for (first, second, name) in [
        ("--model=a", "--model=b", "--model"),
        ("--settings={}", "--settings={}", "--settings"),
        ("--effort=low", "--effort=low", "--effort"),
    ] {
        assert_eq!(refused(&[first, second]), Rule::Twice(name));
    }
    assert_eq!(refused(&["--verbose"]), Rule::Twice("--verbose"));
    let twice = [
        "--add-dir=/a",
        "--add-dir=/b",
        "--thinking-display=summarized",
        "--thinking-display=summarized",
    ];
    assert_eq!(passed(&twice), list(&twice));
}

#[test]
fn settings_hold_only_what_the_table_names_and_ours_go_over_them() {
    let all = r#"{"effortLevel":"low","fastMode":null,"ultracode":true,"precomputeCompactionEnabled":false,"showThinkingSummaries":true,"disableAllHooks":true}"#;
    assert_eq!(passed(&["--settings", all]), list(&["--settings", all]));
    assert_eq!(
        passed(&[&format!("--settings={all}")]),
        list(&["--settings", all])
    );
    assert_eq!(passed(&["--settings", "{}"]), list(&[]));

    let named = |field: &str| input::Rule::Unknown("field", Name::new(field, &Default::default()));
    for (text, path, rule) in [
        (
            json!({"env": {"KEY": SECRET}}).to_string(),
            vec!["env"],
            named("KEY"),
        ),
        (
            json!({"hooks": {"Stop": [{"command": SECRET}]}}).to_string(),
            vec![],
            named("hooks"),
        ),
        (
            json!({"apiKeyHelper": SECRET}).to_string(),
            vec![],
            named("apiKeyHelper"),
        ),
        (
            json!({"fastMode": SECRET}).to_string(),
            vec!["fastMode"],
            input::Rule::WrongValue,
        ),
        (
            "/home/someone/settings.json".to_owned(),
            vec![],
            input::Rule::NotJson,
        ),
        ("[]".to_owned(), vec![], input::Rule::WrongValue),
        (
            r#"{"fastMode":true,"fastMode":false}"#.to_owned(),
            vec![],
            input::Rule::SameKeyTwice,
        ),
        (
            format!("{{}}{}", " ".repeat(1 << 20)),
            vec![],
            input::Rule::TooLarge,
        ),
    ] {
        assert_eq!(
            refused(&["--settings", &text]),
            Rule::Inside("--settings", path, rule)
        );
    }

    let ours = Own {
        settings: object(json!({"disableAllHooks": false, "env": {"A": "1"}})),
        ..Own::default()
    };
    let out = provider(
        &list(&[&LINES[..], &["--settings", r#"{"disableAllHooks":true}"#]].concat()),
        &ours,
    )
    .expect("passes");
    assert_eq!(
        out[5..],
        list(&[
            "--settings",
            r#"{"disableAllHooks":false,"env":{"A":"1"}}"#,
            "--strict-mcp-config"
        ])
    );
    // Ours go in when the engine sends none.
    let out = provider(&list(&LINES), &ours).expect("passes");
    assert_eq!(
        out[5..],
        list(&[
            "--settings",
            r#"{"disableAllHooks":false,"env":{"A":"1"}}"#,
            "--strict-mcp-config"
        ])
    );
}

/// What the engine's code writes there, each in the form it writes it.
#[test]
fn the_settings_the_engine_writes_pass_in_closed_forms() {
    let sent = json!({"alwaysThinkingEnabled": false, "autoCompactWindow": 300_000,
        "skillOverrides": {"a-skill": "off", "a plugin:Revisão": "off"},
        "deniedMcpServers": [{"serverName": "notes"}],
        "env": {"ANTHROPIC_DEFAULT_OPUS_MODEL": "opus", "ANTHROPIC_DEFAULT_SONNET_MODEL": "sonnet",
            "ANTHROPIC_DEFAULT_HAIKU_MODEL": "haiku", "ANTHROPIC_DEFAULT_FABLE_MODEL": "fable",
            "ENABLE_TOOL_SEARCH": "true", "CLAUDE_CODE_AUTO_COMPACT_WINDOW": "300000"}});
    let mut expected = sent.clone();
    expected
        .as_object_mut()
        .expect("an object")
        .remove("deniedMcpServers");
    let out = passed(&["--settings", &sent.to_string()]);
    assert_eq!(out[0], "--settings");
    assert_eq!(
        serde_json::from_str::<Value>(&out[1]).expect("JSON"),
        expected
    );

    let many = |n: usize| -> Value {
        json!({"skillOverrides": (0..n).map(|i| (format!("s{i}"), json!("off"))).collect::<Map<_, _>>()})
    };
    let named = |n: usize| json!({"skillOverrides": {"s".repeat(n): "off"}});
    let alias = |text: &str| json!({"env": {"ANTHROPIC_DEFAULT_OPUS_MODEL": text}});
    let window = |n: u64| json!({"autoCompactWindow": n});
    let digits = |text: &str| json!({"env": {"CLAUDE_CODE_AUTO_COMPACT_WINDOW": text}});
    for good in [
        many(1024),
        named(128),
        window(100_000),
        window(1_000_000),
        digits("100000"),
        digits("1000000"),
    ] {
        passed(&["--settings", &good.to_string()]);
    }
    for bad in [
        many(1025),
        named(129),
        named(0),
        json!({"skillOverrides": {"a\nb": "off"}}),
        json!({"skillOverrides": {"a": "on"}}),
        json!({"skillOverrides": {"a": {"b": "off"}}}),
        json!({"skillOverrides": ["a"]}),
        alias(""),
        alias("sonnet"),
        alias("OPUS"),
        alias("http://x/"),
        alias("--debug"),
        window(99_999),
        window(1_000_001),
        json!({"autoCompactWindow": 150_000.5}),
        json!({"autoCompactWindow": "300000"}),
        json!({"alwaysThinkingEnabled": null}),
        digits("99999"),
        digits("1000001"),
        digits("0300000"),
        digits("+300000"),
        digits("300000 "),
        json!({"env": {"CLAUDE_CODE_AUTO_COMPACT_WINDOW": 300_000}}),
        json!({"env": {"ENABLE_TOOL_SEARCH": "auto"}}),
        json!({"env": {"ANTHROPIC_BASE_URL": "http://x"}}),
        json!({"env": {"PATH": "/x"}}),
        json!({"env": null}),
    ] {
        let rule = refused(&["--settings", &bad.to_string()]);
        assert!(
            matches!(rule, Rule::Inside("--settings", ..)),
            "{bad}: {rule:?}"
        );
    }
}

#[test]
fn each_of_our_servers_is_granted_by_a_plain_name() {
    let with = |names: &[&str]| Own {
        servers: names
            .iter()
            .map(|name| ((*name).to_owned(), json!({"url": "u"})))
            .collect(),
        ..Own::default()
    };
    let out = provider(&list(&LINES), &with(&["b", "a-1_x"])).expect("passes");
    assert_eq!(
        out.last().map(String::as_str),
        Some("--allowedTools=mcp__b__*,mcp__a-1_x__*")
    );
    let long = "a".repeat(65);
    for name in ["", "a,Bash", "a b", "*", "é", &long] {
        let refusal = provider(&list(&LINES), &with(&[name])).expect_err("refused");
        assert_eq!(
            refusal,
            Refusal {
                at: 5,
                rule: Rule::OwnServerName
            },
            "{name}"
        );
    }
}

#[test]
fn a_refusal_says_which_argument_and_no_value() {
    let refusal = |more: &[&str]| {
        provider(&list(&[&LINES[..], more].concat()), &own())
            .expect_err("refused")
            .to_string()
    };
    assert_eq!(
        refusal(&["--effort", "low", "--plugin-dir", SECRET]),
        "argument 7: unknown option `plugin-dir`"
    );
    assert_eq!(
        refusal(&["--settings", r#"{"fastMode":1}"#]),
        "argument 5: --settings, fastMode: not a value this place takes"
    );
    assert_eq!(
        refusal(&["--settings", r#"{"hooks":1}"#]),
        "argument 5: --settings: unknown field `hooks`"
    );
    assert_eq!(
        refusal(&[SECRET]),
        "argument 5 is neither an option nor an option's value"
    );
}

/// The whole list, by hand: what is added to it or taken from it is changed here too.
#[test]
fn the_list_of_options_is_this() {
    let list: Vec<String> = OPTIONS
        .iter()
        .map(|(name, takes, many)| {
            let takes = match takes {
                Takes::Nothing => "nothing".to_owned(),
                Takes::Word(words) => words.join("|"),
                Takes::Words(words) => format!("some of {}", words.join("|")),
                Takes::Tools => format!("default, or some of {}", super::READING.join("|")),
                Takes::Id => "a UUID".to_owned(),
                Takes::Model => "a model".to_owned(),
                Takes::Folder => "a folder".to_owned(),
                Takes::Settings => "settings".to_owned(),
                Takes::Ours => "ours".to_owned(),
                Takes::Replaced => "replaced".to_owned(),
            };
            format!("{name} {takes}{}", if *many { ", again" } else { "" })
        })
        .collect();
    assert_eq!(
        list,
        [
            "--output-format stream-json",
            "--input-format stream-json",
            "--verbose nothing",
            "--thinking adaptive",
            "--thinking-display summarized, again",
            "--effort low|medium|high|xhigh|max",
            "--model a model",
            "--permission-prompt-tool stdio",
            "--tools default, or some of Read|Glob|Grep",
            "--setting-sources some of user|project|local",
            "--permission-mode default|acceptEdits|plan|bypassPermissions|dontAsk|auto",
            "--allow-dangerously-skip-permissions nothing",
            "--include-partial-messages nothing",
            "--no-session-persistence nothing",
            "--add-dir a folder, again",
            "--session-id a UUID",
            "--resume a UUID",
            "--resume-session-at a UUID",
            "--settings settings",
            "--strict-mcp-config ours, again",
            "--mcp-config replaced, again",
            "--allowedTools replaced, again",
        ]
    );
}

#[test]
fn the_rule_names_no_engine() {
    let source = include_str!("../args.rs").to_lowercase();
    assert!(!source.contains(concat!("t", "3")));
}
