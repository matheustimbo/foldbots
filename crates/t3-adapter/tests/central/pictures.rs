//! A picture that a bot shows, from what it writes to the owner's device: through the central service, the node's
//! gate and the bot's own folder.

use client_contract::{
    Command, FileMissing, FileState, MessageFile, MessageFilesRead, ReadMessageFiles, Reply,
};
use serde_json::{Value, json};

use super::gate::{Raw, refused};
use super::{Lab, clean};
use crate::owner::device::{key_of, post, token_of};
use crate::owner::{Owner, Said, ch, soon};

fn png(mark: &str) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x02\0\0\0\x03\x08\x02\0\0\0".to_vec();
    png.extend(mark.as_bytes());
    png
}

/// The files of the last message of the bot, once none is on its way.
async fn files(owner: &mut Owner, bot: &str) -> Vec<MessageFile> {
    let channel = owner.channel(bot).await;
    let page = owner.client.page(&channel, None).await;
    let message = page.messages.last().expect("a message").message_id.clone();
    let read = Command::ReadMessageFiles(ReadMessageFiles {
        channel_id: ch(&channel),
        message_id: message,
    });
    soon(async {
        loop {
            let Reply::MessageFilesRead(MessageFilesRead { files, .. }) =
                owner.client.ask(read.clone()).await
            else {
                panic!("no files");
            };
            if files.iter().all(|file| file.state != FileState::Coming) {
                return files.to_vec();
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
}

#[tokio::test]
async fn a_picture_a_bot_shows_reaches_the_owners_device() {
    let lab = Lab::new().await;
    let bytes = png("of lia");
    std::fs::write(lab.at("lia-project/a b.png"), &bytes).expect("written");
    let (server, mut owner) = lab.at_work().await;
    // Its path is never told, not even while it is half written.
    lab.t3.say(1, "m1", "Olha: ![Um gráfico](a b", true);
    owner
        .until_reads_just("lia", &[Said::growing("Olha: ")])
        .await;
    let text = "Olha: ![Um gráfico](a b.png)\nBom?";
    lab.t3.say(1, "m1", text, true);
    let told = "Olha: Um gráfico\nBom?";
    owner.until_reads_just("lia", &[Said::growing(told)]).await;
    lab.t3.run(1, "completed");
    owner.until_reads_just("lia", &[Said::whole(told)]).await;

    let [file] = &files(&mut owner, "lia").await[..] else {
        panic!("one file")
    };
    assert_eq!((file.at, file.length), (6, 10));
    let picture = file.picture.as_ref().expect("a picture");
    assert_eq!((picture.width, picture.height), (2, 3));
    let bearer = format!("Authorization: Bearer {}\r\n", token_of("owner"));
    let body = json!({ "key": key_of("owner"), "fileId": file.file_id }).to_string();
    let answer = post(server.addr(), "/file", &bearer, &body).await;
    assert_eq!((answer.status, answer.body), (200, bytes));
    // Nor does an event say where it is.
    for frame in &owner.client.frames {
        let said = serde_json::to_string(frame).expect("json");
        assert!(!said.contains("a b"), "{said}");
    }
    let said = clean(server.stop().await);
    assert!(!said.contains("a b"), "{said}");
}

#[tokio::test]
async fn what_a_bot_may_not_show_is_said_to_be_so() {
    let lab = Lab::new().await;
    std::fs::write(lab.at("teo-project/of-teo.png"), png("of teo")).expect("written");
    std::fs::write(lab.at("lia-project/key.png"), "a key").expect("written");
    let (_server, mut owner) = lab.at_work().await;
    let theirs = lab.at("teo-project/of-teo.png");
    let text = format!(
        "![a]({}) ![b](none.png) ![c](key.png) ![d](data:image/png;base64,AAAA) `![e](f)`",
        theirs.display()
    );
    lab.t3.say(1, "m1", &text, false);
    lab.t3.run(1, "completed");
    let told = "a b c d `![e](f)`";
    owner.until_reads_just("lia", &[Said::whole(told)]).await;
    let why: Vec<_> = files(&mut owner, "lia").await;
    let why: Vec<_> = why.into_iter().map(|file| file.missing).collect();
    let expected = [
        FileMissing::Outside,
        FileMissing::NotFound,
        FileMissing::NotShown,
        FileMissing::NotShown,
    ];
    assert_eq!(why, expected.map(Some));
}

/// The end of a text that T3 Code said was whole changes when more of it comes, and it goes again.
#[tokio::test]
async fn a_text_that_grows_after_all_is_told_right() {
    let lab = Lab::new().await;
    std::fs::write(lab.at("lia-project/a.png"), png("")).expect("written");
    let (_server, mut owner) = lab.at_work().await;
    lab.t3.say(1, "m1", "Olha ![x](a", false);
    let half = [Said::growing("Olha ![x](a")];
    owner.until_reads_just("lia", &half).await;
    lab.t3.say(1, "m1", "Olha ![x](a.png)", false);
    lab.t3.run(1, "completed");
    let last = |read: &[Said]| read.last() == Some(&Said::whole("Olha x"));
    owner.until_reads("lia", last).await;
    let state = files(&mut owner, "lia").await[0].state.clone();
    assert_eq!(state, FileState::Ready);
}

/// Whoever holds the central service gets no file but one that a bot shows in its own message.
#[tokio::test]
async fn the_gate_gives_only_what_the_bot_shows() {
    let lab = Lab::new().await;
    for name in ["a.png", "b.png"] {
        std::fs::write(lab.at("lia-project").join(name), png(name)).expect("written");
    }
    let (_server, mut owner) = lab.at_work().await;
    lab.t3.say(1, "m1", "![x](a.png)", false);
    lab.t3.run(1, "completed");
    owner.until_reads_just("lia", &[Said::whole("x")]).await;
    // Someone at T3 Code wrote these there, and an instance of the owner's own.
    let thread = lab.t3.thread();
    let says = |id: &str, role: &str, run: Value| {
        json!({
            "id": id, "threadId": thread, "runId": run, "role": role, "text": "![x](b.png)",
            "createdBy": "user", "creationSource": "web", "attachments": [], "streaming": false
        })
    };
    lab.t3
        .tell("message.updated", says("of-user", "user", json!("run-1")));
    lab.t3
        .tell("message.updated", says("of-none", "assistant", json!(null)));
    let mut raw = Raw::open(&lab).await;
    let ask = |message: &str, path: &str| json!({ "threadId": thread, "messageId": message, "path": path });
    let shown = raw.answer("foldbots.file", ask("m1", "a.png")).await;
    assert!(shown.expect("the picture")["bytes"].is_string());
    for (message, path) in [
        ("m1", "b.png"),
        ("m1", "./a.png"),
        ("m1", "/etc/passwd"),
        ("m1", ""),
        ("m2", "a.png"),
        ("of-user", "b.png"),
        ("of-none", "b.png"),
    ] {
        let answer = raw.answer("foldbots.file", ask(message, path)).await;
        assert_eq!(answer, refused(), "{message} {path}");
    }
    let mut owners = ask("m1", "a.png");
    owners["threadId"] = json!("owners-thread");
    let mut more = ask("m1", "a.png");
    more["folder"] = json!("/");
    for payload in [owners, more, json!({})] {
        assert_eq!(raw.answer("foldbots.file", payload).await, refused());
    }
    lab.t3.foreign(2, "completed", "claudeAgent");
    let of_theirs = says("of-theirs", "assistant", json!("run-2"));
    lab.t3.tell("message.updated", of_theirs);
    let answer = raw.answer("foldbots.file", ask("of-theirs", "b.png")).await;
    assert_eq!(answer, Err(json!("FoldbotsGateNoAnswer")));
}
