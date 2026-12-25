#![allow(clippy::unwrap_used)]

use super::*;
use std::time::Duration;

/// A connection on which `asked` was sent, being answered, with the way its questions go.
fn conversation(
    asked: &[u8],
) -> (
    UnixStream,
    mpsc::Sender<Asked>,
    mpsc::Receiver<Asked>,
    UnixStream,
) {
    let (here, there) = UnixStream::pair().unwrap();
    assert_eq!(here.try_write(asked).unwrap(), asked.len());
    let (ask, queue) = mpsc::channel(1);
    (here, ask, queue, there)
}

async fn answer_on(here: &mut UnixStream) -> Answer {
    let mut read = BufReader::new(here);
    let line = line(&mut read).await.expect("an answer");
    serde_json::from_slice(&line).unwrap()
}

const LIST: &[u8] = b"{\"ask\":\"list\"}\n";

// The clock of these two stands still but for what they wait for.

/// Whether the node does not come to a question, or its queue has no place for it, the caller hears
/// so in the time it was promised.
#[tokio::test(start_paused = true)]
async fn a_question_the_node_does_not_come_to_is_answered_in_time() {
    for full in [false, true] {
        let (mut here, ask, _queue, there) = conversation(LIST);
        if full {
            let (reply, _) = oneshot::channel();
            let (question, limit) = (Question::List, Limit::start());
            let first = Asked {
                question,
                limit,
                reply,
            };
            ask.try_send(first).ok().unwrap();
        }
        let talk = tokio::spawn(converse(there, ask));
        let promised = node_protocol::ANSWER_WITHIN + Duration::from_secs(1);
        let answer = tokio::time::timeout(promised, answer_on(&mut here)).await;
        let answer = answer.unwrap_or_else(|_| panic!("full {full}: no answer in time"));
        assert_eq!(answer, no(node_protocol::No::TooLong));
        talk.abort();
    }
}

/// Who asks and does not read its answer loses its connection, and with it its place among the
/// callers.
#[tokio::test(start_paused = true)]
async fn a_caller_that_does_not_read_is_let_go() {
    let (_here, ask, mut queue, there) = conversation(LIST);
    let begun = tokio::time::Instant::now();
    let talk = tokio::spawn(converse(there, ask));
    let bot = Standing {
        bot: "x".repeat(1024),
        recorded: None,
        stands: None,
    };
    // More than a socket holds.
    let bots = vec![bot; ANSWER_MAX / 1024 / 2];
    queue.recv().await.unwrap().answer(Answer::Bots { bots });
    talk.await.unwrap();
    let took = begun.elapsed();
    assert!(took >= READ_WITHIN && took < READ_WITHIN * 2, "{took:?}");
}

/// The door itself, and not only [`of`], turns away who is not its owner.
#[tokio::test]
async fn the_door_hears_its_owner_alone() {
    let dir = tempfile::tempdir().unwrap();
    let me = rustix::process::geteuid().as_raw();
    for (owner, heard) in [(me, true), (me + 1, false)] {
        let at = dir.path().join(owner.to_string());
        let (ask, mut queue) = mpsc::channel(1);
        let accepting = tokio::spawn(accept(owner, UnixListener::bind(&at).unwrap(), ask));
        let mut caller = UnixStream::connect(&at).await.unwrap();
        let _ = caller.write_all(LIST).await;
        tokio::select! {
            asked = queue.recv() => assert!(heard && asked.is_some()),
            ended = tokio::io::AsyncReadExt::read_u8(&mut caller) => assert!(!heard && ended.is_err()),
        }
        accepting.abort();
    }
}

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

/// A list that is not made for want of the look for links says so on the terminal, late or failed.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_without_the_look_for_links_is_told() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(
        dir.path(),
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .unwrap();
    let home = dir.path().canonicalize().unwrap();
    let door = Door::open(&home).unwrap();
    for (late, what) in [
        (true, "still looks for where"),
        (false, "the disk is broken"),
    ] {
        let links = Links::of(&home, crate::folders::Looks::default());
        if !late {
            links.found(
                Instant::now(),
                Duration::ZERO,
                Err("the disk is broken".into()),
            );
        }
        let plan = Plan {
            home: home.clone(),
            never: Vec::new(),
            taken: Vec::new(),
        };
        let listing = Listing {
            plan,
            links,
            path: None,
            after: None,
        };
        let (reply, answer) = oneshot::channel();
        let now = Instant::now();
        let work = if late {
            now
        } else {
            now + Duration::from_secs(60)
        };
        let limit = Limit {
            work,
            end: now + Duration::from_secs(60),
        };
        let (told, hear) = std::sync::mpsc::channel();
        let asked = Asked {
            question: Question::List,
            limit,
            reply,
        };
        door.list(asked, listing, move |line| {
            told.send(line.to_owned()).unwrap()
        });
        let said = hear.recv_timeout(Duration::from_secs(60)).unwrap();
        assert!(
            said.starts_with("the folders of the home, for the app: "),
            "{said}"
        );
        assert!(said.contains(what), "{said}");
        let why = match late {
            true => node_protocol::No::TooLong,
            false => node_protocol::No::Folder {
                problem: node_protocol::FolderProblem::CannotWork,
                bot: None,
            },
        };
        assert_eq!(answer.await.unwrap(), no(why));
    }
}
