//! The engine's arguments in, the provider's out. Every credential is made up.

use serde_json::{Map, Value, json};

use super::{OPTIONS, Own, Refusal, Rule, provider};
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

fn own() -> Own {
    Own {
        servers: object(json!({"own": {"type": "http", "url": "http://127.0.0.1:1/mcp"}})),
        settings: object(json!({"ours": true})),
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

#[test]
fn the_version_alone_passes_as_it_came() {
    let version = list(&["--version"]);
    assert_eq!(provider(&version, &own()), Ok(version.clone()));
    for more in [&["--version"][..], &["--version", "--version"]] {
        assert_eq!(refused(more), Rule::Unknown(Name::of_option("--version")));
    }
}

/// The argument lists of the recorded sessions, their redacted values made up.
#[test]
fn the_engines_own_starts_pass_with_our_servers_and_settings() {
    let ours = [
        "--strict-mcp-config",
        r#"--mcp-config={"mcpServers":{"own":{"type":"http","url":"http://127.0.0.1:1/mcp"}}}"#,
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
        &[&attached, &config, "--mcp-config", &config],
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
fn only_json_lines_start() {
    let try_these = |args: &[&str]| provider(&list(args), &own()).expect_err("refused").rule;
    for print in ["-p", "--print"] {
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
        let rule = Rule::Unknown(Name::of_option(option));
        assert_eq!(refused(&[option, SECRET]), rule);
        assert_eq!(refused(&[&format!("{option}={SECRET}")]), rule);
        assert!(rule_text(&rule).contains(&option[2..]), "{option}");
    }
    let withheld = Rule::Unknown(Name::of_option("--1"));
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
        assert_eq!(
            refused(&[option, "x"]),
            Rule::Unknown(Name::of_option(option))
        );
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
        ("--model", &["m", "a/b[1m]"], &["", long.as_str()]),
        (
            "--permission-prompt-tool",
            &["stdio"],
            &["mcp__engine__ask"],
        ),
        ("--tools", &["default"], &["", "Bash"]),
        (
            "--setting-sources",
            &["user", "project,local"],
            &["", "user,", "managed", "user, local"],
        ),
        ("--permission-mode", &["plan", "auto"], &["root"]),
        ("--add-dir", &["/w"], &["w", "", "../w", far.as_str()]),
        (
            "--session-id",
            &[UUID],
            &["", SECRET, bad_group, not_hex.as_str()],
        ),
        ("--resume", &[UUID], &["", "last"]),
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
            vec![],
            named("env"),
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
        assert_eq!(refused(&["--settings", &text]), Rule::Settings(path, rule));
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
        refusal(&["--settings", r#"{"env":1}"#]),
        "argument 5: --settings: unknown field `env`"
    );
    assert_eq!(
        refusal(&[SECRET]),
        "argument 5 is neither an option nor an option's value"
    );
}

#[test]
fn the_rule_names_no_engine() {
    let source = include_str!("../args.rs").to_lowercase();
    assert!(!source.contains(concat!("t", "3")));
}
