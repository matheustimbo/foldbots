//! What tasks stand on (`task_steps`, a new try, the way on after a stop): what T3 Code tells of a tool of
//! our own server, what it does with a queue it holds after its own restart, and what follows a usage limit.
//!
//! The provider is the stand-in, so nothing here says what the real Claude Code asks. That it does not ask
//! for a tool of our server is the launcher's `--allowedTools`, which `crates/launch` tests by its words.

use t3_adapter::rpc::GetThreadWork;
use t3_adapter::turn::ToolStatus;

use super::*;

const STEPS: &str = "mcp__foldbots__task_steps";

/// The input as Claude Code streams it, in pieces that are no JSON by themselves, before the message that
/// holds it whole.
fn streams(id: &str, tool: &str, input: &Value) -> Vec<String> {
    let whole = input.to_string();
    let cut = whole.char_indices().nth(whole.chars().count() / 2);
    let (first, rest) = whole.split_at(cut.expect("an input").0);
    let piece = |part: &str| {
        event(json!({
            "type": "content_block_delta", "index": 0,
            "delta": { "type": "input_json_delta", "partial_json": part }
        }))
    };
    vec![
        begins(&format!("message-{id}")).remove(0),
        event(json!({
            "type": "content_block_start", "index": 0,
            "content_block": { "type": "tool_use", "id": id, "name": tool, "input": {} }
        })),
        piece(first),
        piece(rest),
        uses(id, tool, input),
        event(json!({ "type": "content_block_stop", "index": 0 })),
    ]
}

/// A title and twelve steps of 120 characters each, the most the tool takes, of the characters that weigh most
/// in JSON and may stand in one line.
fn most(character: &str) -> Value {
    let line = character.repeat(120);
    let steps: Vec<_> = (0..12)
        .map(|_| json!({ "text": line, "done": false }))
        .collect();
    json!({ "title": line, "steps": steps })
}

/// The stream gives the whole input of the tool, once and never a part of it, while the tool still runs. No
/// request comes in a bot that asks first, since the provider asked none. A call that the server refused is
/// told as failed.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn the_steps_of_a_task_come_whole_and_unasked() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let cases = [
            ("wide", most("\u{1f98a}"), ToolStatus::Completed),
            ("quotes", most("\""), ToolStatus::Completed),
            ("refused", most("a"), ToolStatus::Failed),
        ];
        for (name, input, end) in cases {
            assert!(input.to_string().len() < 16_384, "{name} is over the bound");
            let mut scene = stage.scene(RuntimeMode::ApprovalRequired).await;
            let mut steps = streams(name, STEPS, &input);
            let given = gave(name);
            steps.extend([
                on_cue(name),
                match end {
                    ToolStatus::Failed => given.replace("\"is_error\":false", "\"is_error\":true"),
                    _ => given,
                },
                ends(None),
            ]);
            let message = stage.play(&scene, name, &steps).await;
            let mut seen = Vec::new();
            let mut asked = false;
            let mut tell = |change: &TurnChange| match change {
                TurnChange::Tool(tool) => {
                    let ToolAction::Other { name, input } = tool.action() else {
                        panic!("another kind of tool")
                    };
                    let name = name.as_ref().map(|name| name.as_str().to_owned());
                    seen.push((name, input.as_json().clone(), tool.run_id().cloned()));
                    Some(tool.status().clone())
                }
                TurnChange::Request(_) => {
                    asked = true;
                    None
                }
                _ => None,
            };
            let runs = scene.until("the tool at work", &mut tell).await;
            assert!(!runs.ended(), "{name} was told only once it was over");
            stage.cue(name);
            let ended = scene
                .until("the tool to end", |change| {
                    tell(change).filter(|status| status.ended())
                })
                .await;
            assert_sent!(ended, end, format!("how {name} ended"));
            let run = scene.run(&message, RunStatus::Completed).await;
            for (tool, told, of) in seen {
                assert_sent!(tool.as_deref(), Some(STEPS), format!("the name of {name}"));
                assert_sent!(told, input, format!("the input of {name}"));
                assert_sent!(of.as_ref(), Some(&run.id), format!("the turn of {name}"));
            }
            assert!(!asked, "{name} was asked for");
        }
        stage.finish().await;
    })
    .await;
}

/// What a bot writes to show a picture stands in its thread as it wrote it, with the turn that wrote it. The node's
/// gate finds both there before it gives the picture.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_picture_that_a_bot_shows_is_in_its_thread_as_it_wrote_it() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let mut scene = stage.scene(RuntimeMode::FullAccess).await;
        let text = "Here:\n\n![A \"chart\"](</home/o/a b.png>)\n";
        let steps = [says("shows", text), ends(None)];
        let message = stage.play(&scene, "shows", &steps).await;
        let run = scene.run(&message, RunStatus::Completed).await;
        let read = t3_adapter::rpc::GetThreadProjection::messages(scene.thread.clone());
        let read = stage.client.call(read).await.expect("the messages");
        let wrote = read.messages.iter().find(|m| m.role == Role::Assistant);
        let wrote = wrote.expect("what the bot wrote");
        assert_sent!(wrote.text.trim_end(), text.trim_end(), "its words");
        assert_sent!(wrote.run_id.as_ref(), Some(&run.id), "its turn");
        stage.finish().await;
    })
    .await;
}

/// A message that waited when T3 Code stopped, or was killed, is held, and `queue.resume` alone lets it go
/// on. It is the same message, and nobody sends it again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn what_a_restart_held_goes_on_once_the_queue_is_resumed() {
    each_binary(|bin| async move {
        let mut stage = Stage::start(&bin).await;
        // With it on, the turn that was cut goes on, and the queue would wait for that one too.
        go_on_after_restart(&stage, false).await;
        for (name, crash) in [("stop", false), ("crash", true)] {
            let mut scene = stage.scene(RuntimeMode::FullAccess).await;
            let long = [says("m", "Working."), on_cue("never"), ends(None)];
            stage.play(&scene, name, &long).await;
            scene.first_words().await;
            let waits = stage.say(&scene, "and then?").await;
            scene.run(&waits, RunStatus::Queued).await;
            stage.restart(crash).await;
            scene.reopen(&stage).await;
            let held = scene.run(&waits, RunStatus::Queued).await;
            assert!(held.held, "after a {name} it is not held");
            let thread_id = scene.thread.clone();
            dispatch(&stage.client, Command::QueueResume { thread_id }).await;
            let went = scene.run(&waits, RunStatus::Completed).await;
            assert_sent!(went.id, held.id, "the turn that went on");
        }
        stage.finish().await;
    })
    .await;
}

/// `server.updateSettings` for the setting that says whether a thread goes on by itself after a usage limit.
/// The owner decides it.
async fn go_on_after_limit(stage: &Stage, on: bool) {
    let admin = stage
        .lab
        .client(&[Scope::OrchestrationRead, Scope::SettingsWrite])
        .await;
    let patch = json!({ "autoResumeLimitedThreads": on });
    let set = admin.call(GoOnAfterRestart { patch }).await;
    set.expect("the setting");
}

/// The turn that meets the limit fails with a class of its own. Nothing goes on after the limit unless the
/// owner turned that on in T3 Code, where it is off at first.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_usage_limit_is_told_and_nothing_goes_on_after_it_by_itself() {
    each_binary(|bin| async move {
        // Two servers at once, since each half waits.
        tokio::join!(after_a_limit(&bin, false), after_a_limit(&bin, true));
    })
    .await;
}

/// What Claude Code says at the usage limit, which is over in so many seconds.
pub fn limit_for(seconds: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let resets = now.expect("a clock").as_secs() + seconds;
    let limit = json!({
        "type": "rate_limit_event",
        "rate_limit_info": {
            "status": "rejected", "resetsAt": resets, "rateLimitType": "five_hour",
            "overageStatus": "rejected", "isUsingOverage": false
        },
        "session_id": "@SESSION@", "uuid": "@UUID@"
    });
    limit.to_string()
}

/// With the setting on or off: a turn that meets a limit which ends in a moment, and what follows.
async fn after_a_limit(bin: &Binary, on: bool) {
    let stage = Stage::start(bin).await;
    if on {
        go_on_after_limit(&stage, true).await;
    }
    let mut scene = stage.scene(RuntimeMode::FullAccess).await;
    let steps = [limit_for(5), ends(Some("limit"))];
    let name = if on { "limit-on" } else { "limit-off" };
    stage.play(&scene, name, &steps).await;
    let class = scene
        .until("the failure", |change| match change {
            TurnChange::Failure(failure) => Some(failure.class.clone()),
            _ => None,
        })
        .await;
    assert_sent!(class, FailureClass::UsageLimit, "the class of the failure");
    // T3 Code looks for what may go on at its own pace, so the wait is longer than the limit.
    let until = tokio::time::Instant::now() + Duration::from_secs(if on { 120 } else { 45 });
    let mut went_on = false;
    while !went_on && tokio::time::Instant::now() < until {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let work = GetThreadWork::new(scene.thread.clone());
        let work = stage.client.call(work).await.expect("the turns");
        went_on = work.runs.len() > 1;
    }
    assert_eq!(went_on, on, "whether a turn follows, with the setting {on}");
    stage.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn the_provider_receives_the_owners_picture_as_an_image_block() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let mut scene = stage.scene(RuntimeMode::FullAccess).await;
        let bytes = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=").expect("PNG");
        let image = stage.client.upload_attachment("image.png","image/png",bytes).await.expect("uploaded");
        let message = stage.with_files(&scene,"Describe this.",vec![image]).await;
        scene.run(&message, RunStatus::Completed).await;
        assert!(stage.lab.scripted_received().iter().any(|v| v["png"] == true));
        stage.finish().await;
    }).await;
}
