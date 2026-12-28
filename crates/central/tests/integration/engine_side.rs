//! What the engine reports, honest and hostile. No client here ever receives a frame the
//! contract's decoder refuses: `support/client.rs` decodes each one, and fails the test if so.

use crate::support;

use central::engine::*;
use central::{Limits, Timing};
use client_contract::bounds::*;
use client_contract::*;
use std::time::Duration;
use support::client::*;
use support::*;

fn failed(message: &str) -> Report {
    Report::Failed {
        message: key(message),
    }
}

fn finished(message: &str) -> Report {
    Report::Finished {
        message: key(message),
    }
}

/// The state and reason the newest message ended with, as a page says and as the event said.
async fn how_it_ended(client: &mut Client) -> (MessageState, Option<FailureReason>) {
    let message = last_message(client).await;
    let told = client.frames.iter().rev().find_map(|f| match f {
        ServiceFrame::Event(e) => match &e.event {
            Event::MessageFailed(f) if f.message_id == message.message_id => Some(f.reason.clone()),
            _ => None,
        },
        ServiceFrame::Reply(_) => None,
    });
    if let Some(told) = told {
        assert_eq!(told, message.failure);
    }
    (message.state, message.failure)
}

fn failed_as(reason: FailureReason) -> (MessageState, Option<FailureReason>) {
    (MessageState::Failed, Some(reason))
}

async fn last_message(client: &mut Client) -> Message {
    let page = client.page("ch_bento", None).await;
    page.messages.last().expect("a message").clone()
}

// ---------- writing ----------

#[tokio::test]
async fn a_reply_streams_in_and_the_home_screen_hears_of_it_when_it_ends() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    world.wrote("a", 0, "Olá, ").await;
    world.wrote("a", 5, "mundo 🌍").await;
    let before = client.state().await;
    let last = before.channels[0].last_message.clone().expect("a preview");
    assert_eq!(last.message_id.0, "m_1", "a message being written shows");
    assert_eq!(before.channels[0].unread, 0);
    world.finished("a").await;
    let after = client.state().await;
    let last = after.channels[0].last_message.clone().expect("a preview");
    assert_eq!(last.text.as_str(), "Olá, mundo 🌍");
    assert_eq!(after.channels[0].unread, 1);
    let kinds: Vec<String> = client
        .frames
        .iter()
        .filter_map(|f| match f {
            ServiceFrame::Event(e) => {
                let event = serde_json::to_value(&e.event).expect("json");
                Some(event["type"].as_str().expect("a type").to_owned())
            }
            ServiceFrame::Reply(_) => None,
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "messageCreated",
            "messageAppended",
            "messageFinished",
            "channelPreviewChanged",
            "unreadChanged"
        ]
    );
}

#[tokio::test]
async fn a_repeated_report_changes_nothing_and_a_gap_is_refused() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    world.wrote("a", 0, "Running").await;
    world.wrote("a", 7, " the tests").await;
    let position = client.state().await.position;
    // Whole, in part, and empty: all held already.
    for (offset, piece) in [(0, "Running"), (7, " the"), (3, "ning the"), (17, "")] {
        world.wrote("a", offset, piece).await;
    }
    assert_eq!(client.state().await.position, position);
    let gap = world.report(piece_of("a", 18, "x")).await;
    assert_eq!(gap, Err(Refused::Gap { have: 17 }));
    // A piece half held adds the other half.
    world.wrote("a", 12, "tests on ARM").await;
    world.finished("a").await;
    for late in [finished("a"), failed("a"), piece_of("a", 24, "!")] {
        assert_eq!(world.report(late).await, Err(Refused::Ended));
    }
    let message = last_message(&mut client).await;
    assert_eq!(message.text.as_str(), "Running the tests on ARM");
    assert_eq!(message.state, MessageState::Complete);
}

#[tokio::test]
async fn a_text_longer_than_a_message_goes_on_in_the_next_one() {
    let limits = Limits {
        message_parts: 3,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    let mut client = world.client("web").await;
    let text: String = (0..2 * MESSAGE_TEXT_MAX + 5)
        .map(|n| char::from(b'a' + (n % 23) as u8))
        .collect();
    let (one, two) = text.split_at(MESSAGE_TEXT_MAX - 3);
    world.wrote("a", 0, one).await;
    world.wrote("a", one.len() as u64, two).await;
    // A piece sent again across the cut changes nothing.
    world.wrote("a", one.len() as u64, two).await;
    world.finished("a").await;
    let page = client.page("ch_bento", None).await;
    let parts = &page.messages[1..];
    assert_eq!(parts.len(), 3);
    assert!(parts.iter().all(|m| m.state == MessageState::Complete));
    let joined: String = parts.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(joined, text);

    // One part more than the service takes: the message fails.
    let too_long = "x".repeat(3 * MESSAGE_TEXT_MAX + 1);
    let refused = world.report(piece_of("b", 0, too_long.as_str())).await;
    assert_eq!(refused, Err(Refused::Unshowable));
    let ended = how_it_ended(&mut client).await;
    assert_eq!(ended, failed_as(FailureReason::TooLong));
    let late = world.report(finished("b")).await;
    assert_eq!(late, Err(Refused::Ended));
}

#[tokio::test]
async fn a_restart_ends_what_was_being_written_and_pauses_the_bot() {
    let mut world = World::new().await;
    let working = Report::Activity(BotActivity::Writing);
    world.report(working).await.expect("taken");
    world.wrote("a", 0, "Half a").await;
    world.wrote("b", 0, "whole").await;
    world.finished("b").await;
    world.stop().await;
    world.start().await;
    let mut client = world.client("web").await;
    let page = client.page("ch_bento", None).await;
    let states: Vec<_> = page.messages.iter().map(|m| m.state.clone()).collect();
    use MessageState::{Complete, Failed};
    assert_eq!(states, [Complete, Failed, Complete]);
    let reasons: Vec<_> = page.messages.iter().map(|m| m.failure.clone()).collect();
    let restarted = Some(FailureReason::ServiceRestarted);
    assert_eq!(reasons, [None, restarted, None]);
    assert_eq!(page.messages[1].text.as_str(), "Half a");
    let state = client.state().await;
    assert_eq!(state.bots[0].activity, BotActivity::Paused);
    assert_eq!(state.bots[1].activity, BotActivity::Idle);
    let late = world.report(piece_of("a", 6, " message")).await;
    assert_eq!(late, Err(Refused::Ended));
}

#[tokio::test]
async fn a_bot_that_goes_silent_in_a_message_fails_it() {
    let timing = Timing {
        tick: Duration::from_millis(5),
        ..Timing::default()
    };
    let world = World::with(seed(), Limits::default(), timing).await;
    let mut client = world.client("web").await;
    world.wrote("a", 0, "Let me").await;
    world.pass(Duration::from_secs(599));
    world.wrote("a", 6, " think").await;
    world.pass(Duration::from_secs(599));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(last_message(&mut client).await.state, MessageState::Writing);
    world.pass(Duration::from_secs(1));
    let length = client.event(|e| match e {
        Event::MessageFailed(f) => Some(f.length),
        _ => None,
    });
    assert_eq!(length.await, 12);
    let ended = how_it_ended(&mut client).await;
    assert_eq!(ended, failed_as(FailureReason::Silent));
}

#[tokio::test]
async fn a_bot_that_stops_in_a_message_fails_it() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    world.wrote("a", 0, "Let me").await;
    world.report(failed("a")).await.expect("taken");
    let ended = how_it_ended(&mut client).await;
    assert_eq!(ended, failed_as(FailureReason::Stopped));
}

#[tokio::test]
async fn a_bot_writes_only_in_its_own_channels_and_a_few_messages_at_once() {
    let world = World::new().await;
    let elsewhere = Report::Wrote {
        channel: ch("ch_lola"),
        message: key("a"),
        offset: 0,
        text: "hi".into(),
    };
    assert_eq!(world.report(elsewhere).await, Err(Refused::Unknown));
    assert_eq!(world.report(finished("x")).await, Err(Refused::Unknown));
    let nobody = BotId("bot_x".into());
    let unknown = world.reports().report(&nobody, finished("x")).await;
    assert_eq!(unknown, Err(Refused::Unknown));
    for n in 0..4 {
        world.wrote(&format!("w{n}"), 0, "x").await;
    }
    let fifth = piece_of("w4", 0, "x");
    assert_eq!(world.report(fifth.clone()).await, Err(Refused::TooMany));
    world.finished("w0").await;
    world.report(fifth).await.expect("room again");
    // A key names one message, in one channel.
    let moved = Report::Wrote {
        channel: ch("ch_lola"),
        message: key("w1"),
        offset: 1,
        text: "x".into(),
    };
    assert_eq!(world.report(moved).await, Err(Refused::Unknown));
}

#[tokio::test]
async fn setting_the_clock_ahead_fails_no_message() {
    let timing = Timing {
        tick: Duration::from_millis(5),
        ..Timing::default()
    };
    let world = World::with(seed(), Limits::default(), timing).await;
    let mut client = world.client("web").await;
    world.wrote("a", 0, "Let me").await;
    world.set_ahead(Duration::from_secs(3600));
    tokio::time::sleep(Duration::from_millis(60)).await;
    world.wrote("a", 6, " think").await;
    world.finished("a").await;
    let message = last_message(&mut client).await;
    assert_eq!(message.state, MessageState::Complete);
    assert_eq!(message.text.as_str(), "Let me think");
}

// ---------- a full space ----------

/// Bytes in the store's file, its log apart.
fn on_disk(world: &World) -> u64 {
    std::fs::metadata(world.path()).expect("the store").len()
}

#[tokio::test]
async fn a_bot_that_writes_without_end_fills_the_space_and_no_more() {
    let most = 1 << 20;
    let limits = Limits {
        stored_bytes: most,
        reports_per_second: 100_000,
        ..Limits::default()
    };
    let mut world = World::with(seed(), limits, Timing::default()).await;
    let mut client = world.client("web").await;
    assert_eq!(client.state().await.space_full, Some(false));
    world.asks(push_request("before")).await;
    let piece = "x".repeat(MESSAGE_TEXT_MAX);
    world.wrote("open", 0, "Let me").await;
    let mut full = None;
    for n in 0..200 {
        let name = format!("m{n}");
        if let Err(why) = world.report(piece_of(&name, 0, piece.as_str())).await {
            full = Some((n, why));
            break;
        }
        world.finished(&name).await;
    }
    let (count, why) = full.expect("it never filled");
    assert_eq!(why, Refused::Full);
    println!("full after {count} messages of {MESSAGE_TEXT_MAX} characters");

    // Every client hears of it once, before anything was refused for it.
    let told = client.event(|e| match e {
        Event::SpaceFullChanged(c) => Some(c.full),
        _ => None,
    });
    assert!(told.await);
    assert_eq!(client.state().await.space_full, Some(true));

    // The message that was being written ends as failed, and what it had stays.
    let more = world.report(piece_of("open", 6, " think")).await;
    assert_eq!(more, Err(Refused::Full));
    let failed = client.event(|e| match e {
        Event::MessageFailed(f) => Some((f.length, f.reason.clone())),
        _ => None,
    });
    assert_eq!(failed.await, (6, Some(FailureReason::SpaceFull)));
    assert_eq!(world.report(finished("open")).await, Err(Refused::Ended));
    let ask = Report::Asked(Box::new(push_request("after")));
    assert_eq!(world.report(ask).await, Err(Refused::Full));
    // A report of what the service has, and one that adds no text, are taken as ever.
    let known = Report::Asked(Box::new(push_request("before")));
    world.report(known).await.expect("taken");
    let done = Report::Activity(BotActivity::Done);
    world.report(done).await.expect("taken");

    // The owner still reads and answers.
    let state = client.state().await;
    let no = answer(&state.requests[0].request_id, RequestReply::Deny);
    assert_eq!(client.ask(no).await, ACCEPTED);

    // One report may go past the bound, and no more than that.
    world.stop().await;
    assert!(on_disk(&world) < most + (64 << 10), "{}", on_disk(&world));
    world.limits.stored_bytes = 2 * most;
    world.start().await;
    world.wrote("later", 0, "Room again").await;
    let mut client = world.client("web").await;
    assert_eq!(client.state().await.space_full, Some(false));
}

/// What a client heard about the space, in order.
fn told_full(client: &Client) -> Vec<bool> {
    let told = client.frames.iter().filter_map(|frame| match frame {
        ServiceFrame::Event(e) => match &e.event {
            Event::SpaceFullChanged(c) => Some(c.full),
            _ => None,
        },
        ServiceFrame::Reply(_) => None,
    });
    told.collect()
}

const FULL: Reply = Reply::CommandRejected(CommandRejected {
    reason: CommandRejection::SpaceFull,
    folder_problem: None,
    bot_id: None,
});

#[tokio::test]
async fn a_full_space_refuses_the_owner_as_it_does_a_bot_and_does_the_rest() {
    let limits = Limits {
        stored_bytes: 1 << 20,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    let mut client = world.client("web").await;
    world.asks(push_request("before")).await;
    world.wrote("m", 0, "Done").await;
    world.finished("m").await;
    let long = "x".repeat(MESSAGE_TEXT_MAX);
    let mut posts = 0;
    while told_full(&client).is_empty() {
        assert_eq!(client.ask(post("ch_bento", &long)).await, ACCEPTED);
        posts += 1;
        assert!(posts < 100, "it never filled");
    }
    // Every message is refused from then on, a short one too, and nothing of it is kept.
    assert_eq!(client.ask(post("ch_bento", &long)).await, FULL);
    assert_eq!(client.ask(post("ch_bento", "Stop")).await, FULL);
    assert_eq!(last_message(&mut client).await.text.as_str(), long);
    assert_eq!(world.hand.wait(posts).await.len(), posts);
    let refused = world.report(piece_of("a", 0, "Let me")).await;
    assert_eq!(refused, Err(Refused::Full));
    assert_eq!(told_full(&client), [true]);

    // What adds no text goes on: the owner answers a bot and reads what it wrote.
    let state = client.state().await;
    let no = answer(&state.requests[0].request_id, RequestReply::Deny);
    assert_eq!(client.ask(no).await, ACCEPTED);
    let newest = last_message(&mut client).await.message_id;
    let read = Command::MarkRead(MarkRead {
        channel_id: ch("ch_bento"),
        up_to: newest,
    });
    assert_eq!(client.ask(read).await, ACCEPTED);
    assert_eq!(client.state().await.channels[0].unread, 0);
}

/// A request leaves most of what it took when it ends. At the bound that would fill the space and
/// make room by turns, at each request, without the margin.
#[tokio::test]
async fn a_space_at_its_bound_does_not_fill_and_make_room_by_turns() {
    let limits = Limits {
        stored_bytes: 4 << 20,
        reports_per_second: 100_000,
        frames_per_second: 100_000,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    let mut client = world.client("web").await;
    let piece = "x".repeat(4_000);
    let (mut after, mut refused) = (0, 0);
    for n in 0..1_000 {
        let name = format!("r{n}");
        let asked = Asked {
            ask: Ask::ReadFiles {
                paths: vec!["/a".repeat(2_000).into(); 8],
            },
            ..push_request(&name)
        };
        match world.report(Report::Asked(Box::new(asked))).await {
            Ok(()) => {
                let withdrawn = Report::RequestEnded {
                    request: key(&name),
                    how: Ended::Withdrawn,
                };
                world.report(withdrawn).await.expect("taken");
            }
            Err(why) => {
                assert_eq!(why, Refused::Full);
                refused += 1;
            }
        }
        client.state().await;
        if told_full(&client).is_empty() {
            world.wrote(&name, 0, &piece).await;
            world.finished(&name).await;
            continue;
        }
        after += 1;
        if after == 60 {
            break;
        }
    }
    assert_eq!(told_full(&client), [true]);
    assert_eq!((after, refused), (60, 59));
}

/// What waits for an engine that is down is in the store too. Once it is back, the space has room
/// by itself, with no message and no report to find that out.
#[tokio::test]
async fn a_space_that_has_room_again_says_so_by_itself() {
    let limits = Limits {
        stored_bytes: 1 << 20,
        ..Limits::default()
    };
    let timing = Timing {
        tick: Duration::from_millis(20),
        retry: Duration::from_millis(5),
        ..Timing::default()
    };
    let world = World::with(seed(), limits, timing).await;
    let mut client = world.client("web").await;
    world.hand.down(true);
    let long = "x".repeat(MESSAGE_TEXT_MAX);
    while told_full(&client).is_empty() {
        assert_eq!(client.ask(post("ch_bento", &long)).await, ACCEPTED);
    }
    assert_eq!(client.ask(post("ch_bento", "Stop")).await, FULL);
    world.hand.down(false);
    let room = client.event(|e| match e {
        Event::SpaceFullChanged(c) if !c.full => Some(()),
        _ => None,
    });
    room.await;
    assert_eq!(client.state().await.space_full, Some(false));
    assert_eq!(client.ask(post("ch_bento", "Stop")).await, ACCEPTED);
}

#[tokio::test]
async fn a_full_space_takes_text_again_once_pages_are_free_in_it() {
    let limits = Limits {
        stored_bytes: 1 << 20,
        reports_per_second: 100_000,
        ..Limits::default()
    };
    let mut world = World::with(seed(), limits, Timing::default()).await;
    let piece = "x".repeat(MESSAGE_TEXT_MAX);
    let mut taken = 0;
    while world
        .report(piece_of(&format!("m{taken}"), 0, piece.as_str()))
        .await
        .is_ok()
    {
        world.finished(&format!("m{taken}")).await;
        taken += 1;
        assert!(taken < 200, "it never filled");
    }
    world.stop().await;
    // What the service does itself past 10,000 events. The file keeps its size.
    let full = on_disk(&world);
    rusqlite::Connection::open(world.path())
        .and_then(|sql| sql.execute("DELETE FROM events", []))
        .expect("deleted");
    assert_eq!(on_disk(&world), full);
    world.start().await;
    world.wrote("after", 0, &piece).await;
    world.stop().await;
    assert_eq!(on_disk(&world), full, "the free pages were not used");
}

// ---------- hostile text ----------

#[tokio::test]
async fn text_no_client_could_read_fails_its_message_and_none_sees_it() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    let bad: [(&str, Vec<u8>); 5] = [
        ("high", b"\xed\xa0\x80".to_vec()),
        ("low", b"a\xed\xbf\xbfb".to_vec()),
        ("latin", b"caf\xe9".to_vec()),
        ("cut", b"\xf0\x9f\x98".to_vec()),
        ("large", vec![b'x'; (256 << 10) + 1]),
    ];
    for (name, bytes) in bad {
        // As the first piece nothing is shown; as a later one the message fails.
        let first = world.report(piece_of(name, 0, bytes.clone())).await;
        assert_eq!(first, Err(Refused::Unshowable), "{name}");
        let before = client.page("ch_bento", None).await.messages.len();
        let name = format!("{name}-2");
        world.wrote(&name, 0, "good").await;
        let later = world.report(piece_of(&name, 4, bytes)).await;
        assert_eq!(later, Err(Refused::Unshowable), "{name}");
        let page = client.page("ch_bento", None).await;
        assert_eq!(page.messages.len(), before + 1);
        let message = page.messages.last().expect("a message");
        assert_eq!(message.text.as_str(), "good");
        let ended = how_it_ended(&mut client).await;
        assert_eq!(ended, failed_as(FailureReason::Unreadable));
    }
}

#[tokio::test]
async fn control_characters_and_strange_text_arrive_as_they_were_written() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    let controls: String = (0u8..0x20).map(char::from).collect();
    let texts = [
        format!("a{controls}\u{7f}\u{85}\u{2028}\u{feff}b"),
        "\0".to_owned(),
        "\u{202e}gnp.exe\u{fffe}\u{10ffff}".to_owned(),
        r#"{"type":"botRequestResolved"}"#.to_owned(),
        "\u{1}".repeat(MESSAGE_TEXT_MAX),
        "😀".repeat(MESSAGE_TEXT_MAX),
    ];
    for (n, text) in texts.iter().enumerate() {
        let name = format!("m{n}");
        // In two pieces, so the text also passes through the store's own append.
        let half = text.chars().count() / 2;
        let (a, b): (Vec<char>, Vec<char>) = {
            let chars: Vec<char> = text.chars().collect();
            (chars[..half].to_vec(), chars[half..].to_vec())
        };
        let (a, b): (String, String) = (a.iter().collect(), b.iter().collect());
        world.wrote(&name, 0, &a).await;
        world.wrote(&name, half as u64, &b).await;
        world.finished(&name).await;
        let message = last_message(&mut client).await;
        assert_eq!(message.text.as_str(), text);
        assert_eq!(message.state, MessageState::Complete);
        client.state().await;
    }
}

#[tokio::test]
async fn a_full_page_at_its_worst_is_a_frame_every_client_takes() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    for n in 0..PAGE_MAX {
        let name = format!("m{n}");
        world
            .wrote(&name, 0, &"\u{1}".repeat(MESSAGE_TEXT_MAX))
            .await;
        world.finished(&name).await;
    }
    let page = client.page("ch_bento", None).await;
    assert_eq!(page.messages.len(), PAGE_MAX);
    let size = serde_json::to_string(&page).expect("json").len();
    assert!(size > 1_500_000, "not the worst case: {size} bytes");
}

// ---------- hostile requests ----------

#[tokio::test]
async fn a_request_past_a_bound_is_denied_and_the_owner_never_sees_it() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    let run = |command: RawText| Ask::RunCommand {
        command,
        directory: None,
        destination: vec![],
    };
    let ask = |ask: Ask| Asked {
        ask,
        ..push_request("bad")
    };
    let long = |n: usize| RawText::from("x".repeat(n + 1));
    let change = |path: RawText| AskedChange {
        path,
        added: 1,
        removed: 1,
    };
    let question = |labels: &[&str]| AskedQuestion {
        header: "h".into(),
        prompt: "p".into(),
        options: labels.iter().map(|l| ((*l).into(), "".into())).collect(),
        multiple: false,
        own_words: true,
        required: false,
    };
    let ask_q = |questions: Vec<AskedQuestion>| Asked {
        approvals: vec![Approval::Reply],
        ..ask(Ask::Questions(questions))
    };
    let action = |action: RawText| Ask::AppAccess { app: None, action };
    let labels: Vec<String> = (0..=OPTIONS_MAX).map(|n| n.to_string()).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    use Denial::*;
    let cases: Vec<(&str, Asked, Denial)> = vec![
        ("command", ask(run(long(COMMAND_LINE_MAX))), PastABound),
        ("empty command", ask(run("".into())), AsksNothing),
        ("nul in command", ask(run("rm \0 -rf".into())), NotText),
        (
            "surrogate",
            ask(run(b"ls \xed\xa0\x80".to_vec().into())),
            NotText,
        ),
        (
            "directory",
            ask(Ask::RunCommand {
                command: "ls".into(),
                directory: Some(long(PATH_MAX)),
                destination: vec![],
            }),
            PastABound,
        ),
        (
            "destination",
            ask(Ask::RunCommand {
                command: "ls".into(),
                directory: None,
                destination: vec!["x".into(); DESTINATION_PARTS_MAX + 1],
            }),
            PastABound,
        ),
        (
            "path",
            ask(Ask::ReadFiles {
                paths: vec![long(PATH_MAX)],
            }),
            PastABound,
        ),
        (
            "paths",
            ask(Ask::ReadFiles {
                paths: vec!["/a".into(); PATHS_MAX + 1],
            }),
            PastABound,
        ),
        (
            "no paths",
            ask(Ask::ReadFiles { paths: vec![] }),
            AsksNothing,
        ),
        (
            "nul in path",
            ask(Ask::ChangeFiles {
                files: vec![change("/a\0b".into())],
            }),
            NotText,
        ),
        (
            "changes",
            ask(Ask::ChangeFiles {
                files: vec![change("/a".into()); PATHS_MAX + 1],
            }),
            PastABound,
        ),
        ("action", ask(action(long(SUMMARY_MAX))), PastABound),
        (
            "app",
            ask(Ask::AppPermission {
                app: Some(long(NAME_MAX)),
                action: "open".into(),
            }),
            PastABound,
        ),
        ("no questions", ask_q(vec![]), AsksNothing),
        (
            "questions",
            ask_q(vec![question(&[]); QUESTIONS_MAX + 1]),
            PastABound,
        ),
        ("options", ask_q(vec![question(&labels)]), PastABound),
        (
            "label twice",
            ask_q(vec![question(&["a", "b", "a"])]),
            LabelTwice,
        ),
        (
            "label",
            ask_q(vec![question(&["x".repeat(OPTION_LABEL_MAX + 1).as_str()])]),
            PastABound,
        ),
        (
            "summary",
            Asked {
                summary: long(SUMMARY_MAX),
                ..push_request("bad")
            },
            PastABound,
        ),
        (
            "reason",
            Asked {
                reason: Some(long(REASON_MAX)),
                ..push_request("bad")
            },
            PastABound,
        ),
        (
            "five megabytes",
            Asked {
                summary: long(5 << 20),
                ..push_request("bad")
            },
            PastABound,
        ),
        (
            "no refusal",
            Asked {
                refusals: vec![],
                ..push_request("bad")
            },
            Answers,
        ),
        (
            "reply to a command",
            Asked {
                approvals: vec![Approval::Reply],
                ..push_request("bad")
            },
            Answers,
        ),
        (
            "approve questions",
            Asked {
                approvals: vec![Approval::ApproveOnce],
                ..ask_q(vec![question(&["a"])])
            },
            Answers,
        ),
        (
            "an approval twice",
            Asked {
                approvals: vec![Approval::ApproveOnce; 2],
                ..push_request("bad")
            },
            Answers,
        ),
        (
            "an unknown refusal",
            Asked {
                refusals: vec![Refusal::Unknown(text("x-later"))],
                ..push_request("bad")
            },
            Answers,
        ),
    ];
    let position = client.state().await.position;
    println!("{} requests past a bound", cases.len());
    for (name, asked, denial) in cases {
        let taken = world.report(Report::Asked(Box::new(asked))).await;
        assert_eq!(taken, Err(Refused::Denied(denial)), "{name}");
    }
    assert_eq!(client.state().await.position, position);
}

#[tokio::test]
async fn a_request_with_endless_lists_is_denied_without_the_core() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    // Whatever is refused now, the core did not see it.
    world.gate.freeze();
    client.send(&envelope(Command::ReadState)).await;
    let many = 500_000;
    let approvals = || (0..many).map(|n| Approval::Unknown(text(&format!("x-{n}"))));
    let refusals = || (0..many).map(|n| Refusal::Unknown(text(&format!("x-{n}"))));
    let nothing = || RawText::from("");
    let options = (0..many).map(|n| (n.to_string().into(), nothing()));
    let question = AskedQuestion {
        header: nothing(),
        prompt: nothing(),
        options: vec![],
        multiple: false,
        own_words: true,
        required: false,
    };
    let change = AskedChange {
        path: nothing(),
        added: 0,
        removed: 0,
    };
    let asked = |ask: Ask| Asked {
        ask,
        ..push_request("r")
    };
    let cases = [
        (
            "approvals",
            Asked {
                approvals: approvals().collect(),
                ..push_request("r")
            },
        ),
        (
            "refusals",
            Asked {
                refusals: refusals().collect(),
                ..push_request("r")
            },
        ),
        (
            "paths",
            asked(Ask::ReadFiles {
                paths: vec![nothing(); many],
            }),
        ),
        (
            "files",
            asked(Ask::ChangeFiles {
                files: vec![change; many],
            }),
        ),
        (
            "destination",
            asked(Ask::RunCommand {
                command: "ls".into(),
                directory: None,
                destination: vec![nothing(); many],
            }),
        ),
        (
            "questions",
            asked(Ask::Questions(vec![question.clone(); many])),
        ),
        (
            "options",
            asked(Ask::Questions(vec![AskedQuestion {
                options: options.collect(),
                ..question
            }])),
        ),
    ];
    let denied = Err(Refused::Denied(Denial::PastABound));
    for (name, asked) in cases {
        let report = Report::Asked(Box::new(asked));
        assert_eq!(world.report(report).await, denied, "{name}");
    }
    let elsewhere = Report::Wrote {
        channel: ch(&"c".repeat(1 << 20)),
        message: key("m"),
        offset: 0,
        text: "x".into(),
    };
    assert_eq!(world.report(elsewhere).await, Err(Refused::Unknown));
    world.gate.thaw();
}

#[tokio::test]
async fn a_space_has_only_so_many_requests_open_whoever_asked() {
    let limits = Limits {
        requests_open: 1_000,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    let reports = world.reports();
    let ask = async |bot: BotId, n: usize| {
        let asked = Asked {
            channel: ch(if bot == bento() {
                "ch_bento"
            } else {
                "ch_lola"
            }),
            ..push_request(&format!("r{n}"))
        };
        soon(reports.report(&bot, Report::Asked(Box::new(asked)))).await
    };
    for n in 0..OPEN_REQUESTS_MAX {
        let bot = if n % 2 == 0 { bento() } else { lola() };
        assert_eq!(ask(bot, n).await, Ok(()), "{n}");
    }
    let denied = Err(Refused::Denied(Denial::TooManyOpen));
    assert_eq!(ask(bento(), 99).await, denied);
    assert_eq!(ask(lola(), 99).await, denied);
    // The state that shows them all is a frame every client takes.
    let mut client = world.client("web").await;
    assert_eq!(client.state().await.requests.len(), OPEN_REQUESTS_MAX);
}

#[tokio::test]
async fn a_request_at_every_bound_is_shown_whole() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    let worst = |n: usize| "\u{1}".repeat(n);
    let asked = [
        Ask::RunCommand {
            command: worst(COMMAND_LINE_MAX).into(),
            directory: Some(worst(PATH_MAX).into()),
            destination: vec![worst(NAME_MAX).into(); DESTINATION_PARTS_MAX],
        },
        Ask::ChangeFiles {
            files: vec![
                AskedChange {
                    path: worst(PATH_MAX).into(),
                    added: u32::MAX,
                    removed: u32::MAX,
                };
                PATHS_MAX
            ],
        },
        Ask::ReadFiles {
            paths: vec!["é".repeat(PATH_MAX).into(); PATHS_MAX],
        },
    ];
    for (n, ask) in asked.into_iter().enumerate() {
        world
            .asks(Asked {
                request: key(&format!("r{n}")),
                summary: worst(SUMMARY_MAX).into(),
                reason: Some(worst(REASON_MAX).into()),
                ask,
                ..push_request("r")
            })
            .await;
    }
    let requests = client.state().await.requests;
    assert_eq!(requests.len(), 3);
    for request in requests.iter() {
        let read = client.read_request(&request.request_id).await;
        match &read.request.detail {
            RequestDetail::RunCommand(run) => {
                assert_eq!(run.command.0, worst(COMMAND_LINE_MAX));
            }
            RequestDetail::ChangeFiles(change) => {
                assert_eq!(change.files.len(), PATHS_MAX);
                assert!(change.files.iter().all(|f| f.path.0 == worst(PATH_MAX)));
            }
            RequestDetail::ReadFiles(read) => {
                assert!(read.paths.iter().all(|p| p.0 == "é".repeat(PATH_MAX)));
            }
            other => panic!("not asked: {other:?}"),
        }
    }
}

/// The mark is a bot's word on which answer to give. It reaches the owner only where the answer can
/// be taken back, and only on an option that is there.
#[tokio::test]
async fn a_bot_recommends_an_option_of_a_question_and_nothing_that_cannot_be_undone() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    let question = |labels: &[&str]| AskedQuestion {
        header: "h".into(),
        prompt: "p".into(),
        options: labels.iter().map(|l| ((*l).into(), "".into())).collect(),
        multiple: false,
        own_words: true,
        required: false,
    };
    let questions = || Ask::Questions(vec![question(&["a"]), question(&["b", "c"])]);
    let app = |action: &str| (Some("Mail".into()), action.into());
    let mark = |question, option: &str| Recommended {
        question,
        option: option.into(),
    };
    let kept = Recommendation {
        question: 1,
        option: text("c"),
    };
    let cases = [
        ("kept", questions(), mark(1, "c"), Some(kept)),
        ("other question", questions(), mark(0, "c"), None),
        ("no question", questions(), mark(2, "c"), None),
        ("no option", questions(), mark(1, "C"), None),
        ("run", push_request("r").ask, mark(0, "a"), None),
        (
            "read",
            Ask::ReadFiles {
                paths: vec!["/a".into()],
            },
            mark(0, "/a"),
            None,
        ),
        (
            "change",
            Ask::ChangeFiles {
                files: vec![AskedChange {
                    path: "/a".into(),
                    added: 1,
                    removed: 1,
                }],
            },
            mark(0, "/a"),
            None,
        ),
        (
            "permission",
            Ask::AppPermission {
                app: app("").0,
                action: app("send").1,
            },
            mark(0, "send"),
            None,
        ),
        (
            "access",
            Ask::AppAccess {
                app: app("").0,
                action: app("read").1,
            },
            mark(0, "read"),
            None,
        ),
    ];
    for (n, (name, ask, recommended, expected)) in cases.into_iter().enumerate() {
        let approval = match ask {
            Ask::Questions(_) => Approval::Reply,
            _ => Approval::ApproveOnce,
        };
        let request = format!("r{n}");
        let asked = Asked {
            ask,
            approvals: vec![approval],
            recommended: Some(recommended),
            ..push_request(&request)
        };
        world.asks(asked).await;
        let state = client.state().await;
        let id = state.requests[0].request_id.clone();
        let read = client.read_request(&id).await;
        assert_eq!(read.request.recommended, expected, "{name}");
        // One at a time: a bot has only so many open.
        world
            .report(Report::RequestEnded {
                request: key(&request),
                how: Ended::Withdrawn,
            })
            .await
            .expect("taken");
    }
}

/// The owner's word for what a bot does reaches the clients as written, and two bots may share it.
#[tokio::test]
async fn a_bots_job_is_in_the_state_and_is_one_short_line() {
    let with = |jobs: [Option<&str>; 2]| {
        let mut seed = seed();
        for (bot, job) in seed.bots.iter_mut().zip(jobs) {
            bot.job = job.map(text);
        }
        seed
    };
    let start = |seed| World::with(seed, Limits::default(), Timing::default());
    for jobs in [[Some("<b>Convites</b>"); 2], [None, Some("Convites")]] {
        let mut world = start(with(jobs)).await;
        for _ in 0..2 {
            let state = world.client("web").await.state().await;
            let found: Vec<_> = state.bots.iter().map(|b| b.job.as_deref()).collect();
            assert_eq!(found, jobs);
            world.stop().await;
            world.start().await;
        }
    }
    for bad in ["", " ", "\u{85}", "a\nb", "a\r", "a\u{2028}b", "a\u{b}b"] {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let store = dir.path().join("store/central.db");
        let mut store = central::Store::open(&store, central::Clock::system()).expect("a store");
        let refused = store.seed(&with([None, Some(bad)]));
        assert!(
            matches!(refused, Err(central::StoreError::BadSeed(_))),
            "{bad:?}"
        );
    }
}

#[tokio::test]
async fn a_request_key_names_one_request_and_a_bot_has_only_so_many_open() {
    let world = World::new().await;
    let ask = |asked: Asked| world.report(Report::Asked(Box::new(asked)));
    let denied = |why| Err(Refused::Denied(why));
    ask(push_request("r0")).await.expect("taken");
    ask(push_request("r0")).await.expect("the same again");
    let other = Asked {
        summary: "Something else".into(),
        ..push_request("r0")
    };
    assert_eq!(ask(other).await, denied(Denial::KeyReused));
    for n in 1..8 {
        ask(push_request(&format!("r{n}"))).await.expect("taken");
    }
    assert_eq!(ask(push_request("r8")).await, denied(Denial::TooManyOpen));
    let mut client = world.client("web").await;
    assert_eq!(client.state().await.requests.len(), 8);
    let withdrawn = Report::RequestEnded {
        request: key("r0"),
        how: Ended::Withdrawn,
    };
    world.report(withdrawn.clone()).await.expect("taken");
    assert_eq!(world.report(withdrawn).await, Err(Refused::Ended));
    assert_eq!(ask(push_request("r0")).await, Err(Refused::Ended));
    ask(push_request("r8")).await.expect("room again");
    let elsewhere = Asked {
        channel: ch("ch_lola"),
        ..push_request("r9")
    };
    assert_eq!(ask(elsewhere).await, Err(Refused::Unknown));
}

#[tokio::test]
async fn an_activity_or_answer_of_a_later_version_is_refused() {
    let world = World::new().await;
    world.asks(push_request("r")).await;
    let strange = [
        Report::Activity(BotActivity::Unknown(text("x-later"))),
        Report::RequestEnded {
            request: key("r"),
            how: Ended::Answered(RequestAnswer::Unknown(text("x-later"))),
        },
    ];
    for report in strange {
        assert_eq!(world.report(report).await, Err(Refused::Invalid));
    }
}

// ---------- deliveries ----------

#[tokio::test]
async fn an_engine_that_is_down_or_hangs_gets_every_delivery_later_in_order() {
    let timing = Timing {
        delivery: Duration::from_millis(20),
        retry: Duration::from_millis(1),
        ..Timing::default()
    };
    let mut world = World::with(seed(), Limits::default(), timing).await;
    world.hand.down(true);
    let mut client = world.client("web").await;
    for n in ["1", "2", "3"] {
        assert_eq!(client.ask(post("ch_bento", n)).await, ACCEPTED);
    }
    world.hand.wait_tries(3).await;
    world.hand.down(false);
    world.hand.hangs(true);
    let tried = world.hand.tries().len();
    world.hand.wait_tries(tried + 2).await;
    // Across a restart too.
    world.stop().await;
    world.hand.hangs(false);
    world.start().await;
    let taken = world.hand.wait(3).await;
    let texts: Vec<_> = taken
        .iter()
        .map(|d| match &d.body {
            Body::Message { text, .. } => text.as_str(),
            _ => "no message",
        })
        .collect();
    assert_eq!(texts, ["1", "2", "3"]);
    assert!(taken.windows(2).all(|d| d[0].id < d[1].id));
    // Until it was taken, the first one was tried alone, under one id.
    let tries = world.hand.tries();
    assert!(tries[..tries.len() - 2].iter().all(|id| *id == taken[0].id));
    world.stop().await;
    assert_eq!(world.count("SELECT count(*) FROM deliveries"), 0);
}

/// A message that waits must not keep an answer from the bot: the message may wait for the turn, and
/// the turn for the answer.
#[tokio::test]
async fn an_answer_goes_before_the_messages_that_wait() {
    let timing = Timing {
        retry: Duration::from_millis(1),
        ..Timing::default()
    };
    let world = World::with(seed(), Limits::default(), timing).await;
    for name in ["r1", "r2"] {
        world.asks(push_request(name)).await;
    }
    world.hand.down(true);
    let mut client = world.client("web").await;
    assert_eq!(client.ask(post("ch_bento", "1")).await, ACCEPTED);
    world.hand.wait_tries(1).await;
    for request in client.state().await.requests.iter() {
        let deny = answer(&request.request_id, RequestReply::Deny);
        assert_eq!(client.ask(deny).await, ACCEPTED);
        assert_eq!(client.ask(post("ch_bento", "more")).await, ACCEPTED);
    }
    world.hand.down(false);
    let taken = world.hand.wait(5).await;
    let bodies: Vec<_> = taken
        .iter()
        .map(|d| match &d.body {
            Body::Message { text, .. } => text.as_str(),
            Body::Answer { request, .. } => request.as_str(),
            Body::GoOn(on) => on.turn.message.0.as_str(),
            Body::Stop { turn, .. } => turn.message.0.as_str(),
            Body::Resumed => "resumed",
            Body::Moved(_) => "moved",
            Body::Left { .. } => "left",
        })
        .collect();
    assert_eq!(bodies, ["r1", "r2", "1", "more", "more"]);
}

/// An engine that starts asks again what still waits there. It hears whether the owner's answer will
/// come, so that nothing waits for one that never does.
#[tokio::test]
async fn a_request_asked_again_says_whether_its_answer_is_on_its_way() {
    let timing = Timing {
        retry: Duration::from_millis(1),
        ..Timing::default()
    };
    let mut world = World::with(seed(), Limits::default(), timing).await;
    for name in ["r1", "r10"] {
        world.asks(push_request(name)).await;
    }
    world.hand.down(true);
    let mut client = world.client("web").await;
    let requests = client.state().await.requests;
    let again = async |world: &World, name| {
        world
            .report(Report::Asked(Box::new(push_request(name))))
            .await
    };
    assert_eq!(again(&world, "r1").await, Ok(()));
    let deny = answer(&requests[0].request_id, RequestReply::Deny);
    assert_eq!(client.ask(deny).await, ACCEPTED);
    assert_eq!(again(&world, "r1").await, Err(Refused::Answered));
    // Another request, which ended with no answer of the owner.
    let withdrawn = Report::RequestEnded {
        request: key("r10"),
        how: Ended::Withdrawn,
    };
    world.report(withdrawn).await.expect("taken");
    assert_eq!(again(&world, "r10").await, Err(Refused::Ended));
    world.stop().await;
    world.start().await;
    assert_eq!(again(&world, "r1").await, Err(Refused::Answered));
    world.hand.down(false);
    world.hand.wait(1).await;
    // The engine has it by now, and the service forgets it a moment later.
    while again(&world, "r1").await == Err(Refused::Answered) {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(again(&world, "r1").await, Err(Refused::Ended));
}

/// A message that fails is tried after longer and longer waits. An answer given meanwhile does not
/// wait for the end of one.
#[tokio::test]
async fn an_answer_does_not_wait_for_what_failed_before() {
    let timing = Timing {
        retry: Duration::from_secs(3600),
        ..Timing::default()
    };
    let world = World::with(seed(), Limits::default(), timing).await;
    world.asks(push_request("r")).await;
    world.hand.down(true);
    let mut client = world.client("web").await;
    assert_eq!(client.ask(post("ch_bento", "1")).await, ACCEPTED);
    world.hand.wait_tries(1).await;
    world.hand.down(false);
    let request = client.state().await.requests[0].request_id.clone();
    let deny = answer(&request, RequestReply::Deny);
    assert_eq!(client.ask(deny).await, ACCEPTED);
    let taken = world.hand.wait(2).await;
    assert!(matches!(taken[0].body, Body::Answer { .. }));
}

/// What an engine that starts compares with what it finds waiting.
#[tokio::test]
async fn an_engine_can_ask_which_requests_are_open() {
    let mut world = World::new().await;
    let open = async |world: &World, bot| {
        let open = world.reports().open_requests(&bot, &ch("ch_bento")).await;
        open.map(|keys| {
            keys.iter()
                .map(|k| k.as_str().to_owned())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(open(&world, bento()).await, Ok(vec![]));
    for name in ["r1", "r2", "r3"] {
        world.asks(push_request(name)).await;
    }
    let mut client = world.client("web").await;
    let first = client.state().await.requests[0].request_id.clone();
    assert_eq!(
        client.ask(answer(&first, RequestReply::Deny)).await,
        ACCEPTED
    );
    let withdrawn = Report::RequestEnded {
        request: key("r2"),
        how: Ended::Withdrawn,
    };
    world.report(withdrawn).await.expect("taken");
    assert_eq!(open(&world, bento()).await, Ok(vec!["r3".into()]));
    assert_eq!(open(&world, lola()).await, Ok(vec![]));
    let stranger = BotId("bot_nobody".into());
    assert_eq!(open(&world, stranger).await, Err(Refused::Unknown));
    // As the next start of both finds it.
    world.stop().await;
    world.start().await;
    assert_eq!(open(&world, bento()).await, Ok(vec!["r3".into()]));
}

// ---------- floods ----------

#[tokio::test]
async fn an_engine_that_stops_waiting_queues_no_more_than_it_may() {
    let limits = Limits {
        reports_in_flight: 3,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    let mut client = world.client("web").await;
    world.gate.freeze();
    client.send(&envelope(Command::ReadState)).await;
    for n in 0..30 {
        let report = Report::Activity([BotActivity::Thinking, BotActivity::Working][n % 2].clone());
        let reports = world.reports();
        let bot = bento();
        let asked = reports.report(&bot, report);
        let waited = tokio::time::timeout(Duration::from_millis(10), asked).await;
        assert!(waited.is_err(), "the core answered");
    }
    let (_, jobs) = world.queued();
    assert!((1..=3 + 1).contains(&jobs), "{jobs} jobs wait");
    world.gate.thaw();
    let working = Report::Activity(BotActivity::Working);
    world.report(working).await.expect("room again");
}

#[tokio::test]
async fn a_bot_that_floods_is_slowed_to_its_rate_and_loses_nothing() {
    let limits = Limits {
        reports_per_second: 10,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    let mut client = world.client("web").await;
    let started = tokio::time::Instant::now();
    // Refused without a write, so a slow disk cannot pass for the rate.
    for _ in 0..30 {
        assert_eq!(world.report(finished("none")).await, Err(Refused::Unknown));
    }
    // One second's worth at once, the next 20 at 10 per second.
    assert!(started.elapsed() >= Duration::from_millis(1_950));
    for n in 0..12u64 {
        world.wrote("flood", n, "x").await;
    }
    world.finished("flood").await;
    let message = last_message(&mut client).await;
    assert_eq!(message.text.as_str(), "x".repeat(12));
}

#[tokio::test]
async fn a_flood_of_reports_delays_a_command_by_at_most_one_of_them() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    let base = client.state().await.position.0;
    world.gate.freeze();
    let mut flood = tokio::task::JoinSet::new();
    for n in 0..64 {
        let reports = world.reports();
        let activity = [BotActivity::Thinking, BotActivity::Working][n % 2].clone();
        flood.spawn(async move { reports.report(&bento(), Report::Activity(activity)).await });
    }
    // The reports are queued: as many as may be, and the rest wait outside.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let read = envelope(Command::ReadState);
    client.send(&read).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    world.gate.thaw();
    let Reply::StateRead(state) = client.reply_to(&read.command_id).await else {
        panic!("not a state");
    };
    let before = state.position.0 - base;
    // The one the core held when it froze, and one turn of the bot's lane.
    assert!(before <= 2, "{before} reports went first");
    while let Some(taken) = flood.join_next().await {
        taken.expect("joined").expect("taken");
    }
    let after = client.state().await.position.0 - base;
    assert!(after > 8, "the flood never came: {after} events");
}

#[tokio::test]
async fn a_flood_of_one_bot_delays_another_bot_by_at_most_one_report() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    world.gate.freeze();
    let mut reports = tokio::task::JoinSet::new();
    let mut send = |bot: BotId, activity: BotActivity| {
        let engine = world.reports();
        reports.spawn(async move { engine.report(&bot, Report::Activity(activity)).await });
    };
    for n in 0..64 {
        send(
            bento(),
            [BotActivity::Thinking, BotActivity::Working][n % 2].clone(),
        );
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    send(lola(), BotActivity::Working);
    tokio::time::sleep(Duration::from_millis(100)).await;
    world.gate.thaw();
    let mut before = 0;
    loop {
        let changed = |e: &Event| match e {
            Event::BotActivityChanged(c) => Some(c.bot_id.clone()),
            _ => None,
        };
        if client.event(changed).await == lola() {
            break;
        }
        before += 1;
    }
    // The one the core held when it froze, and one turn of the other bot's lane.
    assert!(before <= 2, "{before} reports of the other bot went first");
    while let Some(taken) = reports.join_next().await {
        taken.expect("joined").expect("taken");
    }
}
