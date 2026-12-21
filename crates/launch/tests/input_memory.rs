//! What the input filter holds while it judges the largest lines, read from the kernel: the
//! peak of this process's resident memory. Alone in its file, so no other test shares the process.

use launch::input::{Filter, LONGEST_LINE};

const MIB: usize = 1 << 20;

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

/// Judges `line` in an open session. Returns whether it passed, and the most memory that took
/// besides the line.
fn judge(line: &str) -> (bool, usize) {
    let mut filter = Filter::default();
    filter
        .line(br#"{"type":"control_request","request_id":"a","request":{"subtype":"initialize"}}"#)
        .expect("passes");
    reset();
    let (_, before) = peak_and_now();
    let out = filter.line(line.as_bytes());
    let (peak, _) = peak_and_now();
    let passed = out.is_ok_and(|out| {
        assert!(out.len() <= 2 * LONGEST_LINE);
        true
    });
    (passed, peak.saturating_sub(before))
}

fn prompt(content: &str) -> String {
    format!(
        r#"{{"type":"user","message":{{"role":"user","content":{content}}},"parent_tool_use_id":null}}"#
    )
}

fn input(list: &str) -> String {
    format!(
        r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"c","response":{{"behavior":"allow","toolUseID":"t","updatedInput":{{"a":[{list}0]}}}}}}}}"#
    )
}

#[test]
fn the_largest_lines_take_a_bounded_amount_of_memory() {
    let room = LONGEST_LINE - 200;
    let cases = [
        // Refused while counting: nothing is built, whatever the line would have taken.
        (
            "34 MiB of numbers",
            prompt(&format!("[{}0]", "0,".repeat(room / 2))),
            false,
            MIB,
        ),
        (
            "34 MiB of empty objects",
            prompt(&format!("[{}0]", "{},".repeat(room / 3))),
            false,
            MIB,
        ),
        (
            "33 MiB that are no `user` line",
            prompt(&format!("\"{}\"", "x".repeat(room))).replace("user", "none"),
            false,
            MIB,
        ),
        // Under every bound: text as long as a line may be, held once read and once written.
        (
            "34 MiB of text",
            prompt(&format!("\"{}\"", "x".repeat(room))),
            true,
            2 * LONGEST_LINE + 4 * MIB,
        ),
        (
            "34 MiB of escapes",
            prompt(&format!("\"{}\"", "\\n".repeat(room / 2))),
            true,
            2 * LONGEST_LINE,
        ),
        // The text that grows most, three bytes written in six: held once read and once written
        // is three times the line, and the allocator keeps some of what the written one outgrew.
        (
            "34 MiB of U+2028",
            prompt(&format!("\"{}\"", "\u{2028}".repeat(room / 3))),
            true,
            4 * LONGEST_LINE,
        ),
        // Trees of small values, just under the bound. After the texts: what these free stays with
        // the process, and a text put there would not show.
        (
            "199,000 numbers",
            input(&"0,".repeat(199_000)),
            true,
            32 * MIB,
        ),
        (
            "99,000 objects",
            input(&r#"{"a":0},"#.repeat(99_000)),
            true,
            96 * MIB,
        ),
        // Near the most bytes of credentials that are remembered, and what finds them.
        (
            "1,000 KiB of a credential",
            format!(
                r#"{{"type":"control_request","request_id":"a","request":{{"subtype":"mcp_set_servers","servers":{{"x":{{"env":{{"A":"{}"}}}}}}}}}}"#,
                "xy".repeat(500 << 10)
            ),
            true,
            64 * MIB,
        ),
    ];
    for (name, line, passes, most) in cases {
        let (passed, held) = judge(&line);
        println!(
            "{name}: a line of {} KiB, {} KiB held besides",
            line.len() / 1024,
            held / 1024
        );
        assert_eq!(passed, passes, "{name}");
        assert!(
            held <= most,
            "{name}: {} MiB, over {} MiB",
            held / MIB,
            most / MIB
        );
    }
}
