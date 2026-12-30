//! The files a bot shows: where they stand in its messages, how the bytes come, who gets them, and when they go.

use crate::support;

use central::engine::{Refused, Report};
use central::{Limits, Timing};
use client_contract::CommandRejection as Why;
use client_contract::bounds::{
    ATTACHMENTS_MAX, FILE_BYTES_MAX, MESSAGE_FILES_MAX, MESSAGE_TEXT_MAX, UPLOAD_BYTES_MAX,
};
use client_contract::*;
use std::time::Duration;
use support::client::*;
use support::computer::Tower;
use support::device::{key_of, post as ask_for, token_of};
use support::http::{Answered, get};
use support::*;

fn timing() -> Timing {
    Timing {
        computer: HANG * 2,
        retry: Duration::from_millis(5),
        tick: Duration::from_millis(10),
        ..Timing::default()
    }
}

async fn world_with(limits: Limits) -> World {
    let limits = Limits {
        hello_within: HANG,
        ..limits
    };
    World::with(seed(), limits, timing()).await
}

async fn world() -> World {
    world_with(Limits::default()).await
}

/// The start of a PNG of this size, and then as much as makes it `bytes` long. Nothing here decodes one.
pub fn png(width: u32, height: u32, bytes: usize) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend(width.to_be_bytes());
    png.extend(height.to_be_bytes());
    png.extend([8, 2, 0, 0, 0]);
    png.resize(bytes.max(png.len()), 7);
    png
}

fn shows(message: &str, offset: usize, words: &str, source: &str) -> Report {
    Report::Shows {
        channel: ch("ch_bento"),
        message: key(message),
        offset: offset as u64,
        words: words.into(),
        source: source.into(),
    }
}

async fn show(world: &World, message: &str, offset: usize, words: &str, source: &str) {
    let report = shows(message, offset, words, source);
    world.report(report).await.expect("taken");
}

async fn files_of(client: &mut Client, message: &MessageId) -> Vec<MessageFile> {
    let read = Command::ReadMessageFiles(ReadMessageFiles {
        channel_id: ch("ch_bento"),
        message_id: message.clone(),
    });
    match client.ask(read).await {
        Reply::MessageFilesRead(read) => read.files.to_vec(),
        other => panic!("no files: {other:?}"),
    }
}

/// Waits for the event that says so of the files of a message.
async fn until(client: &mut Client, is: impl Fn(&[MessageFile]) -> bool) -> MessageFilesChanged {
    client
        .event(|event| match event {
            Event::MessageFilesChanged(changed) if is(&changed.files) => Some(changed.clone()),
            _ => None,
        })
        .await
}

fn has_come(files: &[MessageFile]) -> bool {
    files.iter().all(|file| file.state != FileState::Coming)
}

/// Shows one picture in a message of its own, and waits for what comes of it.
async fn one(world: &World, client: &mut Client, message: &str) -> MessageFilesChanged {
    show(world, message, 0, "A chart", message).await;
    world.finished(message).await;
    until(client, has_come).await
}

/// Asks for the bytes as a device does that has a token.
async fn download(world: &World, name: &str, file: &FileId) -> Answered {
    let bearer = format!("Authorization: Bearer {}\r\n", token_of(name));
    let body = serde_json::json!({"key": key_of(name), "fileId": file.0}).to_string();
    ask_for(world.addr(), "/file", &bearer, &body).await
}

// ---------- in the message ----------

#[tokio::test]
async fn a_picture_comes_while_the_owner_looks_and_is_there_later() {
    let world = world().await;
    let mut client = world.client("web").await;
    world.wrote("a", 0, "Look: ").await;
    show(&world, "a", 6, "A chart", "one").await;
    let coming = until(&mut client, |files| files.len() == 1).await;
    let file = &coming.files[0];
    assert_eq!((file.at, file.length), (6, 7));
    assert_eq!(file.state, FileState::Coming);
    assert_eq!((&file.picture, &file.missing), (&None, &None));

    let bytes = png(320, 200, 5000);
    world.hand.has("one", Ok(bytes.clone()));
    let ready = until(&mut client, has_come).await;
    assert_eq!(ready.message_id, coming.message_id);
    let has = &ready.files[0];
    assert_eq!(
        (&has.file_id, &has.state),
        (&file.file_id, &FileState::Ready)
    );
    let picture = has.picture.clone().expect("a picture");
    assert_eq!(picture.media_type.as_str(), "image/png");
    assert_eq!((picture.width, picture.height), (320, 200));
    assert_eq!(picture.size_bytes, Uint64(5000));

    world.wrote("a", 13, " and more").await;
    world.finished("a").await;
    // Another device, later, has the same from the page.
    let mut later = world.client("phone").await;
    let page = later.page("ch_bento", None).await;
    let message = page.messages.last().expect("a message");
    assert_eq!(message.text.as_str(), "Look: A chart and more");
    assert_eq!(message.file_count, Some(1));
    assert_eq!(page.messages[0].file_count, None);
    let read = files_of(&mut later, &message.message_id).await;
    assert_eq!(read, ready.files.to_vec());
    let answer = download(&world, "phone", &has.file_id).await;
    assert_eq!((answer.status, answer.body), (200, bytes));
    // Who gets it is the engine's to judge, by the bot and the channel that showed it.
    let asked = world.hand.fetched().pop().expect("asked");
    assert_eq!((asked.bot, asked.channel), (bento(), ch("ch_bento")));
}

#[tokio::test]
async fn a_repeated_report_shows_nothing_twice() {
    let world = world().await;
    let mut client = world.client("web").await;
    world.hand.has("one", Ok(png(2, 2, 0)));
    for _ in 0..3 {
        show(&world, "a", 0, "A chart", "one").await;
    }
    world.finished("a").await;
    let page = client.page("ch_bento", None).await;
    let message = page.messages.last().expect("a message");
    assert_eq!(
        (message.text.as_str(), message.file_count),
        ("A chart", Some(1))
    );
}

#[tokio::test]
async fn the_ninth_file_begins_the_next_message() {
    let world = world().await;
    let mut client = world.client("web").await;
    for n in 0..=MESSAGE_FILES_MAX {
        show(&world, "a", n * 3, "One", "none").await;
    }
    world.finished("a").await;
    let page = client.page("ch_bento", None).await;
    let of_bot = page.messages.iter().skip(1);
    let counts: Vec<_> = of_bot
        .map(|m| (m.text.as_str().len(), m.file_count))
        .collect();
    assert_eq!(counts, [(24, Some(8)), (3, Some(1))]);
}

#[tokio::test]
async fn the_words_of_a_file_are_never_cut_between_two_messages() {
    let world = world().await;
    let mut client = world.client("web").await;
    let long = "a".repeat(MESSAGE_TEXT_MAX - 3);
    world.wrote("a", 0, &long).await;
    show(&world, "a", long.len(), "A chart", "none").await;
    world.finished("a").await;
    let page = client.page("ch_bento", None).await;
    let [.., first, second] = &page.messages[..] else {
        panic!("two messages")
    };
    assert_eq!(
        (first.text.as_str().len(), first.file_count),
        (long.len(), None)
    );
    assert_eq!(
        (second.text.as_str(), second.file_count),
        ("A chart", Some(1))
    );
    let files = files_of(&mut client, &second.message_id).await;
    assert_eq!((files[0].at, files[0].length), (0, 7));
}

#[tokio::test]
async fn words_and_ways_out_of_bounds_are_refused() {
    let world = world().await;
    let (many, far) = ("a".repeat(201), "a".repeat((16 << 10) + 1));
    for (words, source) in [("", "one"), (" \n", "one"), (&many, "one"), ("One", &far)] {
        let refused = world.report(shows("a", 0, words, source)).await;
        assert_eq!(
            refused,
            Err(Refused::Invalid),
            "{} {}",
            words.len(),
            source.len()
        );
    }
}

#[tokio::test]
async fn the_files_of_no_message_are_not_found() {
    let world = world().await;
    let mut client = world.client("web").await;
    for (channel, message) in [
        ("ch_bento", "m_none"),
        ("ch_none", "m_1"),
        ("ch_lola", "m_1"),
    ] {
        let read = Command::ReadMessageFiles(ReadMessageFiles {
            channel_id: ch(channel),
            message_id: MessageId(message.into()),
        });
        assert_eq!(client.ask(read).await, rejected(Why::NotFound));
    }
    assert_eq!(files_of(&mut client, &MessageId("m_1".into())).await, []);
}

// ---------- how it comes ----------

#[tokio::test]
async fn what_cannot_be_had_says_why() {
    let world = world().await;
    let mut client = world.client("web").await;
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec();
    for (name, came, why) in [
        ("none", Err(FileMissing::NotFound), FileMissing::NotFound),
        ("out", Err(FileMissing::Outside), FileMissing::Outside),
        ("svg", Ok(svg), FileMissing::NotShown),
        ("empty", Ok(vec![]), FileMissing::NotShown),
        ("wide", Ok(png(20_000, 1, 0)), FileMissing::TooLarge),
        ("many", Ok(png(16_000, 16_000, 0)), FileMissing::TooLarge),
        (
            "heavy",
            Ok(png(2, 2, FILE_BYTES_MAX + 1)),
            FileMissing::TooLarge,
        ),
    ] {
        world.hand.has(name, came);
        let changed = one(&world, &mut client, name).await;
        let file = &changed.files[0];
        assert_eq!(file.state, FileState::Missing, "{name}");
        assert_eq!(
            (&file.missing, &file.picture),
            (&Some(why), &None),
            "{name}"
        );
        assert_eq!(download(&world, "web", &file.file_id).await.status, 404);
    }
}

#[tokio::test]
async fn a_file_that_does_not_come_is_asked_for_until_ten_minutes_went_by() {
    let world = world().await;
    let mut client = world.client("web").await;
    show(&world, "a", 0, "A chart", "a").await;
    world.finished("a").await;
    soon(async {
        while world.hand.fetched().len() < 3 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
    // It does not hold up the next one.
    world.hand.has("b", Ok(png(2, 2, 0)));
    show(&world, "b", 0, "B", "b").await;
    let ready = until(&mut client, has_come).await;
    assert_eq!(ready.files[0].state, FileState::Ready);
    world.pass(Duration::from_secs(601));
    let gone = until(&mut client, has_come).await;
    assert_eq!(gone.files[0].missing, Some(FileMissing::Unavailable));
    world.hand.has("a", Ok(png(2, 2, 0)));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let read = files_of(&mut client, &gone.message_id).await;
    assert_eq!(read[0].state, FileState::Missing);
}

#[tokio::test]
async fn a_file_that_was_on_its_way_comes_after_a_restart() {
    let mut world = world().await;
    show(&world, "a", 0, "A chart", "a").await;
    world.finished("a").await;
    world.stop().await;
    world.hand.has("a", Ok(png(2, 2, 0)));
    world.start().await;
    let mut client = world.client("web").await;
    let page = client.page("ch_bento", None).await;
    let message = page.messages.last().expect("a message").message_id.clone();
    soon(async {
        while files_of(&mut client, &message).await[0].state != FileState::Ready {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

#[tokio::test]
async fn what_the_files_may_take_together_is_bounded() {
    let limits = Limits {
        files_bytes: 5000,
        ..Limits::default()
    };
    let world = world_with(limits).await;
    let mut client = world.client("web").await;
    for (name, size) in [("a", 3000), ("b", 2001), ("c", 2000)] {
        world.hand.has(name, Ok(png(2, 2, size)));
    }
    let a = one(&world, &mut client, "a").await;
    let b = one(&world, &mut client, "b").await;
    let c = one(&world, &mut client, "c").await;
    assert_eq!(a.files[0].state, FileState::Ready);
    assert_eq!(b.files[0].missing, Some(FileMissing::NoRoom));
    assert_eq!(c.files[0].state, FileState::Ready);
}

// ---------- who gets it ----------

#[tokio::test]
async fn only_a_device_of_the_owner_gets_the_bytes_and_never_as_a_page() {
    let world = world().await;
    let mut client = world.client("web").await;
    let hostile = [png(2, 2, 0), b"<script>alert(1)</script>".to_vec()].concat();
    world.hand.has("a", Ok(hostile.clone()));
    let file = one(&world, &mut client, "a").await.files[0].file_id.clone();

    let answer = download(&world, "web", &file).await;
    assert_eq!((answer.status, &answer.body), (200, &hostile));
    for (name, value) in [
        ("content-type", "application/octet-stream"),
        ("content-disposition", "attachment"),
        ("cache-control", "no-store"),
        ("x-content-type-options", "nosniff"),
    ] {
        assert_eq!(answer.header(name), Some(value));
    }

    let addr = world.addr();
    let asks = |key: &str| serde_json::json!({"key": key, "fileId": file.0}).to_string();
    let own = format!("Authorization: Bearer {}\r\n", token_of("web"));
    let strange = format!("Authorization: Bearer {}\r\n", token_of("nobody"));
    for (more, body, status) in [
        ("", asks(&key_of("web")), 401),
        (strange.as_str(), asks(&key_of("nobody")), 401),
        // A token is nothing without the key of its device.
        (own.as_str(), asks(&key_of("phone")), 401),
        (own.as_str(), "{}".into(), 400),
        (own.as_str(), String::new(), 400),
    ] {
        let answer = ask_for(addr, "/file", more, &body).await;
        assert_eq!(answer.status, status, "{more} {body}");
        assert!(!answer.body.windows(4).any(|four| four == b"\x89PNG"));
    }
    assert_eq!(get(addr, "/file").await.status, 405);
    let none = FileId("file_none".into());
    assert_eq!(download(&world, "web", &none).await.status, 404);
}

#[tokio::test]
async fn more_downloads_than_it_gives_at_once_are_to_be_asked_for_again() {
    let limits = Limits {
        downloads: 0,
        ..Limits::default()
    };
    let world = world_with(limits).await;
    let mut client = world.client("web").await;
    world.hand.has("a", Ok(png(2, 2, 0)));
    let file = one(&world, &mut client, "a").await.files[0].file_id.clone();
    assert_eq!(download(&world, "web", &file).await.status, 503);
}

// ---------- when it goes ----------

/// Stops and starts the service until the store has none of these.
async fn until_none(world: &mut World, sql: &str) {
    soon(async {
        loop {
            world.stop().await;
            if world.count(sql) == 0 {
                return;
            }
            world.start().await;
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
}

const BYTES: &str = "SELECT count(*) FROM file_bytes";

#[tokio::test]
async fn the_files_of_a_removed_bot_go_and_its_messages_say_so() {
    let tower = Tower::whole();
    let mut world = World::with_tower(&tower, timing()).await;
    let mut client = world.client("web").await;
    let make = crate::changing::fresh("convites");
    let made = crate::changing::made(&mut client, &tower, "Pipa", make).await;
    world.hand.has("one", Ok(png(2, 2, 0)));
    let own = made.channel_id.clone();
    // More than one sweep takes, over messages that hold a few each.
    for message in ["a", "b", "c"] {
        for n in 0..MESSAGE_FILES_MAX {
            let report = Report::Shows {
                channel: own.clone(),
                message: key(message),
                offset: n as u64,
                words: "A".into(),
                source: "one".into(),
            };
            let taken = world.reports().report(&made.bot_id, report).await;
            taken.expect("taken");
        }
        let message = key(message);
        let ended = Report::Finished { message };
        let taken = world.reports().report(&made.bot_id, ended).await;
        taken.expect("taken");
        until(&mut client, |files| files.len() == 8 && has_come(files)).await;
    }
    let message = client.page(&own.0, None).await.messages[0].clone();
    let read = Command::ReadMessageFiles(ReadMessageFiles {
        channel_id: own.clone(),
        message_id: message.message_id,
    });
    let Reply::MessageFilesRead(before) = client.ask(read.clone()).await else {
        panic!("no files")
    };
    let uploaded = upload(&world, "web", &png(4, 5, 60)).await;
    let reference: AttachmentRef = serde_json::from_slice(&uploaded.body).expect("an upload");
    let id = FileId(reference.attachment_id.0.clone());
    let Command::PostMessage(mut command) = post(&own.0, "a photo") else {
        unreachable!()
    };
    command.attachments = List::new(vec![reference]).expect("one");
    assert_eq!(client.ask(Command::PostMessage(command)).await, ACCEPTED);
    assert_eq!(download(&world, "web", &id).await.status, 200);
    let removed = client.ask(crate::changing::remove(&made.bot_id)).await;
    assert_eq!(download(&world, "web", &id).await.status, 404);
    assert_eq!(removed, ACCEPTED);
    let Reply::MessageFilesRead(after) = client.ask(read).await else {
        panic!("no files")
    };
    let gone = |f: &MessageFile| f.missing == Some(FileMissing::Removed) && f.picture.is_none();
    assert!(after.files.len() == 8 && after.files.iter().all(gone));
    let answer = download(&world, "web", &before.files[0].file_id).await;
    assert_eq!(answer.status, 404);
    until_none(&mut world, BYTES).await;
}

#[tokio::test]
async fn the_files_of_a_removed_channel_go_with_it() {
    let tower = Tower::whole();
    let mut world = World::with_tower(&tower, timing()).await;
    let mut client = world.client("web").await;
    let make = crate::changing::fresh("convites");
    let made = crate::changing::made(&mut client, &tower, "Pipa", make).await;
    let make = crate::changing::fresh("festas");
    let teca = crate::changing::made(&mut client, &tower, "Teca", make).await;
    let spaces = client.state().await.spaces.expect("spaces");
    let festa = Command::MakeChannel(MakeChannel {
        space_id: spaces[0].space_id.clone(),
        name: text("Festa"),
        bot_ids: list(vec![made.bot_id.clone(), teca.bot_id]),
    });
    let Reply::ChannelMade(festa) = client.ask(festa).await else {
        panic!("no channel")
    };
    world.hand.has("one", Ok(png(2, 2, 0)));
    let report = Report::Shows {
        channel: festa.channel_id.clone(),
        message: key("a"),
        offset: 0,
        words: "A".into(),
        source: "one".into(),
    };
    let taken = world.reports().report(&made.bot_id, report).await;
    taken.expect("taken");
    let ready = until(&mut client, has_come).await;
    let remove = Command::RemoveChannel(RemoveChannel {
        channel_id: festa.channel_id,
    });
    assert_eq!(client.ask(remove).await, ACCEPTED);
    let answer = download(&world, "web", &ready.files[0].file_id).await;
    assert_eq!(answer.status, 404);
    until_none(&mut world, "SELECT count(*) FROM files").await;
    assert_eq!(world.count(BYTES), 0);
}

pub async fn upload(world: &World, name: &str, bytes: &[u8]) -> Answered {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let bearer = format!("Authorization: Bearer {}\r\n", token_of(name));
    let body =
        serde_json::json!({"key": key_of(name), "bytes": STANDARD.encode(bytes)}).to_string();
    ask_for(world.addr(), "/upload", &bearer, &body).await
}

#[tokio::test]
async fn an_upload_is_private_until_posted_and_can_be_used_only_once() {
    let world = world().await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let bytes = png(4, 5, 200);
    assert_eq!(upload(&world, "nobody", &bytes).await.status, 401);
    assert_eq!(upload(&world, "web", b"<svg/>").await.status, 415);
    assert_eq!(upload(&world, "web", &png(20000, 1, 0)).await.status, 413);
    let answer = upload(&world, "web", &bytes).await;
    assert_eq!(answer.status, 200);
    let reference: AttachmentRef =
        serde_json::from_slice(&answer.body).expect("the upload reference");
    let id = FileId(reference.attachment_id.0.clone());
    assert_eq!(download(&world, "phone", &id).await.status, 404);
    let Command::PostMessage(mut send) = post("ch_bento", "") else {
        unreachable!()
    };
    send.attachments =
        List::new(vec![reference.clone(), reference.clone()]).expect("within the list bound");
    assert_eq!(
        web.ask(Command::PostMessage(send.clone())).await,
        rejected(Why::Invalid)
    );
    send.attachments = List::new(vec![reference]).expect("within the list bound");
    let command = Command::PostMessage(send);
    assert_eq!(phone.ask(command.clone()).await, rejected(Why::NotFound));
    assert_eq!(web.ask(command.clone()).await, ACCEPTED);
    assert_eq!(web.ask(command).await, rejected(Why::NotFound));
    let page = phone.page("ch_bento", None).await;
    let message = page.messages.last().expect("the posted picture");
    assert_eq!(message.file_count, Some(1));
    assert_eq!(
        files_of(&mut phone, &message.message_id).await[0].file_id,
        id
    );
    assert_eq!(download(&world, "phone", &id).await.body, bytes);
}

#[tokio::test]
async fn unused_uploads_have_a_count_and_a_lifetime() {
    let world = world().await;
    let mut web = world.client("web").await;
    let bytes = png(2, 2, 100);
    let first = uploaded(&world, "web", &bytes).await;
    let second = uploaded(&world, "web", &bytes).await;
    for _ in 2..32 {
        assert_eq!(upload(&world, "web", &bytes).await.status, 200);
    }
    // Each may be of a message that is about to go. After an hour, what a device left behind keeps no other out.
    assert_eq!(upload(&world, "phone", &bytes).await.status, 507);
    world.pass(Duration::from_secs(3601));
    let own = uploaded(&world, "phone", &bytes).await;
    assert_eq!(
        web.ask(with("", vec![first])).await,
        rejected(Why::NotFound)
    );
    assert_eq!(web.ask(with("", vec![second])).await, ACCEPTED);
    let mut phone = world.client("phone").await;
    assert_eq!(phone.ask(with("", vec![own])).await, ACCEPTED);
    world.pass(Duration::from_secs(86401));
    let _ = web.page("ch_bento", None).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(upload(&world, "web", &bytes).await.status, 200);
}

/// A message of the owner's with these pictures.
fn with(text: &str, attachments: Vec<AttachmentRef>) -> Command {
    let Command::PostMessage(mut message) = post("ch_bento", text) else {
        unreachable!()
    };
    message.attachments = list(attachments);
    Command::PostMessage(message)
}

async fn uploaded(world: &World, name: &str, bytes: &[u8]) -> AttachmentRef {
    let answer = upload(world, name, bytes).await;
    assert_eq!(answer.status, 200);
    serde_json::from_slice(&answer.body).expect("a reference")
}

/// The head of a request for `/upload` whose body never comes.
async fn begun(world: &World, more: &str) -> tokio::net::TcpStream {
    use tokio::io::AsyncWriteExt;
    let head = format!("{more}Content-Length: 100000\r\n");
    let head = support::http::request(world.addr(), "POST", "/upload", &head);
    let mut stream = tokio::net::TcpStream::connect(world.addr())
        .await
        .expect("connected");
    stream.write_all(head.as_bytes()).await.expect("sent");
    stream
}

/// Its body is long, and only the devices of the owner may make the service wait for one.
#[tokio::test]
async fn who_has_no_credential_is_refused_before_the_body_and_keeps_no_picture_out() {
    let world = world().await;
    let forged = format!("Authorization: Bearer {}\r\n", token_of("nobody"));
    let mut strangers = vec![];
    for more in ["", &forged, "", &forged] {
        strangers.push(begun(&world, more).await);
    }
    uploaded(&world, "web", &png(2, 2, 100)).await;
    for stranger in &mut strangers {
        let answer = soon(support::http::head(stranger)).await;
        assert_eq!(answer.status, 401);
    }
    // Those of a device wait for the rest, and take the places there are.
    let known = format!("Authorization: Bearer {}\r\n", token_of("web"));
    let slow = [begun(&world, &known).await, begun(&world, &known).await];
    soon(async {
        while upload(&world, "web", &png(2, 2, 100)).await.status != 503 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    drop(slow);
    soon(async {
        while upload(&world, "web", &png(2, 2, 100)).await.status != 200 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

/// The credential of a device with the key of another is none, as at every door.
#[tokio::test]
async fn an_upload_takes_the_key_too() {
    let mut world = world().await;
    let bearer = format!("Authorization: Bearer {}\r\n", token_of("web"));
    let body = serde_json::json!({ "key": key_of("phone"), "bytes": "aaaa" }).to_string();
    let answer = ask_for(world.addr(), "/upload", &bearer, &body).await;
    assert_eq!(answer.status, 401);
    until_none(&mut world, "SELECT count(*) FROM uploads").await;
}

#[tokio::test]
async fn a_message_carries_as_many_of_the_largest_pictures_as_it_may() {
    let mut world = world().await;
    let mut web = world.client("web").await;
    let largest = png(2000, 1000, UPLOAD_BYTES_MAX);
    let over = png(2000, 1000, UPLOAD_BYTES_MAX + 1);
    assert_eq!(upload(&world, "web", &over).await.status, 413);
    let mut all = vec![];
    for _ in 0..ATTACHMENTS_MAX {
        all.push(uploaded(&world, "web", &largest).await);
    }
    // What the service adds for them has to fit too, and a refusal spends none.
    let long = "a".repeat(MESSAGE_TEXT_MAX - ATTACHMENTS_MAX);
    assert_eq!(
        web.ask(with(&long, all.clone())).await,
        rejected(Why::Invalid)
    );
    assert_eq!(web.ask(with(&long[1..], all.clone())).await, ACCEPTED);
    let page = web.page("ch_bento", None).await;
    let message = page.messages.last().expect("the message").clone();
    assert_eq!(message.text.as_str().chars().count(), MESSAGE_TEXT_MAX);
    let files = files_of(&mut web, &message.message_id).await;
    let shown: Vec<_> = files.iter().map(|f| &f.file_id.0).collect();
    let sent: Vec<_> = all.iter().map(|a| &a.attachment_id.0).collect();
    assert_eq!(shown, sent);
    until_none(&mut world, "SELECT count(*) FROM uploads").await;
}

/// All bots of a space may be told of one message at once, and each would hold its pictures until the engine took them.
#[tokio::test]
async fn the_pictures_of_few_messages_are_in_memory_at_once() {
    let world = world().await;
    let mut web = world.client("web").await;
    let picture = png(2, 2, 100);
    let one = uploaded(&world, "web", &picture).await;
    assert_eq!(web.ask(with("", vec![one])).await, ACCEPTED);
    assert_eq!(web.ask(post("ch_bento", "none")).await, ACCEPTED);
    let page = web.page("ch_bento", None).await;
    let id = |back: usize| page.messages[page.messages.len() - back].message_id.clone();
    let (has, none) = (id(2), id(1));
    let reports = world.reports();
    let first = reports.pictures(&has).await.expect("read");
    assert_eq!(first[..], [picture]);
    let second = reports.pictures(&has).await.expect("read");
    let soon_after = Duration::from_millis(300);
    let third = tokio::time::timeout(soon_after, reports.pictures(&has)).await;
    assert!(third.is_err(), "a third is in memory");
    // A message without any waits for nobody.
    let empty = tokio::time::timeout(soon_after, reports.pictures(&none)).await;
    assert!(empty.expect("no wait").expect("read").is_empty());
    drop(first);
    let third = soon(reports.pictures(&has)).await.expect("read");
    assert_eq!(third.len(), 1);
    drop((second, third));
}

#[tokio::test]
async fn the_pictures_that_a_removed_device_did_not_send_go_with_it() {
    let mut world = world().await;
    let mut web = world.client("web").await;
    let phone = world.client("phone").await;
    uploaded(&world, "phone", &png(2, 2, 100)).await;
    let own = uploaded(&world, "web", &png(2, 2, 100)).await;
    let state = web.state().await;
    let devices = state.devices.expect("a list");
    let of_phone = devices.iter().find(|d| d.name.as_str() == "phone");
    let client_id = of_phone.expect("the phone").client_id.clone();
    let remove = Command::RemoveDevice(RemoveDevice { client_id });
    assert!(matches!(web.ask(remove).await, Reply::DevicesRemoved(_)));
    drop(phone);
    let gone = upload(&world, "phone", &png(2, 2, 100)).await;
    support::device::assert_refused(&gone, 401, EntryRefusal::DeviceRemoved);
    world.stop().await;
    assert_eq!(world.count("SELECT count(*) FROM uploads"), 1);
    world.start().await;
    let mut web = world.client("web").await;
    assert_eq!(web.ask(with("", vec![own])).await, ACCEPTED);
}
