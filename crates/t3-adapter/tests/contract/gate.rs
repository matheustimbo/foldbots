//! The node's gate before the real T3 Code: what one who took the central service's place gets there.
//! `tests/central/gate.rs` has the frames it refuses one by one.

use futures_util::{SinkExt, StreamExt};
use t3_adapter::engine::shown_as;
use t3_adapter::rpc::GetSettings;
use tokio::net::UnixStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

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
