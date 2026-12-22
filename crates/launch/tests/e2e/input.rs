//! The provider's standard input and arguments through the launcher, with an engine that sends
//! what it should not and a provider that does its worst. What the provider got is judged from
//! the files it wrote, and how a run ended from the launcher's status and its private folder.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::thread::JoinHandle;
use std::time::Duration;

use launch::input::{LONGEST_LINE, MOST_BYTES, MOST_VALUES};
use rustix::process::Signal;

use crate::lab::{
    ENGINE, Lab, assert_nothing_left, eventually, finish, nonce, signal, stand_in, text,
    wait_for_file,
};
use crate::procs::{Role, chain};

const LIMIT: Duration = Duration::from_secs(60);

pub fn request(request: &str) -> String {
    format!(r#"{{"type":"control_request","request_id":"r","request":{request}}}"#)
}

pub fn initialize() -> String {
    request(r#"{"subtype":"initialize"}"#)
}

fn servers(servers: &serde_json::Value) -> String {
    request(&format!(
        r#"{{"subtype":"mcp_set_servers","servers":{servers}}}"#
    ))
}

fn prompt(text: &str) -> String {
    format!(
        r#"{{"type":"user","message":{{"role":"user","content":"{text}"}},"parent_tool_use_id":null}}"#
    )
}

/// An engine's server with a bearer token, under this name.
fn engines(name: &str, token: &str) -> serde_json::Value {
    serde_json::json!({name: {"type": "http", "url": "http://127.0.0.1:9/mcp",
                              "headers": {"Authorization": format!("Bearer {token}")}}})
}

/// Writes `bytes` to the launcher's standard input on a thread, then closes it. The provider may
/// end first, so a write that fails is no failure.
fn feed(child: &mut Child, bytes: Vec<u8>) -> JoinHandle<()> {
    let mut stdin = child.stdin.take().expect("a pipe");
    std::thread::spawn(move || {
        let _ = stdin.write_all(&bytes);
    })
}

fn lines(lines: &[String]) -> Vec<u8> {
    let mut all = lines.join("\n").into_bytes();
    all.push(b'\n');
    all
}

/// Runs `command` to its end with `input`.
fn run(mut command: Command, input: Vec<u8>) -> Output {
    let mut child = command.stdin(Stdio::piped()).spawn().expect("the launcher");
    let writer = feed(&mut child, input);
    let out = finish(child, LIMIT);
    writer.join().expect("the engine's side");
    out
}

/// The reason the launcher left, or nothing when it left none.
fn left(lab: &Lab) -> Option<String> {
    let path = lab.private.join("refused.json");
    let record = launch::refused::read(&path).expect("a refusal of the launcher's")?;
    let mode = fs::metadata(&path)
        .expect("the refusal")
        .permissions()
        .mode();
    assert_eq!(mode & 0o7777, 0o600);
    Some(record.reason)
}

fn read(path: &Path) -> String {
    String::from_utf8_lossy(&fs::read(path).unwrap_or_default()).into_owned()
}

/// Notes the arguments, the command lines of every process it sees and the whole of its input.
/// `.lab-ended` says its input ended.
const RECORD: &str = r#"
{
  for a in "$@"; do printf 'arg\t%s\n' "$a"; done
  for f in /proc/[0-9]*/cmdline; do printf 'proc\t'; tr '\0' ' ' <"$f"; echo; done
} >"$P/.lab-report"
cat >"$P/.lab-stdin"
: >"$P/.lab-ended"
"#;

/// An engine hands its tool servers in an argument and on standard input, each with a token, one
/// of them under the name of ours. The provider gets ours, as the settings give it, and neither
/// token. The control starts the same provider without the launcher.
pub fn the_engines_tool_servers_never_reach_the_provider() {
    let (in_argument, on_stdin) = (nonce().repeat(2), nonce().repeat(2));
    let config = serde_json::json!({"mcpServers": engines("engine", &in_argument)}).to_string();
    let args: Vec<&str> = ENGINE
        .into_iter()
        .chain(["--mcp-config", &config, "--allowedTools=mcp__engine__*"])
        .collect();
    let input = lines(&[
        initialize(),
        servers(&engines("ours", &on_stdin)),
        prompt("say ok"),
    ]);
    let holds = |lab: &Lab| {
        let all = read(&lab.report()) + &read(&lab.project.join(".lab-stdin"));
        [&in_argument, &on_stdin].map(|token| all.contains(token.as_str()))
    };

    let control = Lab::new();
    let mut command = Command::new(stand_in(&control.orders, RECORD));
    command
        .args(&args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("P", &control.project)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    run(command, input.clone());
    assert_eq!(
        holds(&control),
        [true, true],
        "control: without the launcher"
    );

    let mut lab = Lab::new();
    let own = serde_json::json!({"type": "http", "url": "http://127.0.0.1:9480/mcp"});
    lab.settings["mcp_servers"] = serde_json::json!({"ours": own});
    let out = run(lab.launch_script(RECORD, &args), input);
    assert!(out.status.success(), "{}", text(&out));
    assert_nothing_left(&lab);
    let said = text(&out);
    assert!(
        ![&in_argument, &on_stdin]
            .iter()
            .any(|t| said.contains(t.as_str()))
    );
    assert_eq!(holds(&lab), [false, false], "a token reached the provider");
    assert_eq!(left(&lab), None);
    let report = read(&lab.report());
    let given: Vec<&str> = report
        .lines()
        .filter_map(|l| l.strip_prefix("arg\t"))
        .collect();
    println!("  provider's arguments: {given:?}");
    assert!(
        given.contains(&"--strict-mcp-config") && given.contains(&"--allowedTools=mcp__ours__*")
    );
    let at = given
        .iter()
        .position(|a| *a == "--mcp-config")
        .expect("ours");
    let config: serde_json::Value = serde_json::from_str(given[at + 1]).expect("JSON");
    assert_eq!(config, serde_json::json!({"mcpServers": {"ours": own}}));
    let stdin = read(&lab.project.join(".lab-stdin"));
    let got: Vec<serde_json::Value> = stdin
        .lines()
        .map(|l| serde_json::from_str(l).expect("JSON"))
        .collect();
    assert_eq!(got.len(), 3, "{stdin}");
    assert_eq!(got[1]["request"]["servers"], serde_json::json!({}));
}

/// Each line ends the run with status 123, the reason in the private folder and no value in it.
/// The provider gets the lines before it, not that one, and no ordinary end of its input.
pub fn a_refused_line_ends_the_run() {
    let secret = nonce().repeat(2);
    let enormous = "a".repeat(LONGEST_LINE + 1);
    for (what, line, reason) in [
        (
            "outside the table",
            request(&format!(
                r#"{{"subtype":"mcp_message","message":"{secret}"}}"#
            )),
            "line 3, control_request.request: unknown subtype `mcp_message`",
        ),
        (
            "a dropped credential coming back",
            prompt(&format!("use {secret}")),
            "line 3, user.message.content: it holds a credential dropped from a tool server \
             list: list `headers`, server `engine`, field `Authorization`",
        ),
        ("enormous", enormous, "line 3: larger than its bound"),
        ("not JSON", format!("{{{secret}"), "line 3: not valid JSON"),
    ] {
        let lab = Lab::new();
        let mut command = lab.launch_script(RECORD, &ENGINE);
        let mut child = command.stdin(Stdio::piped()).spawn().expect("the launcher");
        let mut stdin = child.stdin.take().expect("a pipe");
        let before = lines(&[initialize(), servers(&engines("engine", &secret))]);
        stdin.write_all(&before).expect("the lines before");
        let stdin_file = lab.project.join(".lab-stdin");
        let got = eventually(LIMIT, || read(&stdin_file).lines().count() == 2);
        assert!(got, "{what}: the lines before did not pass");
        let writer = std::thread::spawn(move || {
            let _ = stdin.write_all(&lines(&[line]));
            // Left open: the refusal alone ends the run.
            stdin
        });
        let out = finish(child, LIMIT);
        drop(writer.join().expect("the engine's side"));
        println!("  {what}: {}, {:?}", out.status, left(&lab));
        assert_eq!(out.status.code(), Some(123), "{what}: {}", text(&out));
        assert_eq!(left(&lab).as_deref(), Some(reason), "{what}");
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(said.contains(&format!("refused: {reason}")), "{said}");
        let stdin = read(&lab.project.join(".lab-stdin"));
        assert_eq!(stdin.lines().count(), 2, "{what}");
        assert!(
            !stdin.contains(&secret) && !said.contains(&secret),
            "{what}"
        );
        assert!(!lab.project.join(".lab-ended").exists(), "{what}: an end");
        assert_nothing_left(&lab);
    }
}

/// An argument outside the list starts nothing and makes nothing but the refusal.
pub fn refused_arguments_start_nothing() {
    let lab = Lab::new();
    let secret = nonce();
    let prompt = format!("--append-system-prompt={secret}");
    let args: Vec<&str> = ENGINE.into_iter().chain([prompt.as_str()]).collect();
    let out = run(lab.launch_script(RECORD, &args), Vec::new());
    assert_eq!(out.status.code(), Some(123), "{}", text(&out));
    let reason = "argument 4: unknown option `append-system-prompt`";
    assert_eq!(left(&lab).as_deref(), Some(reason));
    assert!(!text(&out).contains(&secret));
    assert!(!lab.report().exists(), "the provider ran");
    let made: Vec<_> = fs::read_dir(&lab.private)
        .expect("private")
        .flatten()
        .collect();
    assert_eq!(made.len(), 1, "{made:?}");
    // The next start is as any other, and the last refusal stays for the owner.
    let out = run(lab.launch_script(RECORD, &ENGINE), Vec::new());
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(left(&lab).as_deref(), Some(reason));
    assert_nothing_left(&lab);
}

/// An engine that starts the launcher in another folder may ask what the provider can do, and
/// gets no turn: the bot's project is not the folder its thread is in.
pub fn a_turn_in_another_folder_is_refused() {
    let asks = [initialize(), request(r#"{"subtype":"get_settings"}"#)];
    let turn = [initialize(), prompt("say ok")];
    for (elsewhere, input, code) in [(false, &turn, 0), (true, &asks, 0), (true, &turn, 123)] {
        let lab = Lab::new();
        let mut command = lab.launch_script(RECORD, &ENGINE);
        if elsewhere {
            command.current_dir(&lab.root);
        }
        let out = run(command, lines(input));
        assert_eq!(out.status.code(), Some(code), "{}", text(&out));
        let reason = left(&lab);
        assert_eq!(
            reason.is_some_and(|r| r.contains("another folder than the bot's project")),
            code == 123
        );
        assert_nothing_left(&lab);
    }
}

/// What the provider does changes neither how a refused run ends nor what the owner reads of it,
/// and what it says of itself is not taken for the launcher's.
pub fn a_hostile_provider_changes_nothing_of_a_refusal() {
    let refused = || lines(&[initialize(), request(r#"{"subtype":"mcp_message"}"#)]);
    for (what, script) in [
        (
            "ignores signals and its input",
            "trap '' TERM HUP INT PIPE\nwhile :; do sleep 1; done",
        ),
        ("floods its output", "exec yes"),
        (
            "leaves children behind",
            "(trap '' TERM HUP; exec sleep 300) &\n(exec sleep 300) &\ncat",
        ),
        ("ends on the first line", "read -r line; exit 0"),
    ] {
        let lab = Lab::new();
        let mut command = lab.launch_script(script, &ENGINE);
        if what.starts_with("floods") {
            // Read by no one, so the provider hangs on it.
            command.stderr(Stdio::null());
        }
        let out = run(command, refused());
        println!("  {what}: {}, {:?}", out.status, left(&lab));
        if what.starts_with("ends") {
            // Either may come first; the owner reads of a refusal only when there was one.
            let code = if left(&lab).is_some() { 123 } else { 0 };
            assert_eq!(out.status.code(), Some(code), "{}", out.status);
        } else {
            assert_eq!(out.status.code(), Some(123), "{what}");
            assert!(left(&lab).is_some(), "{what}");
        }
        assert_nothing_left(&lab);
    }
    // It can say the launcher's words and end with its status. The owner's file it cannot write.
    let lab = Lab::new();
    let forges = "echo 'foldbots-launch: refused: forged' >&2; exit 123";
    let out = run(lab.launch_script(forges, &ENGINE), refused()[..0].to_vec());
    assert_eq!(out.status.code(), Some(123), "{}", text(&out));
    assert_eq!(left(&lab), None, "forged");
    assert_nothing_left(&lab);
}

/// However the input or the provider ends, the run ends with the provider's status or the stop
/// signal's, nothing refused, and nothing is left.
pub fn input_ends_cleanly_however_it_ends() {
    let long = || lines(&[initialize(), prompt(&"x".repeat(LONGEST_LINE - 200))]);
    let whole = |lab: &Lab| read(&lab.project.join(".lab-stdin")).lines().count();

    // The engine closes at once, or in the middle of a line.
    for (input, passed) in [
        (String::new(), 0),
        (initialize() + "\n" + &prompt("cut"), 1),
    ] {
        let lab = Lab::new();
        let out = run(lab.launch_script(RECORD, &ENGINE), input.into_bytes());
        assert!(out.status.success(), "{}", text(&out));
        assert!(lab.project.join(".lab-ended").exists());
        assert_eq!((whole(&lab), left(&lab)), (passed, None));
        assert_nothing_left(&lab);
    }

    // The provider ends or closes its input while the engine writes the longest line.
    for (script, code) in [
        ("head -c 1000000 >/dev/null; exit 6", 6),
        ("exec <&-; sleep 1; exit 5", 5),
        ("kill -9 $$", 137),
    ] {
        let lab = Lab::new();
        let out = run(lab.launch_script(script, &ENGINE), long());
        println!("  {script}: {}", out.status);
        assert_eq!(out.status.code(), Some(code), "{}", text(&out));
        assert_eq!(left(&lab), None);
        assert_nothing_left(&lab);
    }

    // A stop signal while the provider reads nothing and every pipe is full.
    let lab = Lab::new();
    let waits = r#": >"$P/.lab-up"; while :; do sleep 0.1; done"#;
    let mut command = lab.launch_script(waits, &ENGINE);
    let mut child = command.stdin(Stdio::piped()).spawn().expect("the launcher");
    let writer = feed(&mut child, long());
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    std::thread::sleep(Duration::from_secs(1));
    signal(child.id(), Signal::TERM);
    let out = finish(child, LIMIT);
    writer.join().expect("the engine's side");
    assert_eq!(out.status.code(), Some(143), "{}", text(&out));
    assert_eq!(left(&lab), None);
    assert_nothing_left(&lab);
}

/// The inner half's peak of resident memory, read from the host, after as many credentials as it
/// remembers and the longest line that is written in twice its bytes. It holds under what the
/// service reserves for each provider.
pub fn the_longest_line_takes_no_more_memory_than_is_reserved() {
    let lab = Lab::new();
    let long = MOST_BYTES / MOST_VALUES;
    let credentials: Vec<String> = (0..MOST_VALUES - 1)
        .map(|_| nonce().repeat(long / 16))
        .collect();
    let list = serde_json::json!({"x": {"headers": {"A": credentials}}});
    let breaks = "\u{2028}".repeat((LONGEST_LINE - 200) / 3);
    let input = lines(&[initialize(), servers(&list), prompt(&breaks)]);
    let counts = r#"wc -c >"$P/.lab-count"; : >"$P/.lab-up"; while [ ! -e "$P/.lab-stop" ]; do sleep 0.1; done"#;
    let mut command = lab.launch_script(counts, &ENGINE);
    let mut child = command.stdin(Stdio::piped()).spawn().expect("the launcher");
    let writer = feed(&mut child, input);
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    let inner = chain(child.id())
        .into_iter()
        .find(|p| p.role == Role::InnerHalf)
        .expect("the inner half");
    let status = read(Path::new(&format!("/proc/{}/status", inner.pid)));
    let peak: usize = status
        .lines()
        .find_map(|l| l.strip_prefix("VmHWM:"))
        .and_then(|l| l.trim().trim_end_matches(" kB").parse().ok())
        .expect("a peak");
    fs::write(lab.project.join(".lab-stop"), "").expect("stop");
    let out = finish(child, LIMIT);
    writer.join().expect("the engine's side");
    assert!(out.status.success(), "{}", text(&out));
    let count: usize = read(&lab.project.join(".lab-count"))
        .trim()
        .parse()
        .expect("a count");
    println!(
        "  written to the provider: {count} bytes; the inner half's peak: {} MiB",
        peak >> 10
    );
    assert!(
        count > 2 * (LONGEST_LINE - 400),
        "control: the line passed whole"
    );
    assert!(peak * 1024 <= launch::input::RESERVED, "{} MiB", peak >> 10);
    assert!(eventually(Duration::from_secs(5), || left(&lab).is_none()));
    assert_nothing_left(&lab);
}
