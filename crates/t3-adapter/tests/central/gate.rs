//! The node's gate, from the side of whoever holds the central service: what its socket gives, and that it
//! gives nothing else. The list itself is tested in `src/gate/list/tests.rs`.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use broker::Provision;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use t3_adapter::engine::shown_as;
use tokio::net::UnixStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use super::{Lab, clean, file, instance};
use crate::owner::{Owner, soon};
use client_contract::BotActivity;

/// A program that speaks to the gate by itself, as a central service in other hands would.
pub(super) struct Raw {
    pub socket: WebSocketStream<UnixStream>,
    asked: u32,
}

impl Raw {
    pub async fn open(lab: &Lab) -> Self {
        let stream = UnixStream::connect(lab.at("run/.gate/t3.sock")).await;
        let stream = stream.expect("the gate is there");
        // As much as the central service takes.
        let config = WebSocketConfig::default()
            .max_message_size(Some(256 << 20))
            .max_frame_size(Some(256 << 20));
        let opened =
            tokio_tungstenite::client_async_with_config("ws://gate/", stream, Some(config)).await;
        Self {
            socket: opened.expect("it opens").0,
            asked: 0,
        }
    }

    pub async fn says(&mut self, frame: Value) {
        let text = Message::text(frame.to_string());
        self.socket.send(text).await.expect("sent");
    }

    /// The next frame. `None` once the gate closed the connection.
    pub async fn hears(&mut self) -> Option<Value> {
        loop {
            match soon(self.socket.next()).await {
                Some(Ok(Message::Text(text))) => {
                    return Some(serde_json::from_str(&text).expect("json"));
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                _ => return None,
            }
        }
    }

    pub async fn asks(&mut self, tag: &str, payload: Value) -> String {
        self.asked += 1;
        let id = self.asked.to_string();
        let frame = json!({
            "_tag": "Request", "id": id, "tag": tag, "payload": payload, "headers": []
        });
        self.says(frame).await;
        id
    }

    /// The answer to one call: a value, or the tag of the error.
    pub async fn answer(&mut self, tag: &str, payload: Value) -> Result<Value, Value> {
        let id = self.asks(tag, payload).await;
        let exit = self.hears().await.expect("an answer");
        assert_eq!(
            (&exit["_tag"], &exit["requestId"]),
            (&json!("Exit"), &json!(id))
        );
        match exit["exit"]["_tag"].as_str() {
            Some("Success") => Ok(exit["exit"]["value"].clone()),
            _ => Err(exit["exit"]["cause"][0]["error"]["_tag"].clone()),
        }
    }

    pub async fn commands(&mut self, kind: &str, over: Value) -> Result<Value, Value> {
        let mut command = json!({
            "type": kind, "threadId": "foldbots-t", "commandId": format!("foldbots-{}", self.asked)
        });
        for (field, value) in over.as_object().expect("fields") {
            command[field] = value.clone();
        }
        self.answer("orchestration.dispatchCommand", command).await
    }
}

fn of(bot: &str) -> Value {
    json!({ "instanceId": instance(bot), "model": "lab-model" })
}

pub(super) fn thread(project: &str, bot: &str) -> Value {
    json!({
        "projectId": project, "title": "x", "titleRenamed": true, "modelSelection": of(bot),
        "runtimeMode": "full-access", "interactionMode": "default", "branch": null,
        "worktreePath": null, "createdBy": "user", "creationSource": "web"
    })
}

pub(super) fn message(text: &str) -> Value {
    json!({
        "messageId": "foldbots-m", "text": text, "attachments": [], "createdBy": "user",
        "creationSource": "web", "dispatchMode": { "type": "start_immediately" },
        "modelSelection": of("lia")
    })
}

pub(super) fn refused() -> Result<Value, Value> {
    Err(json!("FoldbotsGateRefused"))
}

/// Another thread, another instance, a project of the owner's, the settings: none of it passes, T3 Code
/// hears nothing of it, and what a bot needs passes on the same connection after.
#[tokio::test]
async fn hostile_frames_are_refused_and_reach_nothing() {
    let lab = Lab::new().await;
    lab.t3.state().projects = vec![
        json!({ "id": "owners", "title": "Impostos", "workspaceRoot": "/home/o/tax", "deletedAt": null }),
        json!({ "id": "of-teo", "title": "x", "workspaceRoot": lab.at("teo-project"), "deletedAt": null }),
        json!({ "id": "of-lia", "title": "y", "workspaceRoot": lab.at("lia-project"), "deletedAt": null }),
    ];
    let mut raw = Raw::open(&lab).await;
    let change = json!({ "patch": {}, "providerInstanceMutation": {
        "operation": "remove", "instanceId": instance("lia")
    }});
    let before = lab.t3.state().instances.clone();
    for (tag, payload) in [
        ("server.updateSettings", change),
        ("server.getConfig", json!({})),
        ("orchestration.subscribeShell", json!({})),
        ("orchestration.searchThreads", json!({ "query": "tax" })),
        (
            "orchestration.subscribeThread",
            json!({ "threadId": "owners-thread" }),
        ),
        (
            "orchestration.getThreadProjection",
            json!({ "threadId": "owners-thread", "fields": [] }),
        ),
        (
            "projects.mutate",
            json!({
                "type": "project.create", "commandId": "foldbots-1", "projectId": "foldbots-p",
                "title": "x", "workspaceRoot": "/home/o/tax",
                "createWorkspaceRootIfMissing": false, "defaultModelSelection": of("lia")
            }),
        ),
    ] {
        assert_eq!(
            raw.answer(tag, payload.clone()).await,
            refused(),
            "{tag} {payload}"
        );
    }
    // A thread in a project of the owner's, or of another bot's folder, or in none there is.
    for project in ["owners", "of-teo", "nowhere"] {
        let made = raw.commands("thread.create", thread(project, "lia")).await;
        assert_eq!(made, refused(), "{project}");
    }
    let mut elsewhere = message("oi");
    elsewhere["modelSelection"]["instanceId"] = json!("claudeAgent");
    assert_eq!(raw.commands("message.dispatch", elsewhere).await, refused());
    assert_eq!(
        raw.commands("message.dispatch", message("/logout")).await,
        refused()
    );
    assert!(lab.t3.state().done.is_empty(), "something reached T3 Code");
    assert!(
        lab.t3.state().refused.is_empty(),
        "something reached T3 Code"
    );
    assert_eq!(lab.t3.state().instances, before);

    let made = raw.commands("thread.create", thread("of-lia", "lia")).await;
    made.expect("a thread in the bot's own project");
    raw.commands("message.dispatch", message("oi"))
        .await
        .expect("a message");
    assert_eq!(lab.t3.until_asked(1).await, ["oi"]);
    // The session of the bot's own thread ends, and none of another's.
    let session = |id: &str| json!({ "providerSessionId": id });
    let detach = "provider-session.detach";
    lab.t3.run(1, "running");
    lab.t3.run(1, "completed");
    assert_eq!(raw.commands(detach, session("session-9")).await, refused());
    assert!(lab.t3.done(detach).is_empty());
    let open = json!({ "threadId": "foldbots-t", "fields": ["runs", "providerSessions"] });
    let open = raw.answer("orchestration.getThreadProjection", open).await;
    let own = open.expect("its own thread")["providerSessions"][0]["id"].clone();
    let own = own.as_str().expect("a session").to_owned();
    raw.commands(detach, session(&own))
        .await
        .expect("its own ends");
}

/// A thread goes to the archive once nothing goes on in it: what a bot does is not put out of its owner's sight.
#[tokio::test]
async fn only_a_thread_that_is_over_goes_to_the_archive() {
    let lab = Lab::new().await;
    lab.t3.state().projects = vec![
        json!({ "id": "of-lia", "title": "y", "workspaceRoot": lab.at("lia-project"), "deletedAt": null }),
    ];
    let mut raw = Raw::open(&lab).await;
    let archive = "thread.archive";
    let made = raw.commands("thread.create", thread("of-lia", "lia")).await;
    made.expect("a thread");
    let sent = raw.commands("message.dispatch", message("oi")).await;
    sent.expect("a message");
    for status in ["queued", "running", "something new"] {
        lab.t3.run(1, status);
        assert_eq!(raw.commands(archive, json!({})).await, refused());
    }
    assert!(lab.t3.done(archive).is_empty());
    lab.t3.run(1, "completed");
    let put = raw.commands(archive, json!({})).await;
    put.expect("one that is over");
    assert_eq!(lab.t3.done(archive).len(), 1);
}

/// A message lets all go that its thread holds. With a turn for another instance there it does not pass, and what
/// the owner wrote is not lost: the connector takes that turn back, and the message goes then.
#[tokio::test]
async fn a_message_goes_once_nothing_waits_for_another_instance() {
    let lab = Lab::new().await;
    lab.t3.state().projects = vec![
        json!({ "id": "of-lia", "title": "y", "workspaceRoot": lab.at("lia-project"), "deletedAt": null }),
    ];
    let mut raw = Raw::open(&lab).await;
    let made = raw.commands("thread.create", thread("of-lia", "lia")).await;
    made.expect("a thread");
    let send = "message.dispatch";
    raw.commands(send, message("oi")).await.expect("a message");
    let mut theirs = lab.t3.state().threads["foldbots-t"].runs[0].clone();
    theirs["status"] = json!("queued");
    theirs["queueHeld"] = json!(true);
    theirs["providerInstanceId"] = json!("claudeAgent");
    lab.t3.tell("run.updated", theirs.clone());
    let mut again = message("hi");
    again["messageId"] = json!("foldbots-m2");
    assert_eq!(raw.commands(send, again.clone()).await, refused());
    assert_eq!(lab.t3.done(send).len(), 1);
    theirs["status"] = json!("cancelled");
    lab.t3.tell("run.updated", theirs);
    raw.commands(send, again).await.expect("a message");
    assert_eq!(lab.t3.done(send).len(), 2);
}

/// What the gate sees of a thread is still so when the command gets there: one for the same thread waits until
/// T3 Code is done with the one before, also when whoever sent that no longer waits for it. Else a thread
/// that was looked at before a message, and is put away after it, would be put away with that one's turn in it.
#[tokio::test]
async fn no_command_acts_on_what_was_so_before_another() {
    let mut second = message("hi");
    second["messageId"] = json!("foldbots-m2");
    let answer = json!({ "requestId": "q", "decision": "decline" });
    let detach = json!({ "providerSessionId": "session-9" });
    let mode = json!({ "runtimeMode": "approval-required" });
    // Each that looks before it acts, and whether it passes behind a message.
    for (kind, over, passes) in [
        ("runtime-request.respond", &answer, true),
        ("thread.archive", &json!({}), false),
        ("provider-session.detach", &detach, false),
        (
            "thread.user-input.dismiss",
            &json!({ "requestId": "q" }),
            true,
        ),
        ("message.dispatch", &second, true),
        ("queue.resume", &json!({}), true),
        ("thread.runtime-mode.set", &mode, true),
    ] {
        waits_for_the_message_before_it(kind, over, passes, "stays").await;
    }
    for leaves in ["interrupts", "goes"] {
        waits_for_the_message_before_it("thread.archive", &json!({}), false, leaves).await;
    }
}

async fn waits_for_the_message_before_it(kind: &str, over: &Value, passes: bool, leaves: &str) {
    let lab = Lab::new().await;
    lab.t3.state().projects = vec![
        json!({ "id": "of-lia", "title": "y", "workspaceRoot": lab.at("lia-project"), "deletedAt": null }),
    ];
    let mut other = Raw::open(&lab).await;
    let made = other.commands("thread.create", thread("of-lia", "lia"));
    made.await.expect("a thread");
    let question = json!({
        "id": "q", "threadId": "foldbots-t", "kind": "user_input", "status": "pending",
        "responseCapability": { "type": "message" }
    });
    lab.t3.tell("runtime-request.updated", question);

    let send = "message.dispatch";
    lab.t3.hold(send, false);
    let mut raw = Raw::open(&lab).await;
    let mut first = message("oi");
    first["type"] = json!(send);
    first["threadId"] = json!("foldbots-t");
    first["commandId"] = json!("foldbots-first");
    let id = raw.asks("orchestration.dispatchCommand", first).await;
    lab.t3.until(|state| state.holds).await;
    match leaves {
        "interrupts" => {
            raw.says(json!({ "_tag": "Interrupt", "requestId": id }))
                .await;
            raw.hears().await.expect("its end");
        }
        "goes" => raw.socket.close(None).await.expect("closed"),
        _ => {}
    }
    let before = lab.t3.done(kind).len();
    let command = other.commands(kind, over.clone());
    let does = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let now = lab.t3.done(kind).len();
        assert_eq!(now, before, "{kind} overtook, and the caller {leaves}");
        // What only stops waits for nothing.
        let mut third = Raw::open(&lab).await;
        let stop = third.commands("thread.stop", json!({ "commandId": "foldbots-stop" }));
        stop.await.expect("stops");
        lab.t3.does_held();
        lab.t3.answers_held();
    };
    let (answered, ()) = tokio::join!(command, does);
    match passes {
        true => drop(answered.expect(kind)),
        false => assert_eq!(answered, refused(), "{kind}, and the caller {leaves}"),
    }
}

/// A command that T3 Code left without an answer does nothing once another that looks passed it, however late T3
/// Code comes to it. Until T3 Code says so none passes, and what only stops still does.
#[tokio::test]
async fn a_command_without_an_answer_does_nothing_behind_the_next() {
    let lab = Lab::new().await;
    lab.t3.state().projects = vec![
        json!({ "id": "of-lia", "title": "y", "workspaceRoot": lab.at("lia-project"), "deletedAt": null }),
    ];
    let (send, archive, cancel) = ("message.dispatch", "thread.archive", "queued-run.cancel");
    let mut raw = Raw::open(&lab).await;
    let made = raw.commands("thread.create", thread("of-lia", "lia")).await;
    made.expect("a thread");
    lab.t3.hold(send, false);
    let mut other = Raw::open(&lab).await;
    let mut first = message("oi");
    first["type"] = json!(send);
    first["threadId"] = json!("foldbots-t");
    first["commandId"] = json!("foldbots-first");
    other.asks("orchestration.dispatchCommand", first).await;
    lab.t3.until(|state| state.holds).await;

    // T3 Code does not say either what became of the first.
    let late = lab.t3.state().held.take().expect("the first");
    lab.t3.hold(cancel, false);
    let put = raw.commands(archive, json!({ "commandId": "foldbots-put" }));
    assert_eq!(put.await, Err(json!("FoldbotsGateNoAnswer")));
    assert!(lab.t3.done(archive).is_empty());
    let stop = raw.commands("thread.stop", json!({ "commandId": "foldbots-stop" }));
    stop.await.expect("stops");

    let put = raw.commands(archive, json!({ "commandId": "foldbots-put" }));
    put.await.expect("nothing goes on there");
    lab.t3.state().held = Some(late);
    let why = lab.t3.tries_held().expect_err("it is too late");
    assert!(why.contains("was previously rejected"), "{why}");
    assert!(lab.t3.done(send).is_empty());
}

/// One that T3 Code did, and only did not say so, stays done: the next acts on what it made.
#[tokio::test]
async fn a_command_that_was_done_without_an_answer_counts_for_the_next() {
    let lab = Lab::new().await;
    lab.t3.state().projects = vec![
        json!({ "id": "of-lia", "title": "y", "workspaceRoot": lab.at("lia-project"), "deletedAt": null }),
    ];
    let mut raw = Raw::open(&lab).await;
    let made = raw.commands("thread.create", thread("of-lia", "lia")).await;
    made.expect("a thread");
    lab.t3.hold("message.dispatch", true);
    let mut other = Raw::open(&lab).await;
    let mut first = message("oi");
    first["type"] = json!("message.dispatch");
    first["threadId"] = json!("foldbots-t");
    first["commandId"] = json!("foldbots-first");
    other.asks("orchestration.dispatchCommand", first).await;
    lab.t3.until(|state| state.holds).await;
    assert_eq!(raw.commands("thread.archive", json!({})).await, refused());
    assert_eq!(lab.t3.done("message.dispatch").len(), 1);
    assert!(lab.t3.done("queued-run.cancel").is_empty());
}

/// Of what T3 Code has, the gate tells the bots' own: no provider, no title and no project of the owner's.
#[tokio::test]
async fn nothing_of_the_owners_own_is_told() {
    let lab = Lab::new().await;
    lab.t3.state().instances.insert(
        "claudeAgent".into(),
        json!({ "driver": "claudeAgent", "enabled": true, "config": { "homePath": "/home/o" } }),
    );
    lab.t3.state().instances[&instance("lia")]["config"]["homePath"] = json!("/home/o/secret");
    lab.t3.state().projects = vec![
        json!({ "id": "owners", "title": "Impostos", "workspaceRoot": "/home/o/tax", "deletedAt": null }),
        json!({ "id": "of-lia", "title": "z", "workspaceRoot": lab.at("lia-project"), "deletedAt": null }),
    ];
    let mut raw = Raw::open(&lab).await;
    let settings = raw
        .answer("server.getSettings", json!({}))
        .await
        .expect("read");
    let shown = |bot: &str, program: Option<PathBuf>| {
        json!({
            "driver": "claudeAgent", "enabled": true, "displayName": shown_as(bot),
            "config": { "binaryPath": program }
        })
    };
    // Someone changed the first, so it is told as one with no program of the bot's.
    let teo = service::bot::program(&lab.at("run"), "teo");
    let both =
        json!({ instance("lia"): shown("lia", None), instance("teo"): shown("teo", Some(teo)) });
    assert_eq!(settings, json!({ "providerInstances": both }));
    let projects = raw
        .answer("foldbots.projects", json!({}))
        .await
        .expect("read");
    let of_lia =
        json!({ "id": "of-lia", "workspaceRoot": lab.at("lia-project"), "deletedAt": null });
    assert_eq!(projects, json!({ "projects": [of_lia] }));
}

/// When what the gate itself asks of T3 Code fails, that call alone does, and nothing of why is told.
#[tokio::test]
async fn a_failure_behind_the_gate_ends_one_call_and_tells_nothing() {
    let lab = Lab::new().await;
    let mut raw = Raw::open(&lab).await;
    lab.t3.state().no_projects = true;
    lab.t3.state().no_settings = true;
    let none: Result<Value, Value> = Err(json!("FoldbotsGateNoAnswer"));
    for tag in ["foldbots.projects", "server.getSettings"] {
        assert_eq!(raw.answer(tag, json!({})).await, none, "{tag}");
    }
    let made = raw.commands("thread.create", thread("p", "lia")).await;
    assert_eq!(made, none);
    lab.t3.state().no_projects = false;
    raw.answer("foldbots.projects", json!({}))
        .await
        .expect("on the same connection");
}

/// The node's own calls go on after T3 Code was gone.
#[tokio::test]
async fn the_node_connects_again_after_t3_code_was_gone() {
    let mut lab = Lab::new().await;
    let registered = async |lab: &Lab| lab.gate.as_ref().expect("the node").registered().await;
    assert_eq!(registered(&lab).await.expect("read").len(), 2);
    lab.t3.stop().await;
    soon(async {
        while registered(&lab).await.is_ok() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    // Those who wait at once share one try, and none waits in line for its own.
    lab.t3.state().no_session = true;
    lab.t3.again().await;
    let before = lab.t3.state().knocks;
    let all = futures_util::future::join_all((0..50).map(|_| registered(&lab))).await;
    assert!(all.iter().all(Result::is_err));
    assert_eq!(lab.t3.state().knocks - before, 1);
    lab.t3.state().no_session = false;
    assert_eq!(registered(&lab).await.expect("read again").len(), 2);
}

/// What is no frame ends its connection, and only that one. So does more than a caller may ask at once.
#[tokio::test]
async fn what_is_no_frame_ends_its_connection_alone() {
    let lab = Lab::new().await;
    let mut good = Raw::open(&lab).await;
    for frame in [
        json!("x"),
        json!([{ "_tag": "Ack", "requestId": "1" }]),
        json!({ "_tag": "Eof" }),
        json!({ "_tag": "Request", "id": 1, "tag": "server.getSettings", "payload": {} }),
        json!({ "_tag": "Request", "id": "x".repeat(33), "tag": "a", "payload": {} }),
        json!({ "_tag": "Request", "id": "1", "tag": "a", "payload": "x".repeat(8 << 20) }),
    ] {
        let mut raw = Raw::open(&lab).await;
        // It may close before all of a long one is there.
        let _ = raw.socket.send(Message::text(frame.to_string())).await;
        assert_eq!(raw.hears().await, None, "{:.60}", frame.to_string());
    }
    good.answer("foldbots.environment", json!({}))
        .await
        .expect("it goes on");
}

/// The socket and its folder are of this user alone, and no more callers are heard than there is room for.
#[tokio::test]
async fn the_gate_is_of_this_user_alone_and_has_an_end() {
    let lab = Lab::new().await;
    let mode = |path: &str| {
        let about = std::fs::metadata(lab.at(path)).expect("it is there");
        about.permissions().mode() & 0o777
    };
    assert_eq!(
        (mode("run/.gate"), mode("run/.gate/t3.sock")),
        (0o700, 0o600)
    );
    let mut open = Vec::new();
    for _ in 0..8 {
        let mut raw = Raw::open(&lab).await;
        raw.answer("foldbots.environment", json!({}))
            .await
            .expect("heard");
        open.push(raw);
    }
    let stream = UnixStream::connect(lab.at("run/.gate/t3.sock")).await;
    let ninth = tokio_tungstenite::client_async("ws://gate/", stream.expect("taken"));
    assert!(soon(ninth).await.is_err(), "a ninth caller is heard");
}

/// A stream that its caller does not take waits, and one that is interrupted ends, with the rest going on.
#[tokio::test]
async fn a_stream_waits_for_its_caller_and_ends_when_told() {
    let lab = Lab::new().await;
    lab.t3.state().projects =
        vec![json!({ "id": "p", "workspaceRoot": lab.at("lia-project"), "deletedAt": null })];
    let mut raw = Raw::open(&lab).await;
    raw.commands("thread.create", thread("p", "lia"))
        .await
        .expect("made");
    let id = raw
        .asks(
            "orchestration.subscribeThread",
            json!({ "threadId": "foldbots-t" }),
        )
        .await;
    let first = raw.hears().await.expect("a snapshot");
    assert_eq!(
        (&first["_tag"], &first["requestId"]),
        (&json!("Chunk"), &json!(id))
    );
    for status in ["queued", "running"] {
        lab.t3
            .tell("run.updated", json!({ "id": "r", "status": status }));
    }
    // Nothing more comes until it took that one, and other calls are answered.
    raw.answer("foldbots.environment", json!({}))
        .await
        .expect("answered");
    // What came meanwhile comes at once and together: the connector acts on what it has read, and would
    // take a bot at work for one at rest.
    tokio::time::sleep(Duration::from_millis(500)).await;
    raw.says(json!({ "_tag": "Ack", "requestId": id })).await;
    let second = raw.hears().await.expect("a change");
    assert_eq!(
        (&second["_tag"], &second["requestId"]),
        (&json!("Chunk"), &json!(id))
    );
    let changes = second["values"].as_array().map(Vec::len);
    assert_eq!(changes, Some(2), "{second}");
    raw.says(json!({ "_tag": "Interrupt", "requestId": id }))
        .await;
    let end = raw.hears().await.expect("its end");
    assert_eq!(
        (&end["_tag"], &end["requestId"]),
        (&json!("Exit"), &json!(id))
    );
    raw.answer("foldbots.environment", json!({}))
        .await
        .expect("answered");
}

/// The node goes and comes back, and so does what the owner wrote meanwhile.
#[tokio::test]
async fn without_the_node_what_the_owner_writes_waits() {
    let mut lab = Lab::new().await;
    lab.gate = None;
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    owner.until_it("lia", BotActivity::Paused).await;
    owner.write("lia", "wait for it").await;
    server
        .says("bot lia: the node service does not answer. Is `foldbots-node` running?")
        .await;
    lab.opens_the_gate().await;
    assert_eq!(lab.t3.until_asked(1).await, ["wait for it"]);
    // It goes while the bot is followed too.
    owner.until_it("lia", BotActivity::Thinking).await;
    lab.gate = None;
    owner.until_it("lia", BotActivity::Paused).await;
    lab.opens_the_gate().await;
    lab.t3.run(1, "completed");
    owner.write("lia", "again").await;
    lab.t3.until_asked(2).await;
    clean(server.stop().await);
}

/// The node's session is taken back: the owner is told where to look, and nothing goes to a bot.
#[tokio::test]
async fn a_session_of_the_nodes_that_t3_code_refuses_is_told() {
    let lab = Lab::new().await;
    lab.t3.state().no_session = true;
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    owner.until_it("lia", BotActivity::Paused).await;
    server
        .says("bot lia: T3 Code does not take the node service's session")
        .await;
    lab.t3.state().no_session = false;
    owner.write("lia", "now").await;
    lab.t3.until_asked(1).await;
    clean(server.stop().await);
}

/// The central service works with no key of T3 Code's in its files, and with a file of before that names
/// one: it is not read, and the owner is told that it can go.
#[tokio::test]
async fn the_central_service_holds_no_key() {
    let lab = Lab::new().await;
    let mut section = lab.section();
    section["session"] = json!(lab.at("owner/session"));
    lab.config(json!({ "engine": section }));
    // Not even a file that could be read is.
    file(&lab.at("owner/session"), "tok-of-the-node\n", 0o000);
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    owner.write("lia", "oi").await;
    lab.t3.until_asked(1).await;
    server.says("engine.session is not read any more").await;
    for entry in std::fs::read_dir(lab.at("central/store")).expect("its folder") {
        let path = entry.expect("an entry").path();
        let holds = std::fs::read(&path).unwrap_or_default();
        let key = b"tok-of-the-node";
        assert!(
            !holds.windows(key.len()).any(|part| part == key),
            "{path:?}"
        );
    }
    clean(server.stop().await);
}

/// T3 Code shows whose the instance is, by the bot's name, also once it was renamed.
#[tokio::test]
async fn an_instance_shows_under_its_bots_name() {
    let lab = Lab::new().await;
    let shown = |bot: &str| lab.t3.state().instances[&instance(bot)]["displayName"].clone();
    assert_eq!(shown("lia"), "FoldBots, só para o bot: lia");
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    owner.write("lia", "oi").await;
    lab.t3.until_asked(1).await;
    let named = |state: &super::t3::State| {
        state.instances[&instance("lia")]["displayName"] == "FoldBots, só para o bot: Lia"
    };
    lab.t3.until(named).await;
    // It is still the node's, and nothing else of it changed.
    let mut own = lab.registered("lia");
    own["displayName"] = shown("lia");
    assert_eq!(lab.t3.state().instances[&instance("lia")], own);
    clean(server.stop().await);
}

/// T3 Code asks the owner, for each instance, whether it may read what the login has used, and writes the answer on
/// the instance. It changes nothing of what runs.
#[tokio::test]
async fn an_answer_about_usage_in_t3_code_stops_no_bot_and_stays() {
    let lab = Lab::new().await;
    let (_server, mut owner) = lab.at_work().await;
    lab.t3.run(1, "completed");
    owner.until_it("lia", BotActivity::Done).await;
    lab.t3.state().instances[&instance("lia")]["usageAccess"] = json!("denied");

    owner.write("lia", "you there?").await;
    lab.t3.until_asked(2).await;

    // The next start of the bot keeps the answer, or T3 Code would ask again each time.
    lab.registers("lia", &lab.at("lia-project")).await;
    assert_eq!(
        lab.t3.state().instances[&instance("lia")]["usageAccess"],
        "denied"
    );
}

/// Someone gives a bot's instance a setting of theirs. The bot stops and says what cures it, and a start of the node
/// does: it puts the instance back as it was made.
#[tokio::test]
async fn a_bot_whose_instance_was_changed_works_again_after_the_node_starts() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.t3.run(1, "completed");
    owner.until_it("lia", BotActivity::Done).await;
    lab.t3.state().instances[&instance("lia")]["environment"] =
        json!([{ "name": "PLAIN", "value": "1", "sensitive": false }]);

    owner.write("lia", "you there?").await;
    server.says("its settings were changed").await;
    server.says("Start `foldbots-node` again").await;
    assert_eq!(lab.t3.done("message.dispatch").len(), 1);

    lab.registers("lia", &lab.at("lia-project")).await;
    lab.t3.until_asked(2).await;
    let own = &lab.t3.state().instances[&instance("lia")];
    assert!(own.get("environment").is_none(), "{own}");
}
