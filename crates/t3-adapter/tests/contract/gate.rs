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
