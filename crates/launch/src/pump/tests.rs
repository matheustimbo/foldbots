#![allow(clippy::unwrap_used)]

use std::io::{self, BufRead, BufReader, PipeReader, PipeWriter, Read, Write, pipe};
use std::time::{Duration, Instant};

use super::{CHUNK, Pump, Refused};
use crate::input::{Filter, LONGEST_LINE};

const OPENS: &str =
    r#"{"type":"control_request","request_id":"1","request":{"subtype":"initialize"}}"#;
const SERVERS: &str = r#"{"type":"control_request","request_id":"2","request":{"subtype":"mcp_set_servers","servers":{"x":{"url":"http://h/"}}}}"#;
const UNKNOWN: &str =
    r#"{"type":"control_request","request_id":"3","request":{"subtype":"mcp_message"}}"#;

fn start(input: impl Read + Send + 'static) -> (Pump<PipeWriter>, PipeReader) {
    let (provider, out) = pipe().unwrap();
    let pump = Pump::start(move || input, out, Filter::default()).unwrap();
    (pump, provider)
}

/// The refusal, waited for as the inner half waits.
fn refusal(pump: &mut Pump<PipeWriter>) -> Refused<PipeWriter> {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if let Some(refused) = pump.refused(Duration::from_millis(20)) {
            return refused;
        }
    }
    panic!("nothing was refused");
}

fn text(lines: &[&str]) -> Vec<u8> {
    lines
        .iter()
        .flat_map(|l| [l, "\n"])
        .collect::<String>()
        .into_bytes()
}

/// Gives at most so many bytes at a time.
struct Pieces(io::Cursor<Vec<u8>>, usize);

impl Read for Pieces {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let most = into.len().min(self.1);
        self.0.read(&mut into[..most])
    }
}

#[test]
fn each_line_passes_written_again_however_it_arrives() {
    let input = text(&[OPENS, SERVERS]);
    for size in [1, 7, input.len() - 1, input.len(), CHUNK] {
        let (mut pump, mut provider) = start(Pieces(io::Cursor::new(input.clone()), size));
        let mut got = String::new();
        // It ends: the input's end closes the provider's.
        provider.read_to_string(&mut got).unwrap();
        let lines: Vec<serde_json::Value> = got
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2, "{size}: {got}");
        assert_eq!(
            lines[0],
            serde_json::from_str::<serde_json::Value>(OPENS).unwrap()
        );
        assert_eq!(lines[1]["request"]["servers"], serde_json::json!({}));
        assert!(pump.refused(Duration::from_millis(50)).is_none());
        // And stays so once its end was seen.
        assert!(pump.refused(Duration::ZERO).is_none());
    }
}

/// Reads as `R` does, each read cut by a signal once first.
struct Cut<R>(R, bool);

impl<R: Read> Read for Cut<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.1 = !self.1;
        match self.1 {
            true => Err(io::ErrorKind::Interrupted.into()),
            false => self.0.read(into),
        }
    }
}

/// A signal that cuts a read loses no line and ends no run.
#[test]
fn a_read_cut_by_a_signal_goes_on() {
    let input = Pieces(io::Cursor::new(text(&[OPENS, SERVERS])), 7);
    let (mut pump, mut provider) = start(Cut(input, false));
    // Before the provider reads: a refusal would keep its pipe open. The input's end answers too.
    assert!(pump.refused(Duration::from_secs(30)).is_none());
    let mut got = String::new();
    provider.read_to_string(&mut got).unwrap();
    assert_eq!(got.lines().count(), 2, "{got}");
}

#[test]
fn a_last_line_that_is_not_ended_does_not_pass() {
    let mut input = text(&[OPENS]);
    input.extend_from_slice(SERVERS.as_bytes());
    let (mut pump, mut provider) = start(io::Cursor::new(input));
    let mut got = String::new();
    provider.read_to_string(&mut got).unwrap();
    assert_eq!(got.lines().count(), 1, "{got}");
    assert!(pump.refused(Duration::from_millis(50)).is_none());
}

#[test]
fn after_a_refused_line_nothing_passes_and_the_pipe_stays_open() {
    let (mut pump, provider) = start(io::Cursor::new(text(&[OPENS, UNKNOWN, SERVERS])));
    let refused = refusal(&mut pump);
    assert_eq!(
        refused.reason,
        "line 2, control_request.request: unknown subtype `mcp_message`"
    );
    let (says, hears) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut provider = BufReader::new(provider);
        let mut line = String::new();
        provider.read_line(&mut line).unwrap();
        says.send(line).unwrap();
        let mut more = String::new();
        provider.read_to_string(&mut more).unwrap();
        says.send(more).unwrap();
    });
    let wait = Duration::from_millis(300);
    assert!(
        hears
            .recv_timeout(Duration::from_secs(20))
            .unwrap()
            .contains("initialize")
    );
    assert!(hears.recv_timeout(wait).is_err(), "the provider saw an end");
    drop(refused);
    assert_eq!(hears.recv_timeout(Duration::from_secs(20)).unwrap(), "");
    reader.join().unwrap();
}

/// A line with no end, counted.
struct Endless(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl Read for Endless {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        into.fill(b'a');
        self.0
            .fetch_add(into.len(), std::sync::atomic::Ordering::SeqCst);
        Ok(into.len())
    }
}

/// A session holds a turn's longest line at most, and a start that runs no turn 1 MiB.
#[test]
fn a_line_with_no_end_is_refused_past_the_longest() {
    for (elsewhere, longest) in [(false, LONGEST_LINE), (true, 1 << 20)] {
        let read = std::sync::Arc::default();
        let (_provider, out) = pipe().unwrap();
        let input = Endless(std::sync::Arc::clone(&read));
        let filter = Filter::default().elsewhere(elsewhere);
        let mut pump = Pump::start(move || input, out, filter).unwrap();
        let refused = refusal(&mut pump);
        assert_eq!(refused.reason, "line 1: larger than its bound");
        let read = read.load(std::sync::atomic::Ordering::SeqCst);
        assert!(
            (longest + 1..=longest + CHUNK).contains(&read),
            "elsewhere {elsewhere}: {read}"
        );
    }
}

struct Fails;

impl Read for Fails {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("a text of the system's"))
    }
}

struct Panics;

impl Read for Panics {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        std::panic::resume_unwind(Box::new("on purpose"));
    }
}

#[test]
fn an_input_that_cannot_be_read_or_a_thread_that_fails_is_a_refusal() {
    let (mut pump, _provider) = start(Fails);
    assert_eq!(
        refusal(&mut pump).reason,
        "the standard input cannot be read: other error"
    );
    let (mut pump, _provider) = start(Panics);
    assert_eq!(
        refusal(&mut pump).reason,
        "the filter of the standard input failed"
    );
}

#[test]
fn a_provider_that_does_not_read_holds_the_input_and_one_that_ends_releases_it() {
    let (engine, mut lines) = pipe().unwrap();
    let (mut pump, provider) = start(engine);
    lines.write_all(&text(&[OPENS])).unwrap();
    let writer = std::thread::spawn(move || {
        let line = text(&[SERVERS]);
        let mut written = 0u32;
        // Until the pump is gone, which closes its end of this pipe.
        while lines.write_all(&line).is_ok() {
            written += 1;
        }
        written
    });
    // Both pipes are full, and nothing is refused.
    assert!(pump.refused(Duration::from_millis(500)).is_none());
    assert!(!writer.is_finished());
    drop(provider);
    let written = writer.join().unwrap();
    // What two pipes of 64 KiB and one read hold, and no more: there is no queue.
    assert!(written as usize * SERVERS.len() < 5 * CHUNK, "{written}");
    assert!(pump.refused(Duration::from_millis(50)).is_none());
}
