//! What one program can use up of the node service by what it asks of the gate. Each of it has an end, and at
//! that end a bot can still be stopped.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::SinkExt;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UnixStream};
use tokio_tungstenite::tungstenite::Message;

use super::gate::{Raw, message, refused, thread};
use super::t3::Thread;
use super::{Lab, file, instance};
use crate::owner::soon;

const COMMAND: &str = "orchestration.dispatchCommand";
const READ: &str = "orchestration.getThreadProjection";

/// A bot's thread in which its turn runs, and the program that made it.
async fn at_work() -> (Lab, Raw) {
    let lab = Lab::new().await;
    lab.t3.state().projects = vec![
        json!({ "id": "of-lia", "title": "y", "workspaceRoot": lab.at("lia-project"), "deletedAt": null }),
    ];
    let mut raw = Raw::open(&lab).await;
    let made = raw.commands("thread.create", thread("of-lia", "lia")).await;
    made.expect("a thread");
    lab.t3.foreign(1, "running", &instance("lia"));
    (lab, raw)
}

/// A message of 1.9 MB, just short of the longest that is heard.
fn long(id: &str) -> Value {
    let mut long = message(&"a".repeat(1_900_000));
    long["type"] = json!("message.dispatch");
    long["threadId"] = json!("foldbots-t");
    long["commandId"] = json!(id);
    long
}

fn stop() -> Value {
    json!({
        "type": "run.interrupt", "threadId": "foldbots-t", "commandId": "foldbots-end", "runId": "run-1"
    })
}

async fn is_stopped(lab: &Lab) {
    lab.t3
        .until(|state| state.done.iter().any(|c| c["type"] == "run.interrupt"))
        .await;
}

fn no_answer() -> Value {
    json!("FoldbotsGateNoAnswer")
}

/// Long messages that wait behind one without an answer: so many are kept, over all callers, and the others are
/// told to come again. The stop passes them, on the same connection too.
#[tokio::test(flavor = "multi_thread")]
async fn messages_that_wait_have_a_bound_and_a_stop_passes_them() {
    let (lab, mut raw) = at_work().await;
    lab.t3.hold("message.dispatch", false);
    for n in 0..60 {
        raw.asks(COMMAND, long(&format!("foldbots-long-{n}"))).await;
    }
    let end = raw.asks(COMMAND, stop()).await;
    let (mut refused, mut stopped) = (0, false);
    // 32 MiB of them are kept.
    while refused < 60 - 17 || !stopped {
        let exit = raw.hears().await.expect("an answer");
        if exit["requestId"] == *end {
            assert_eq!(exit["exit"]["_tag"], "Success", "{exit}");
            stopped = true;
        } else {
            assert_eq!(exit["exit"]["cause"][0]["error"]["_tag"], no_answer());
            refused += 1;
        }
    }
    is_stopped(&lab).await;

    // Another caller has no room of its own, and what is short needs none.
    let mut other = Raw::open(&lab).await;
    let told = other.answer(COMMAND, long("foldbots-other")).await;
    assert_eq!(told, Err(no_answer()));
    let title = json!({ "commandId": "foldbots-title", "title": "x" });
    let set = other.commands("thread.metadata.update", title).await;
    set.expect("a short one");

    // The room is there again once they are gone.
    raw.socket.close(None).await.expect("closed");
    lab.t3.until(|state| state.holds).await;
    lab.t3.does_held();
    lab.t3.answers_held();
    let mut tries = 0;
    soon(async {
        while let Err(why) = other
            .answer(COMMAND, long(&format!("foldbots-again-{tries}")))
            .await
        {
            assert_eq!(why, no_answer());
            tries += 1;
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
}

/// Answers that their caller does not take: T3 Code is asked for no more once some 64 MiB wait. The stop goes on
/// the same connection all the same, and one that takes nothing for 30 s loses its connection to the others.
#[tokio::test(flavor = "multi_thread")]
async fn answers_that_nobody_takes_have_a_bound_and_hold_up_no_stop() {
    let (lab, mut raw) = at_work().await;
    let big = json!({
        "id": "big", "threadId": "foldbots-t", "role": "user", "text": "a".repeat(4 << 20)
    });
    lab.t3.tell("message.updated", big);
    let read = json!({ "threadId": "foldbots-t", "fields": [] });
    let before = lab.t3.state().reads;
    for _ in 0..60 {
        raw.asks(READ, read.clone()).await;
    }
    tokio::time::sleep(Duration::from_secs(5)).await;
    let asked = lab.t3.state().reads - before;
    // 15 wait, 8 more are on their way, and one is in the socket.
    assert!((8..=25).contains(&asked), "{asked} were asked for");
    raw.asks(COMMAND, stop()).await;
    is_stopped(&lab).await;

    let mut other = Raw::open(&lab).await;
    let waits = other.asks(READ, read.clone()).await;
    let exit = tokio::time::timeout(Duration::from_secs(60), other.hears()).await;
    let exit = exit.expect("in time").expect("an answer");
    assert_eq!(
        (&exit["requestId"], &exit["exit"]["_tag"]),
        (&json!(waits), &json!("Success"))
    );
    let mut heard = 0;
    while raw.hears().await.is_some() {
        heard += 1;
    }
    assert!(heard < 60, "it was not let go");

    // Whoever takes them gets each.
    for _ in 0..30 {
        other.asks(READ, read.clone()).await;
    }
    for _ in 0..30 {
        let exit = other.hears().await.expect("an answer");
        assert_eq!(exit["exit"]["_tag"], "Success");
    }
}

/// A stream whose caller says of no part that it took it: T3 Code is asked for no more once 32 MiB are held, and
/// nothing of it is lost.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_held_of_a_stream_has_a_bound() {
    let (lab, mut raw) = at_work().await;
    let follow = json!({ "threadId": "foldbots-t" });
    let id = raw.asks("orchestration.subscribeThread", follow).await;
    raw.hears().await.expect("how the thread is");
    let before = lab.t3.state().acks;
    let text = "a".repeat(4 << 20);
    for n in 0..14 {
        let said = json!({
            "id": format!("m{n}"), "threadId": "foldbots-t", "role": "user", "text": text
        });
        lab.t3.tell("message.updated", said);
    }
    tokio::time::sleep(Duration::from_secs(3)).await;
    let taken = lab.t3.state().acks - before;
    assert!((1..=9).contains(&taken), "{taken} were taken");
    let mut heard = 0;
    while heard < 14 {
        raw.says(json!({ "_tag": "Ack", "requestId": id })).await;
        let part = raw.hears().await.expect("more");
        heard += part["values"].as_array().expect("changes").len();
    }
    assert_eq!(heard, 14);
}

/// A caller that writes a long message while a long answer comes: neither waits for the other.
#[tokio::test(flavor = "multi_thread")]
async fn the_gate_hears_while_its_answer_is_not_taken() {
    let (lab, mut raw) = at_work().await;
    let big = json!({
        "id": "big", "threadId": "foldbots-t", "role": "user", "text": "a".repeat(4 << 20)
    });
    lab.t3.tell("message.updated", big);
    let read = json!({ "threadId": "foldbots-t", "fields": [] });
    raw.asks(READ, read).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let writes = tokio::time::timeout(
        Duration::from_secs(10),
        raw.asks(COMMAND, long("foldbots-m")),
    );
    writes.await.expect("it is heard");
    lab.t3
        .until(|state| state.done.iter().any(|c| c["type"] == "message.dispatch"))
        .await;
}

/// In front of the stand-in: a list of projects is never answered, and all else goes on.
async fn no_projects_from(to: u16, asked: Arc<AtomicUsize>) -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("a port");
    let port = listener.local_addr().expect("an address").port();
    tokio::spawn(async move {
        while let Ok((mut from, _)) = listener.accept().await {
            let asked = asked.clone();
            tokio::spawn(async move {
                let mut head = vec![0; 4096];
                let n = from.read(&mut head).await.unwrap_or(0);
                if head[..n].starts_with(b"GET /api/projects") {
                    asked.fetch_add(1, Ordering::SeqCst);
                    let _ = from.read(&mut head).await;
                    return;
                }
                let there = TcpStream::connect(("127.0.0.1", to)).await;
                let mut there = there.expect("the stand-in");
                there.write_all(&head[..n]).await.expect("sent");
                let _ = tokio::io::copy_bidirectional(&mut from, &mut there).await;
            });
        }
    });
    port
}

/// The list of projects takes a connection of its own to T3 Code. So a few are asked for at once, and the others
/// wait. A stop asks for none.
#[tokio::test(flavor = "multi_thread")]
async fn few_lists_of_projects_are_asked_for_at_once() {
    let (mut lab, raw) = at_work().await;
    drop(raw);
    let asked = Arc::new(AtomicUsize::new(0));
    let port = no_projects_from(lab.t3.port, asked.clone()).await;
    lab.gate = None;
    let text = std::fs::read_to_string(lab.at("node.json")).expect("the node's file");
    let mut node: Value = serde_json::from_str(&text).expect("JSON");
    node["engine"]["endpoint"] = json!(format!("http://127.0.0.1:{port}"));
    file(&lab.at("node.json"), &node.to_string(), 0o600);
    lab.opens_the_gate().await;
    let mut callers = Vec::new();
    for _ in 0..4 {
        let mut raw = Raw::open(&lab).await;
        for _ in 0..200 {
            raw.asks("foldbots.projects", json!({})).await;
        }
        callers.push(raw);
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(asked.load(Ordering::SeqCst), 4);
    let stopped = callers[0].answer(COMMAND, stop()).await;
    stopped.expect("it stops");
}

/// A caller that left with a command under way still has its place, since its connection to T3 Code goes on. Else
/// one that comes and goes would have as many of those as it likes.
#[tokio::test]
async fn a_caller_that_left_keeps_its_place_until_its_command_is_over() {
    let (lab, mut raw) = at_work().await;
    lab.t3.hold("message.dispatch", false);
    let mut first = message("oi");
    first["type"] = json!("message.dispatch");
    first["threadId"] = json!("foldbots-t");
    first["commandId"] = json!("foldbots-first");
    raw.asks(COMMAND, first).await;
    lab.t3.until(|state| state.holds).await;
    raw.socket.close(None).await.expect("closed");
    drop(raw);
    let mut open = Vec::new();
    for _ in 0..7 {
        let mut raw = Raw::open(&lab).await;
        let heard = raw.answer("foldbots.environment", json!({})).await;
        heard.expect("heard");
        open.push(raw);
    }
    let knocks = async || {
        let stream = UnixStream::connect(lab.at("run/.gate/t3.sock")).await;
        soon(tokio_tungstenite::client_async(
            "ws://gate/",
            stream.expect("taken"),
        ))
        .await
        .is_ok()
    };
    assert!(!knocks().await, "an eighth is heard");
    lab.t3.does_held();
    lab.t3.answers_held();
    soon(async {
        while !knocks().await {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
}

/// Someone changed in T3 Code which program the instance of a bot starts. Nothing begins there until the node
/// registered the bot again, and what runs still stops.
#[tokio::test]
async fn nothing_begins_on_a_bots_instance_that_starts_another_program() {
    let (lab, mut raw) = at_work().await;
    let own = lab.t3.state().instances[&instance("lia")].clone();
    lab.t3.state().instances[&instance("lia")]["config"]["binaryPath"] =
        json!("/usr/local/bin/claude");
    let mode = json!({ "runtimeMode": "full-access" });
    let request = json!({ "requestId": "q", "decision": "accept" });
    for (kind, over) in [
        ("message.dispatch", message("oi")),
        ("thread.runtime-mode.set", mode),
        ("queue.resume", json!({})),
        ("runtime-request.respond", request),
    ] {
        assert_eq!(raw.commands(kind, over).await, refused(), "{kind}");
        assert!(lab.t3.done(kind).is_empty(), "{kind}");
    }
    let stopped = raw.answer(COMMAND, stop()).await;
    stopped.expect("it stops");
    lab.t3.state().instances[&instance("lia")] = own;
    let sent = raw.commands("message.dispatch", message("oi")).await;
    sent.expect("its own again");
}

/// A bot's instance counts only as the node made it: what else it holds can change what runs there. How it looks
/// cannot.
#[tokio::test]
async fn an_instance_with_more_than_the_node_gave_it_is_no_bots() {
    let (lab, mut raw) = at_work().await;
    let own = lab.t3.state().instances[&instance("lia")].clone();
    let mut sends = 0;
    for (field, value, passes) in [
        (
            "/environment",
            json!([{ "name": "LD_PRELOAD", "value": "/x" }]),
            false,
        ),
        ("/driver", json!("codex"), false),
        ("/config/homePath", json!("/x"), false),
        ("/config/launchArgs", json!("--x"), false),
        ("/somethingNew", json!(1), false),
        ("/environment", json!([]), true),
        ("/config/homePath", json!(""), true),
        ("/accentColor", json!("#112233"), true),
        ("/displayName", json!("Lia"), true),
    ] {
        let mut changed = own.clone();
        let (at, name) = field.rsplit_once('/').expect("a path");
        changed.pointer_mut(at).expect("it is there")[name] = value;
        lab.t3.state().instances[&instance("lia")] = changed;
        let shown = raw.answer("server.getSettings", json!({})).await;
        let shown = &shown.expect("read")["providerInstances"][instance("lia")];
        // The connector goes by this, and says that the instance is not the bot's own.
        assert_eq!(shown["config"]["binaryPath"].is_string(), passes, "{field}");
        sends += 1;
        let mut words = message("oi");
        words["messageId"] = json!(format!("foldbots-m{sends}"));
        let sent = raw.commands("message.dispatch", words).await;
        assert_eq!(sent.is_ok(), passes, "{field}: {sent:?}");
    }
}

/// What a command names need not be what the thread is on.
#[tokio::test]
async fn nothing_names_a_bots_instance_that_starts_another_program() {
    let (lab, mut raw) = at_work().await;
    lab.t3.state().instances[&instance("teo")]["config"]["binaryPath"] =
        json!("/usr/local/bin/claude");
    lab.t3.state().projects.push(
        json!({ "id": "of-teo", "title": "x", "workspaceRoot": lab.at("teo-project"), "deletedAt": null }),
    );
    let of = json!({ "instanceId": instance("teo"), "model": "lab-model" });
    let mut to_teo = message("oi");
    to_teo["modelSelection"] = of.clone();
    let mut made = thread("of-teo", "teo");
    made["threadId"] = json!("foldbots-t2");
    for (kind, over) in [
        ("message.dispatch", to_teo),
        (
            "thread.model-selection.set",
            json!({ "modelSelection": of }),
        ),
        ("thread.create", made),
    ] {
        let before = lab.t3.done(kind).len();
        assert_eq!(raw.commands(kind, over).await, refused(), "{kind}");
        assert_eq!(lab.t3.done(kind).len(), before, "{kind}");
    }
    let project = json!({
        "type": "project.create", "commandId": "foldbots-p1", "projectId": "foldbots-p",
        "title": "x", "workspaceRoot": lab.at("teo-project"),
        "createWorkspaceRootIfMissing": false, "defaultModelSelection": of
    });
    assert_eq!(raw.answer("projects.mutate", project).await, refused());
}

/// Asks this and takes it back at once, many times.
async fn asks_and_takes_back(raw: &mut Raw, tag: &str, payload: impl Fn(usize) -> Value) {
    for n in 0..300 {
        let id = raw.asks(tag, payload(n)).await;
        // It goes on its way first.
        if n % 20 == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        raw.says(json!({ "_tag": "Interrupt", "requestId": id }))
            .await;
        raw.hears().await.expect("its end");
    }
}

/// What a caller takes back T3 Code still works at, so it counts until T3 Code is done or has had its time.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_taken_back_keeps_its_room() {
    let title = |n: usize| {
        json!({
            "type": "thread.metadata.update", "threadId": "foldbots-t",
            "commandId": format!("foldbots-n{n}"), "title": "x"
        })
    };
    let archive = |n: usize| {
        json!({
            "type": "thread.archive", "threadId": format!("foldbots-t{n}"),
            "commandId": format!("foldbots-n{n}")
        })
    };
    let read = |_| json!({ "threadId": "foldbots-t", "fields": [] });
    let settings = |_| json!({});
    let stop = |n: usize| {
        json!({
            "type": "thread.stop", "threadId": "foldbots-t", "commandId": format!("foldbots-n{n}")
        })
    };
    type Asked<'a> = &'a dyn Fn(usize) -> Value;
    let cases: [(&'static str, &str, Asked, usize); 5] = [
        (READ, READ, &read, 8),
        // The look before a command reads too.
        (READ, COMMAND, &archive, 8),
        ("server.getSettings", "server.getSettings", &settings, 8),
        ("thread.metadata.update", COMMAND, &title, 64),
        // Of one thread. The stops of the others go on.
        ("thread.stop", COMMAND, &stop, 8),
    ];
    for (mute, tag, payload, most) in cases {
        let (lab, mut raw) = at_work().await;
        lab.t3.state().mute = vec![mute];
        asks_and_takes_back(&mut raw, tag, payload).await;
        let came = lab.t3.state().muted;
        assert!((1..=most).contains(&came), "{came} of {mute} by {tag}");
        let mut end = self::stop();
        if mute == "thread.stop" {
            // It is refused by T3 Code, for there is no such thread. That it answers is what counts.
            end["threadId"] = json!("foldbots-other");
            let told = raw.answer(COMMAND, end).await;
            assert_eq!(told, Err(json!("OrchestrationV2DispatchCommandError")));
        } else {
            raw.answer(COMMAND, end).await.expect("it stops");
        }
    }
}

/// So many follow one thread, and so many all of them.
#[tokio::test(flavor = "multi_thread")]
async fn streams_have_a_bound_for_a_thread_and_for_all() {
    let (lab, mut raw) = at_work().await;
    let follow = "orchestration.subscribeThread";
    for _ in 0..4 {
        raw.asks(follow, json!({ "threadId": "foldbots-t" })).await;
        assert_eq!(raw.hears().await.expect("the thread")["_tag"], "Chunk");
    }
    let fifth = raw
        .answer(follow, json!({ "threadId": "foldbots-t" }))
        .await;
    assert_eq!(fifth, Err(no_answer()));
    // One that ends makes room.
    raw.says(json!({ "_tag": "Interrupt", "requestId": "2" }))
        .await;
    raw.hears().await.expect("its end");
    soon(async {
        loop {
            raw.asks(follow, json!({ "threadId": "foldbots-t" })).await;
            if raw.hears().await.expect("an answer")["_tag"] == "Chunk" {
                break;
            }
        }
    })
    .await;

    for n in 0..600 {
        let id = match n {
            0..500 => format!("foldbots-a{n}"),
            _ => format!("foldbots-b{}", n - 500),
        };
        let mut made = Thread::default();
        made.about = lab.t3.state().threads["foldbots-t"].about.clone();
        made.about["id"] = json!(id);
        lab.t3.state().threads.insert(id, made);
    }
    let mut other = Raw::open(&lab).await;
    for n in 0..500 {
        let of = json!({ "threadId": format!("foldbots-a{n}") });
        raw.asks(follow, of).await;
        if n < 100 {
            let of = json!({ "threadId": format!("foldbots-b{n}") });
            other.asks(follow, of).await;
        }
    }
    // 604 were asked for.
    let mut refused = 0;
    let mut opened = 4;
    while refused + opened < 604 {
        let told = tokio::select! {
            told = raw.hears() => told,
            told = other.hears() => told,
        };
        let exit = told.expect("an answer");
        if exit["_tag"] == "Chunk" {
            opened += 1;
            continue;
        }
        assert_eq!(exit["exit"]["cause"][0]["error"]["_tag"], no_answer());
        refused += 1;
    }
    assert_eq!((opened, refused), (384, 220));
}

/// One connection with every stream it can get still has room for its calls, a stop first of all.
#[tokio::test]
async fn a_stop_passes_when_every_stream_is_taken() {
    let (lab, mut raw) = at_work().await;
    for n in 0..150 {
        let id = format!("foldbots-s{n}");
        let mut made = Thread::default();
        made.about = lab.t3.state().threads["foldbots-t"].about.clone();
        made.about["id"] = json!(id);
        lab.t3.state().threads.insert(id, made);
    }
    let follow = "orchestration.subscribeThread";
    let mut opened = 0;
    loop {
        let of = json!({ "threadId": format!("foldbots-s{}", opened / 4) });
        raw.asks(follow, of).await;
        let told = raw.hears().await.expect("the connection is open");
        if told["_tag"] != "Chunk" {
            break;
        }
        opened += 1;
    }
    assert!(opened > 300, "{opened} are too few for the owner's bots");
    let stop = json!({ "runId": "run-1" });
    let stopped = raw.commands("run.interrupt", stop).await;
    stopped.expect("the stop passes");
    assert_eq!(lab.t3.done("run.interrupt").len(), 1);
}

/// A caller that asks, takes it back and takes no end of it: with so many ends for it, its connection goes.
#[tokio::test]
async fn a_caller_that_takes_nothing_cannot_pile_up_ends() {
    let (lab, mut raw) = at_work().await;
    let big = json!({
        "id": "big", "threadId": "foldbots-t", "role": "user", "text": "a".repeat(4 << 20)
    });
    lab.t3.tell("message.updated", big);
    raw.asks(READ, json!({ "threadId": "foldbots-t", "fields": [] }))
        .await;
    lab.t3.until(|state| state.reads > 0).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    // Each asks and takes it back, and none takes the end of it.
    let over = async {
        for n in 0..100_000 {
            let id = format!("x{n}");
            let ask = json!({
                "_tag": "Request", "id": id, "tag": "orchestration.subscribeThread",
                "payload": { "threadId": "foldbots-none" }
            });
            let back = json!({ "_tag": "Interrupt", "requestId": id });
            for frame in [ask, back] {
                if raw
                    .socket
                    .send(Message::text(frame.to_string()))
                    .await
                    .is_err()
                {
                    return true;
                }
            }
        }
        false
    };
    assert!(soon(over).await, "it goes on without an end");
}
