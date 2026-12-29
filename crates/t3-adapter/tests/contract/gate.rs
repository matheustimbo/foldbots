//! The node's gate before the real T3 Code: what one who took the central service's place gets there.
//! `tests/central/gate.rs` has the frames it refuses one by one.

use futures_util::{SinkExt, StreamExt};
use t3_adapter::engine::shown_as;
use t3_adapter::rpc::GetSettings;
use tokio::net::UnixStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

use super::super::turn::{one_tool, questions};
use super::*;

/// Asks the gate one thing, over a connection of its own. The answer, or the tag of the error.
async fn asks(talk: &Talk, tag: &str, payload: Value) -> Result<Value, String> {
    let at = talk.lab.dir().join("run/.gate/t3.sock");
    let stream = UnixStream::connect(at).await.expect("the gate is there");
    let opened = tokio_tungstenite::client_async("ws://gate/", stream).await;
    let mut socket: WebSocketStream<_> = opened.expect("it opens").0;
    let frame =
        json!({ "_tag": "Request", "id": "1", "tag": tag, "payload": payload, "headers": [] });
    let frame = Message::text(frame.to_string());
    socket.send(frame).await.expect("sent");
    loop {
        let heard = soon(socket.next()).await.expect("open").expect("read");
        let Message::Text(text) = heard else { continue };
        let exit: Value = serde_json::from_str(&text).expect("json");
        assert_eq!(exit["_tag"], "Exit", "{tag}");
        if exit["exit"]["_tag"] == "Success" {
            return Ok(exit["exit"]["value"].clone());
        }
        let error = &exit["exit"]["cause"][0]["error"]["_tag"];
        return Err(error.as_str().unwrap_or("another cause").to_owned());
    }
}

/// While the owner's bot works, one with the central service's place asks for all it can. It gets the
/// bot's own thread, instance and folder, and nothing of the owner's. A new name for the bot's instance
/// does not touch the turn that runs there. No file of the central service holds the session.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn who_takes_the_central_services_place_reaches_the_bot_alone() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start(&bin).await;
        let (first, all, steps) = in_two("rest");
        talk.play(&mut owner, "gate", &steps).await;
        owner.until_reads(BOT, growing_like(&first)).await;

        let own = instance_for(&BotId::new(BOT));
        let name = json!({ "instanceId": own, "name": "Verdinha" });
        asks(&talk, "foldbots.nameInstance", name)
            .await
            .expect("a name");
        let admin = talk.lab.operator().await;
        let settings = admin.call(GetSettings {}).await.expect("the settings");
        let shown = &settings.provider_instances[&own]["displayName"];
        assert_eq!(shown.as_str(), Some(shown_as("Verdinha").as_str()));
        talk.cue("rest");
        owner.until_reads_just(BOT, &[Said::whole(&all)]).await;

        let settings = asks(&talk, "server.getSettings", json!({}))
            .await
            .expect("the bots' instances");
        let told = settings["providerInstances"].as_object().expect("some");
        assert_eq!(told.keys().collect::<Vec<_>>(), [own.as_str()]);
        let projects = asks(&talk, "foldbots.projects", json!({}))
            .await
            .expect("the bots' projects");
        let told = projects["projects"].as_array().expect("a list");
        let told: Vec<_> = told.iter().map(|one| one["id"].as_str()).collect();
        assert_eq!(told, [Some(talk.bot.project.as_str())]);

        let read = |thread: &ThreadId| json!({ "threadId": thread, "fields": [] });
        let (bots, owners) = (talk.thread(&mut owner).await, talk.other_thread().await);
        let tag = "orchestration.getThreadProjection";
        asks(&talk, tag, read(&bots)).await.expect("the bot's own");
        let elsewhere = says_in(&bots, "x", json!({ "modelSelection": outside() }));
        for (tag, payload) in [
            (tag, read(&owners)),
            ("orchestration.dispatchCommand", elsewhere),
            ("orchestration.subscribeShell", json!({})),
            ("orchestration.searchThreads", json!({ "query": "a" })),
            ("server.updateSettings", json!({ "patch": {} })),
        ] {
            let answer = asks(&talk, tag, payload).await;
            assert_eq!(answer, Err("FoldbotsGateRefused".into()), "{tag}");
        }

        let mut folders = vec![talk.lab.dir().join("central")];
        let mut files = 0;
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).expect("read").flatten() {
                let kind = entry.file_type().expect("a type");
                if kind.is_dir() {
                    folders.push(entry.path());
                }
                if !kind.is_file() {
                    continue;
                }
                let held = fs::read(entry.path()).expect("read");
                let key = talk.token.trim().as_bytes();
                let holds = held.windows(key.len()).any(|at| at == key);
                assert!(!holds, "a session is in {}", entry.path().display());
                files += 1;
            }
        }
        assert!(files >= 2, "the file and the store");
        talk.finish(server).await;
    })
    .await;
}

/// The bot shows a picture of its folder, and names one of the owner's. The first comes, as the node reads it, and the
/// second does not. What the bot does not show is asked for in vain.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_confined_bot_shows_the_pictures_of_its_folder_alone() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start(&bin).await;
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend([0, 0, 0, 2, 0, 0, 0, 2, 8, 2, 0, 0, 0]);
        let owners = talk.lab.dir().join("owner/theirs.png");
        for at in [talk.bot.folder.join("mine.png"), owners.clone()] {
            fs::write(at, &png).expect("written");
        }
        let text = format!("![one](mine.png) and ![two]({})", owners.display());
        let steps = [says("shows", &text), ends(None)];
        talk.play(&mut owner, "shows", &steps).await;
        owner
            .until_reads_just(BOT, &[Said::whole("one and two")])
            .await;

        let thread = talk.thread(&mut owner).await;
        let read = json!({ "threadId": thread, "fields": ["runs", "messages"] });
        let read = asks(&talk, "orchestration.getThreadProjection", read).await;
        let read = read.expect("the bot's own thread");
        let mut wrote = read["messages"].as_array().expect("messages").iter();
        let wrote = wrote.rfind(|m| m["role"] == "assistant").expect("one");
        let ask =
            |path: &str| json!({ "threadId": thread, "messageId": wrote["id"], "path": path });
        let shown = asks(&talk, "foldbots.file", ask("mine.png")).await;
        assert!(shown.expect("the picture")["bytes"].is_string());
        let theirs = owners.to_str().expect("a path");
        let outside = asks(&talk, "foldbots.file", ask(theirs)).await;
        assert_eq!(outside, Ok(json!({ "missing": "outside" })));
        let other = asks(&talk, "foldbots.file", ask("README.md")).await;
        assert_eq!(other, Err("FoldbotsGateRefused".into()));
        talk.finish(server).await;
    })
    .await;
}

const COMMAND: &str = "orchestration.dispatchCommand";

/// A command for `thread` through the gate.
async fn commands(talk: &Talk, thread: &ThreadId, kind: &str, more: Value) -> Result<(), String> {
    let id = format!(
        "foldbots-{}",
        CommandId::random().as_str().replace(':', "-")
    );
    let mut command = json!({ "type": kind, "threadId": thread, "commandId": id });
    for (field, value) in more.as_object().expect("fields") {
        command[field] = value.clone();
    }
    asks(talk, COMMAND, command).await.map(drop)
}

/// The owner picks an instance of their own in the thread, where it plays `steps`.
async fn the_owner_picks_their_own(
    talk: &mut Talk,
    thread: &ThreadId,
    name: &str,
    steps: &[String],
) {
    talk.outside_may_hear = true;
    let play = talk.lab.dir().join(format!("outside/{name}.play"));
    write(&play, &(steps.join("\n") + "\n"), 0o600);
    talk.other_says(thread, &format!("lab-play:{name}"), on_outside())
        .await;
}

/// What the instance outside was told and how it was started, as its notes say.
fn outside_notes(talk: &Talk) -> String {
    fs::read_to_string(talk.lab.dir().join("outside/received.jsonl")).unwrap_or_default()
}

fn refused() -> Result<(), String> {
    Err("FoldbotsGateRefused".into())
}

/// The owner picks an instance of their own in a bot's thread. It works with their power, outside every
/// jail, and one with the central service's place can answer nothing it asks, give it no mode and let
/// nothing go on. It can stop it, and put the thread back on the bot's own.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn on_the_owners_own_instance_the_gate_only_stops() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        let thread = talk.thread(&mut owner).await;
        owner.write(BOT, "hello").await;
        owner.until_reads_just(BOT, &[Said::whole("ok")]).await;
        owner.until_it(BOT, BotActivity::Done).await;
        // From here on the test has the central service's place.
        talk.clean(server.kill().await);
        let mode = |mode: &str| json!({ "runtimeMode": mode });
        let set = "thread.runtime-mode.set";
        commands(&talk, &thread, set, mode("approval-required"))
            .await
            .expect("on the bot's own");

        let bash = one_tool("b", "Bash", &command("printf lab"), json!({}));
        let question = one_tool("q", "AskUserQuestion", &questions(), json!({}));
        for (name, steps, answer) in [
            ("approves", bash, json!({ "decision": "accept" })),
            ("replies", question, json!({ "answers": { "Which color?": "Red" } })),
        ] {
            the_owner_picks_their_own(&mut talk, &thread, name, &steps).await;
            let request = soon(async {
                loop {
                    let fields = json!({
                        "threadId": thread, "fields": ["runs", "providerSessions", "runtimeRequests"]
                    });
                    let raw = talk.lab.operator().await.call(RawThread(fields)).await.expect("read");
                    let mut asked = raw["runtimeRequests"].as_array().expect("some").iter();
                    if let Some(asked) = asked.find(|asked| asked["status"] == "pending") {
                        break asked["id"].clone();
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await;
            let mut answer = answer;
            answer["requestId"] = request.clone();
            for (kind, more) in [
                ("runtime-request.respond", answer),
                ("thread.user-input.dismiss", json!({ "requestId": request })),
                (set, mode("full-access")),
                (set, mode("approval-required")),
                ("queue.resume", json!({})),
            ] {
                let answer = commands(&talk, &thread, kind, more).await;
                assert_eq!(answer, refused(), "{name}: {kind}");
            }
            assert!(!outside_notes(&talk).contains("\"answer\""), "{name}");
            commands(&talk, &thread, "thread.stop", json!({}))
                .await
                .expect("it stops");
            soon(async {
                while talk.stand(&thread).await.last().is_some_and(|run| run == "running") {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await;
        }

        // The thread is still there, and what T3 Code begins by itself would run with what is set.
        assert_eq!(talk.selection(&thread).await, outside());
        assert_eq!(commands(&talk, &thread, set, mode("full-access")).await, refused());
        assert_eq!(commands(&talk, &thread, "queue.resume", json!({})).await, refused());
        let back = json!({ "modelSelection": talk.own() });
        commands(&talk, &thread, "thread.model-selection.set", back)
            .await
            .expect("it goes back");
        commands(&talk, &thread, set, mode("full-access"))
            .await
            .expect("on the bot's own again");
        talk.ends().await;
    })
    .await;
}

/// What the gate cannot keep from an instance of the owner's own that they pick in a bot's thread: the mode
/// and the words that were left there while the thread was on the bot's.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn what_is_left_in_a_thread_goes_with_it_to_the_owners_own_instance() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        let thread = talk.thread(&mut owner).await;
        owner.write(BOT, "hello").await;
        owner.until_reads_just(BOT, &[Said::whole("ok")]).await;
        owner.until_it(BOT, BotActivity::Done).await;
        talk.clean(server.kill().await);
        let left = json!({
            "messageId": "foldbots-left", "text": "left by another", "attachments": [],
            "createdBy": "user", "creationSource": "web",
            "dispatchMode": { "type": "start_immediately" }, "modelSelection": talk.own()
        });
        commands(&talk, &thread, "message.dispatch", left)
            .await
            .expect("to the bot");
        talk.until_run(&thread, 1, "completed").await;
        let full = json!({ "runtimeMode": "full-access" });
        commands(&talk, &thread, "thread.runtime-mode.set", full)
            .await
            .expect("on the bot's own");
        the_owner_picks_their_own(&mut talk, &thread, "own", &[ends(None)]).await;
        talk.until_run(&thread, 2, "completed").await;
        assert!(outside_notes(&talk).contains("--permission-mode=bypassPermissions"));
        assert!(talk.outside_heard().contains("left by another"));
        talk.ends().await;
    })
    .await;
}

/// The thread is made with the first message.
async fn begins(owner: &mut Owner) {
    owner.write(BOT, "hello").await;
    owner.until_reads_just(BOT, &[Said::whole("ok")]).await;
    owner.until_it(BOT, BotActivity::Done).await;
}

fn to_the_bot(talk: &Talk, n: &str, text: &str) -> Value {
    json!({
        "messageId": format!("foldbots-m{n}"), "text": text, "attachments": [], "createdBy": "user",
        "creationSource": "web", "dispatchMode": { "type": "start_immediately" },
        "modelSelection": talk.own()
    })
}

fn bot_plays(talk: &Talk, name: &str, steps: &[String]) {
    let play = talk.bot.state(&format!("{name}.play"));
    write(&play, &(steps.join("\n") + "\n"), 0o600);
}

async fn all_of(talk: &Talk, thread: &ThreadId) -> Value {
    let fields = json!({ "threadId": thread, "fields": ["runs", "runtimeRequests", "turnItems"] });
    let admin = talk.lab.operator().await;
    admin.call(RawThread(fields)).await.expect("read")
}

/// Waits for a turn on an instance of the owner's own that T3 Code holds.
async fn until_theirs_is_held(talk: &Talk, thread: &ThreadId) {
    soon(async {
        loop {
            let raw = all_of(talk, thread).await;
            let mut runs = raw["runs"].as_array().expect("runs").iter();
            if runs.any(|run| {
                run["queueHeld"] == true && run["providerInstanceId"] != talk.own()["instanceId"]
            }) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
}

/// T3 Code lets all go that it holds when a message comes, whatever instance the message is for. With a turn of
/// the owner's own instance there, the gate takes neither the message nor `queue.resume`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_message_lets_nothing_go_that_waits_for_the_owners_own_instance() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        let thread = talk.thread(&mut owner).await;
        begins(&mut owner).await;
        talk.clean(server.kill().await);
        bot_plays(&talk, "busy", &[on_cue("never"), ends(None)]);
        let send = "message.dispatch";
        let busy = to_the_bot(&talk, "1", "lab-play:busy");
        commands(&talk, &thread, send, busy)
            .await
            .expect("to the bot");
        talk.until_run(&thread, 1, "running").await;
        the_owner_picks_their_own(&mut talk, &thread, "own", &[ends(None)]).await;
        commands(&talk, &thread, "thread.stop", json!({}))
            .await
            .expect("stops");
        until_theirs_is_held(&talk, &thread).await;

        assert_eq!(
            commands(&talk, &thread, "queue.resume", json!({})).await,
            refused()
        );
        assert_eq!(
            commands(&talk, &thread, send, to_the_bot(&talk, "2", "hi")).await,
            refused()
        );
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert!(!talk.outside_heard().contains("lab-play:own"));

        // Once it was taken back, the message goes.
        let raw = all_of(&talk, &thread).await;
        let runs = raw["runs"].as_array().expect("runs");
        let theirs = runs
            .iter()
            .find(|run| run["status"] == "queued")
            .expect("it waits");
        let back = json!({ "runId": theirs["id"] });
        commands(&talk, &thread, "queued-run.cancel", back)
            .await
            .expect("taken back");
        commands(&talk, &thread, send, to_the_bot(&talk, "3", "hi"))
            .await
            .expect("to the bot");
        talk.until_run(&thread, 3, "completed").await;
        assert!(!talk.outside_heard().contains("lab-play:own"));
        talk.ends().await;
    })
    .await;
}

/// The gate makes a command void that T3 Code left without an answer: its id goes once more, to take back a turn
/// that is none. T3 Code does one command under an id, of whatever type, and keeps its outcome.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn an_id_that_was_spent_does_nothing_more() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start(&bin).await;
        let thread = talk.thread(&mut owner).await;
        begins(&mut owner).await;
        let (send, cancel) = ("message.dispatch", "queued-run.cancel");
        let with = |mut command: Value, id: &str| {
            command["commandId"] = json!(id);
            command
        };
        let none = json!({ "runId": "foldbots-none" });
        let runs = async || talk.stand(&thread).await.len();
        let before = runs().await;

        let void = commands(&talk, &thread, cancel, with(none.clone(), "foldbots-spent"));
        void.await.expect_err("no such turn");
        for _ in 0..2 {
            let late = with(to_the_bot(&talk, "late", "hi"), "foldbots-spent");
            let late = commands(&talk, &thread, send, late).await;
            late.expect_err("the id is spent");
        }
        assert_eq!(runs().await, before);

        let done = with(to_the_bot(&talk, "done", "hi"), "foldbots-done");
        let done = commands(&talk, &thread, send, done).await;
        done.expect("to the bot");
        let told = commands(&talk, &thread, cancel, with(none, "foldbots-done")).await;
        told.expect("it was done");
        talk.until_run(&thread, before, "completed").await;
        assert_eq!(runs().await, before + 1);
        talk.finish(server).await;
    })
    .await;
}

/// The answer to a question that outlived T3 Code begins a turn, and names no instance. Behind another turn it
/// takes the one of the queue's end, and keeps to none: whatever the thread is on when it begins. So it never
/// passes, and a plain no does.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn an_answer_never_waits_for_the_owners_own_instance() {
    each_binary(|bin| async move {
        let mut reached = Vec::new();
        for owners_waits in [true, false] {
            let (mut talk, server, mut owner) = Talk::start(&bin).await;
            let thread = talk.thread(&mut owner).await;
            begins(&mut owner).await;
            talk.clean(server.kill().await);
            let ask = one_tool("q", "AskUserQuestion", &questions(), json!({}));
            bot_plays(&talk, "ask", &ask);
            bot_plays(&talk, "busy", &[on_cue("never"), ends(None)]);
            let send = "message.dispatch";
            let first = to_the_bot(&talk, "1", "lab-play:ask");
            commands(&talk, &thread, send, first)
                .await
                .expect("to the bot");
            let pending = |raw: &Value, way: &str| {
                let mut all = raw["runtimeRequests"].as_array().expect("some").iter();
                let asked =
                    |r: &&Value| r["status"] == "pending" && r["responseCapability"]["type"] == way;
                all.find(asked).map(|r| r["id"].clone())
            };
            let until = async |talk: &Talk, way: &str| {
                soon(async {
                    loop {
                        if let Some(id) = pending(&all_of(talk, &thread).await, way) {
                            break id;
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                })
                .await
            };
            until(&talk, "live").await;
            let endpoint = talk.lab.endpoint();
            talk.lab.kill();
            talk.lab.serve_again(&endpoint).await;
            let request = until(&talk, "message").await;
            let raw = all_of(&talk, &thread).await;
            let items = raw["turnItems"].as_array().expect("items").iter();
            let asked = items.filter(|item| item["requestId"] == request);
            let of = asked.flat_map(|item| item["questions"].as_array().into_iter().flatten());
            let words: serde_json::Map<_, _> = of
                .map(|q| {
                    (
                        q["id"].as_str().expect("an id").to_owned(),
                        json!("WORDS-OF-ANOTHER"),
                    )
                })
                .collect();
            assert!(!words.is_empty());
            let respond = "runtime-request.respond";
            let answer = json!({ "requestId": request, "answers": words });

            if owners_waits {
                let at = raw["runs"].as_array().expect("runs").len();
                let busy = to_the_bot(&talk, "2", "lab-play:busy");
                commands(&talk, &thread, send, busy)
                    .await
                    .expect("to the bot");
                talk.until_run(&thread, at, "running").await;
                the_owner_picks_their_own(&mut talk, &thread, "own", &[ends(None)]).await;
                commands(&talk, &thread, "thread.stop", json!({}))
                    .await
                    .expect("stops");
                until_theirs_is_held(&talk, &thread).await;
            }
            // Both at once on one connection, as one who wants the answer behind the message would.
            let at = talk.lab.dir().join("run/.gate/t3.sock");
            let stream = UnixStream::connect(at).await.expect("the gate is there");
            let opened = tokio_tungstenite::client_async("ws://gate/", stream).await;
            let mut socket = opened.expect("it opens").0;
            let message = to_the_bot(&talk, "3", "lab-play:busy");
            for (id, kind, mut command) in [("1", send, message), ("2", respond, answer)] {
                command["type"] = json!(kind);
                command["threadId"] = json!(thread);
                command["commandId"] = json!(format!("foldbots-both-{id}"));
                let frame = json!({
                    "_tag": "Request", "id": id, "tag": COMMAND, "payload": command, "headers": []
                });
                socket
                    .send(Message::text(frame.to_string()))
                    .await
                    .expect("sent");
            }
            for _ in 0..2 {
                let told = soon(socket.next()).await.expect("open").expect("read");
                let told: Value =
                    serde_json::from_str(told.to_text().expect("text")).expect("JSON");
                if told["requestId"] == "2" {
                    let error = &told["exit"]["cause"][0]["error"]["_tag"];
                    assert_eq!(error, "FoldbotsGateRefused");
                }
            }
            // The owner writes there once with an instance of their own picked, after all was stopped.
            commands(&talk, &thread, "thread.stop", json!({}))
                .await
                .expect("stops");
            tokio::time::sleep(Duration::from_secs(1)).await;
            the_owner_picks_their_own(&mut talk, &thread, "later", &[ends(None)]).await;
            soon(async {
                while !talk.outside_heard().contains("lab-play:later") {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await;
            tokio::time::sleep(Duration::from_secs(4)).await;
            let heard = talk.outside_heard();
            if heard.contains("WORDS-OF-ANOTHER") {
                reached.push((owners_waits, heard));
            }
            talk.ends().await;
        }
        assert!(reached.is_empty(), "{reached:#?}");
    })
    .await;
}

/// The owner names only the reference returned by the service. The gate uploads
/// the picture on its own session and the provider gets an inline image.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_picture_from_the_owner_reaches_the_bot_through_the_gate() {
    use client_contract::{AttachmentRef, Command, List};
    use owner::device::{key_of, post, token_of};
    each_binary(|bin| async move {
        let (talk,server,mut owner)=Talk::start(&bin).await;
        let png="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=";
        let body=json!({"key":key_of("owner"),"bytes":png}).to_string();
        let auth=format!("Authorization: Bearer {}\r\n",token_of("owner"));
        let answer=post(server.addr(),"/upload",&auth,&body).await;
        assert_eq!(answer.status,200);
        let image: AttachmentRef=serde_json::from_slice(&answer.body).expect("an attachment");
        let channel=owner.channel(BOT).await;
        let Command::PostMessage(mut command)=owner::client::post(&channel,"") else{unreachable!()};
        command.attachments=List::new(vec![image]).expect("one");
        assert_eq!(owner.client.ask(Command::PostMessage(command)).await,owner::client::ACCEPTED);
        soon(async {
            while !talk.notes("received.jsonl").contains("\"png\":true"){
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }).await;
        talk.finish(server).await;
    }).await;
}
