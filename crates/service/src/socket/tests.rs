#![allow(clippy::unwrap_used)]

use super::*;

/// This process has one user: another's connection is this one, judged for another owner.
#[tokio::test]
async fn a_caller_of_another_user_is_not_heard() {
    let (here, _there) = UnixStream::pair().unwrap();
    let me = rustix::process::geteuid().as_raw();
    assert!(of(me, &here));
    for other in [me + 1, 0, u32::MAX] {
        assert!(other == me || !of(other, &here), "{other}");
    }
}

#[tokio::test]
async fn two_questions_in_one_piece_are_two_lines() {
    let mut read = BufReader::new(&b"one\ntwo\nthree"[..]);
    assert_eq!(line(&mut read).await.unwrap(), b"one");
    assert_eq!(line(&mut read).await.unwrap(), b"two");
    assert_eq!(line(&mut read).await, None, "a line with no end");
}

#[tokio::test]
async fn a_line_of_the_most_bytes_is_read_and_one_more_is_not() {
    for (length, read) in [(QUESTION_MAX - 1, true), (QUESTION_MAX, false)] {
        let mut text = vec![b'x'; length];
        text.push(b'\n');
        let mut from = BufReader::new(&text[..]);
        assert_eq!(line(&mut from).await.is_some(), read, "{length}");
    }
}

#[test]
fn an_answer_over_the_most_bytes_is_a_refusal() {
    let bot = Standing {
        bot: "x".repeat(1024),
        recorded: None,
        stands: None,
    };
    let bots = vec![bot; ANSWER_MAX / 1024];
    let line = encoded(&Answer::Bots { bots });
    assert!(line.len() <= ANSWER_MAX && line.ends_with(b"\n"));
    assert!(matches!(
        serde_json::from_slice(&line),
        Ok(Answer::No { .. })
    ));
}
