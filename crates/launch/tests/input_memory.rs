//! What a session holds while it judges the largest lines, read from the kernel: the peak of a
//! process's resident memory. Each case has a process of its own, so nothing an earlier one freed
//! hides what it takes.

use std::process::{Child, Command, Stdio};

use launch::input::{Filter, LONGEST_LINE, MOST_BYTES, MOST_VALUES, RESERVED};

const MIB: usize = 1 << 20;

/// The most memory a session takes, its longest line included. The filter's doc says it, and who
/// starts a session counts on it.
const CEILING: usize = RESERVED;

/// Set in a case's own process, to its place in [`CASES`].
const CASE: &str = "FOLDBOTS_INPUT_MEMORY_CASE";

/// The peak resident memory since the last [`reset`], and the resident memory now, in bytes.
fn peak_and_now() -> (usize, usize) {
    let status = std::fs::read_to_string("/proc/self/status").expect("this test needs /proc");
    let field = |name: &str| {
        let line = status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .expect(name);
        line.trim()
            .trim_end_matches(" kB")
            .parse::<usize>()
            .expect("a size")
            * 1024
    };
    (field("VmHWM:"), field("VmRSS:"))
}

/// Sets the peak to what is resident now.
fn reset() {
    std::fs::write("/proc/self/clear_refs", "5").expect("this test needs /proc/self/clear_refs");
}

/// Judges `lines` in one session. Returns whether all passed, and the most memory that took
/// besides them.
fn judge(lines: &[String]) -> (bool, usize) {
    reset();
    let (_, before) = peak_and_now();
    let mut filter = Filter::default();
    filter
        .line(br#"{"type":"control_request","request_id":"a","request":{"subtype":"initialize"}}"#)
        .expect("passes");
    let passed = lines.iter().all(|line| {
        filter
            .line(line.as_bytes())
            .is_ok_and(|out| out.len() <= 2 * LONGEST_LINE)
    });
    (passed, peak_and_now().0.saturating_sub(before))
}

fn prompt(content: &str) -> String {
    format!(
        r#"{{"type":"user","message":{{"role":"user","content":{content}}},"parent_tool_use_id":null}}"#
    )
}

/// A prompt of this text, as many times as the longest line holds.
fn long_prompt(text: &str) -> String {
    prompt(&format!("\"{}\"", text.repeat(ROOM / text.len())))
}

fn input(list: &str) -> String {
    format!(
        r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"c","response":{{"behavior":"allow","toolUseID":"t","updatedInput":{{"a":[{list}0]}}}}}}}}"#
    )
}

/// A server list whose credentials are these.
fn servers(values: &[String]) -> String {
    format!(
        r#"{{"type":"control_request","request_id":"a","request":{{"subtype":"mcp_set_servers","servers":{{"x":{{"headers":{{"A":["{}"]}}}}}}}}}}"#,
        values.join("\",\"")
    )
}

/// Credentials of every byte one is likely to have, so that no two are alike anywhere: 1,024 of
/// 256 bytes are as many as are remembered, and as many bytes.
fn credentials(values: usize, long: usize) -> Vec<String> {
    let bytes: Vec<u8> = (b'!'..=b'~')
        .filter(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"!#$%*+-./?^_|~".contains(b))
        .collect();
    let mut state = 7_u64;
    let mut next = || {
        // Xorshift: enough to have no pattern, and the same on every machine.
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        char::from(bytes[(state >> 32) as usize % bytes.len()])
    };
    (0..values)
        .map(|_| (0..long).map(|_| next()).collect())
        .collect()
}

/// Credentials that fill both bounds.
fn most() -> Vec<String> {
    credentials(MOST_VALUES, MOST_BYTES / MOST_VALUES)
}

/// The most that all that is remembered, and what finds it, may take.
const FOUND: usize = 23 * MIB;

const ROOM: usize = LONGEST_LINE - 200;

/// A name, the lines, whether they pass, and the most memory they may take besides themselves.
type Case = (&'static str, fn() -> Vec<String>, bool, usize);

const CASES: &[Case] = &[
    // Refused while counting: nothing is built, whatever the line would have taken.
    (
        "34 MiB of numbers",
        || vec![prompt(&format!("[{}0]", "0,".repeat(ROOM / 2)))],
        false,
        MIB,
    ),
    (
        "34 MiB of empty objects",
        || vec![prompt(&format!("[{}0]", "{},".repeat(ROOM / 3)))],
        false,
        MIB,
    ),
    (
        "34 MiB that are no `user` line",
        || vec![long_prompt("x").replace("user", "none")],
        false,
        MIB,
    ),
    // Under every bound: text as long as a line may be, held once read and once written.
    (
        "34 MiB of text",
        || vec![long_prompt("x")],
        true,
        2 * LONGEST_LINE + 4 * MIB,
    ),
    (
        "34 MiB of escapes",
        || vec![long_prompt("\\n")],
        true,
        2 * LONGEST_LINE,
    ),
    // The text that grows most, three bytes written in six: held once read and once written is
    // three times the line, and the allocator keeps some of what the written one outgrew.
    (
        "34 MiB of U+2028",
        || vec![long_prompt("\u{2028}")],
        true,
        4 * LONGEST_LINE,
    ),
    // Trees of small values, just under the bound.
    (
        "199,000 numbers",
        || vec![input(&"0,".repeat(199_000))],
        true,
        32 * MIB,
    ),
    (
        "99,000 objects",
        || vec![input(&r#"{"a":0},"#.repeat(99_000))],
        true,
        96 * MIB,
    ),
    // Refused at the bound, with nothing built that finds them.
    (
        "one byte more than is remembered",
        || {
            let mut all = most();
            all[0].push('x');
            vec![servers(&all)]
        },
        false,
        8 * MIB,
    ),
    (
        "one value more than is remembered",
        || vec![servers(&credentials(MOST_VALUES + 1, 16))],
        false,
        8 * MIB,
    ),
    // As many credentials and bytes of them as are remembered, and what finds them.
    (
        "all that is remembered",
        || vec![servers(&most())],
        true,
        FOUND,
    ),
    // As many of the length that fills both bounds today. When one bound alone is raised, the
    // other refuses one of these.
    (
        "as many values, of 256 bytes",
        || vec![servers(&credentials(MOST_VALUES, 256))],
        true,
        FOUND,
    ),
    (
        "as many bytes, in values of 256",
        || vec![servers(&credentials(MOST_BYTES / 256, 256))],
        true,
        FOUND,
    ),
    // What found the first ones is gone before what finds them all is built.
    (
        "all but one, and then one",
        || {
            let all = most();
            let (last, first) = all.split_last().expect("some");
            vec![servers(first), servers(std::slice::from_ref(last))]
        },
        true,
        FOUND,
    ),
    (
        "all but one, one, and 34 MiB of U+2028",
        || {
            let all = most();
            let (last, first) = all.split_last().expect("some");
            vec![
                servers(first),
                servers(std::slice::from_ref(last)),
                long_prompt("\u{2028}"),
            ]
        },
        true,
        CEILING - LONGEST_LINE,
    ),
];

#[test]
fn the_largest_lines_take_a_bounded_amount_of_memory() {
    if let Ok(case) = std::env::var(CASE) {
        let (name, lines, passes, most) = CASES[case.parse::<usize>().expect("a place")];
        let lines = lines();
        let (passed, held) = judge(&lines);
        let longest = lines.iter().map(String::len).max().unwrap_or(0);
        println!(
            "{name}: {} KiB held besides a line of {} KiB",
            held / 1024,
            longest / 1024
        );
        assert_eq!(passed, passes, "{name}");
        assert!(
            held <= most,
            "{name}: {} MiB, over {} MiB",
            held / MIB,
            most / MIB
        );
        return;
    }
    let start = |case: usize| -> Child {
        Command::new(std::env::current_exe().expect("this test's own path"))
            .args(["--exact", "--nocapture"])
            .arg("the_largest_lines_take_a_bounded_amount_of_memory")
            .env(CASE, case.to_string())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("this test starts itself")
    };
    let mut failed = Vec::new();
    // A few at a time: each takes some hundred MiB.
    for some in (0..CASES.len()).collect::<Vec<_>>().chunks(4) {
        let started: Vec<Child> = some.iter().map(|case| start(*case)).collect();
        for (case, child) in some.iter().zip(started) {
            let out = child.wait_with_output().expect("it ends");
            let text = String::from_utf8_lossy(&out.stdout);
            let name = CASES[*case].0;
            match text.lines().find(|line| line.starts_with(name)) {
                Some(line) => println!("{line}"),
                None => failed.push(format!("{name}: it said nothing")),
            }
            if !out.status.success() {
                failed.push(String::from_utf8_lossy(&out.stderr).into_owned());
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
