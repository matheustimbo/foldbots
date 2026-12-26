//! What the reader of a turn could take for granted and must not: when a message is whole, what a
//! run says while a request waits, what a command id keeps, and what a new reader hears.

use t3_adapter::rpc::SubscribeTurns;
use t3_adapter::turn::{Tool, TurnWatch};

use super::*;

/// Everything told until the run `message` started is over, and how it ended.
async fn to_the_end(scene: &mut Scene, message: &MessageId) -> (Vec<TurnChange>, RunStatus) {
    let mut told = Vec::new();
    let status = scene
        .until("the run to end", |change| {
            told.push(change.clone());
            match change {
                TurnChange::Run(run) if &run.message_id == message && run.status.ended() => {
                    Some(run.status.clone())
                }
                _ => None,
            }
        })
        .await;
    (told, status)
}

fn failures(told: &[TurnChange]) -> Vec<&str> {
    told.iter()
        .filter_map(|change| match change {
            TurnChange::Failure(failure) => Some(failure.message.as_str()),
            _ => None,
        })
        .collect()
}

/// Claude Code tries a call to the model again by itself. T3 Code shows each try as an error of
/// the turn, and the turn has not failed: only the one that gives up says why.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_retry_that_recovers_is_no_failure() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let mut scene = stage.scene(RuntimeMode::FullAccess).await;
        let steps = [retries(1), retries(2), says("r", "Recovered."), ends(None)];
        let message = stage.play(&scene, "recovers", &steps).await;
        let (told, status) = to_the_end(&mut scene, &message).await;
        assert_sent!(status, RunStatus::Completed, "the run that recovers");
        assert_sent!(failures(&told).len(), 0, "how many failures it has");

        let steps = [retries(1), ends(Some("It gave up."))];
        let message = stage.play(&scene, "gives-up", &steps).await;
        let (told, status) = to_the_end(&mut scene, &message).await;
        assert_sent!(status, RunStatus::Failed, "the run that gives up");
        assert_sent!(failures(&told), ["It gave up."], "its failures");
        stage.finish().await;
    })
    .await;
}

/// A run stays `running` while an approval or a question waits, for a reader that was there and
/// for a new one. That the bot waits is read from the pending requests.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_run_says_running_while_a_request_waits() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let cases = [
            ("approval", "Bash", command("printf lab")),
            ("question", "AskUserQuestion", questions()),
        ];
        for (name, tool, input) in cases {
            let mut scene = stage.scene(RuntimeMode::ApprovalRequired).await;
            let steps = one_tool(name, tool, &input, json!({}));
            let message = stage.play(&scene, name, &steps).await;
            let request = scene.request().await;
            let mut late = stage.follow(scene.thread.clone()).await;
            late.request().await;
            for reader in [&scene, &late] {
                let last = reader.runs.last().map(|run| &run.status);
                assert_sent!(last, Some(&RunStatus::Running), "the run that waits");
                assert_eq!(reader.watch.pending().len(), 1);
            }
            let answer = match name {
                "approval" => decide(&request, ApprovalDecision::Accept),
                _ => answers(&request),
            };
            stage.client.call(answer).await.expect("the answer");
            scene.run(&message, RunStatus::Completed).await;
            let waited = scene
                .runs
                .iter()
                .any(|run| run.status == RunStatus::Waiting);
            assert!(!waited, "a run says that it waits");
        }
        stage.finish().await;
    })
    .await;
}

/// A line the provider left unfinished is told after a pause, still growing. When the turn is
/// then cut, the message comes once more with the same half text and `streaming: false`, before
/// the run says how it ended. Only the run tells a whole message from a cut one.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_message_that_stopped_growing_can_be_cut_short() {
    each_binary(|bin| async move {
        let mut stage = Stage::start(&bin).await;
        let half = "First.\n\nhalf a line";
        let is_half = |change: &TurnChange, growing: bool| {
            matches!(change, TurnChange::Message(message)
                if message.text == half && message.streaming == growing)
        };
        let cases = [
            ("stop", ends(None), RunStatus::Interrupted),
            ("error", ends(Some("lab")), RunStatus::Failed),
            ("crash", "!".into(), RunStatus::Failed),
            ("restart", ends(None), RunStatus::Cancelled),
        ];
        for (name, last, expected) in cases {
            let mut scene = stage.scene(RuntimeMode::FullAccess).await;
            let mut steps = begins(name);
            steps.extend([grows(half), on_cue(name), last]);
            let message = stage.play(&scene, name, &steps).await;
            scene
                .until("the unfinished line", |change| {
                    is_half(change, true).then_some(())
                })
                .await;
            match name {
                "stop" => {
                    let stop = Command::ThreadStop {
                        thread_id: scene.thread.clone(),
                        reason: None,
                    };
                    dispatch(&stage.client, stop).await;
                }
                "restart" => {
                    stage.restart(false).await;
                    scene.reopen(&stage).await;
                    // A snapshot tells runs first, and then messages.
                    scene.run(&message, expected).await;
                    scene
                        .until("the cut message", |change| {
                            is_half(change, false).then_some(())
                        })
                        .await;
                    continue;
                }
                _ => stage.cue(name),
            }
            let (told, status) = to_the_end(&mut scene, &message).await;
            assert_sent!(status, expected, format!("the run after a {name}"));
            assert!(
                told.iter().any(|change| is_half(change, false)),
                "the message cut by a {name} was not told before the run's end"
            );
            let why = failures(&told).len();
            assert_sent!(
                why,
                usize::from(status == RunStatus::Failed),
                format!("how many failures a {name} has")
            );
        }
        stage.finish().await;
    })
    .await;
}

/// T3 Code keeps the first outcome of a command id in a thread, whatever is sent under it later:
/// another decision, an answer to another request, or a good answer after a refused one.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_command_id_keeps_its_first_outcome() {
    use ApprovalDecision::{Accept, Decline};
    each_binary(|bin| async move {
        let mut stage = Stage::start(&bin).await;

        let mut scene = stage.scene(RuntimeMode::ApprovalRequired).await;
        let steps = one_tool("flip", "Bash", &command("printf lab"), json!({}));
        let message = stage.play(&scene, "flip", &steps).await;
        let flipped = scene.request().await;
        let flip = CommandId::random();
        let under_flip = |decision| decide(&flipped, decision).with_command_id(flip.clone());
        let first = stage.client.call(under_flip(Accept)).await.expect("accept");
        let other = stage.client.call(under_flip(Decline)).await;
        assert_sent!(other.expect("the other decision"), first, "its receipt");
        scene.run(&message, RunStatus::Completed).await;
        let heard = stage.answers_to("flip").await;
        assert_eq!(heard.len(), 1);
        assert_sent!(heard[0]["behavior"], "allow", "what the provider heard");

        let mut scene = stage.scene(RuntimeMode::ApprovalRequired).await;
        let input = command("printf lab");
        let steps = [
            uses("two-a", "Bash", &input),
            uses("two-b", "Bash", &input),
            asks("two-a", "Bash", &input, json!({})),
            asks("two-b", "Bash", &input, json!({})),
            waits(),
            waits(),
            gave("two-a"),
            gave("two-b"),
            ends(None),
        ];
        let message = stage.play(&scene, "two", &steps).await;
        let one = scene.request().await;
        let two = loop {
            let request = scene.request().await;
            if request.id() != one.id() {
                break request;
            }
        };
        let id = CommandId::random();
        let answer = decide(&one, Accept).with_command_id(id.clone());
        let first = stage.client.call(answer).await.expect("the first request");
        let answer = decide(&two, Accept).with_command_id(id);
        let other = stage.client.call(answer).await;
        assert_sent!(other.expect("the second request"), first, "its receipt");
        scene.end_of(&one).await;
        let read = GetPendingRequests::new(scene.thread.clone());
        let left = stage.client.call(read).await.expect("the requests");
        let left: Vec<_> = left.requests.iter().map(PendingRequest::id).collect();
        assert_sent!(left, [two.id()], "the request that still waits");
        let answer = decide(&two, Accept);
        stage.client.call(answer).await.expect("an id of its own");
        scene.run(&message, RunStatus::Completed).await;

        let mut scene = stage.scene(RuntimeMode::FullAccess).await;
        let steps = [asks_as_app("form"), waits(), ends(None)];
        let message = stage.play(&scene, "form", &steps).await;
        let form = scene.request().await;
        let id = CommandId::random();
        let noted = form
            .decline_with_feedback("No.")
            .expect("words")
            .with_command_id(id.clone());
        let refused = stage.client.call(noted).await.expect_err("a note");
        assert_sent!(
            RequestRefusal::read(&refused),
            Some(RequestRefusal::FeedbackNotTaken),
            "the refusal"
        );
        let good = || decide(&form, Decline).with_command_id(id.clone());
        let refused = stage.client.call(good()).await.expect_err("the same id");
        assert_sent!(
            RequestRefusal::read(&refused),
            Some(RequestRefusal::RefusedBefore),
            "the refusal of a good answer"
        );
        let fresh = decide(&form, Decline);
        stage.client.call(fresh).await.expect("an id of its own");
        scene.run(&message, RunStatus::Completed).await;

        stage.restart(true).await;
        let other = stage.client.call(under_flip(Decline)).await;
        assert!(other.is_ok(), "the accepted id was forgotten in a restart");
        let refused = stage.client.call(good()).await.expect_err("the same id");
        assert_sent!(
            RequestRefusal::read(&refused),
            Some(RequestRefusal::RefusedBefore),
            "the refusal after a restart"
        );
        assert_eq!(stage.answers_to("flip").await.len(), 1);
        stage.finish().await;
    })
    .await;
}

/// The request is over, with its answer, as soon as T3 Code took the answer. The provider can
/// hear it later, or never.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_request_ends_before_the_provider_hears_the_answer() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let mut scene = stage.scene(RuntimeMode::ApprovalRequired).await;
        let mut steps = one_tool("deaf", "Bash", &command("printf lab"), json!({}));
        steps.insert(2, hears_nothing_until("hears"));
        let message = stage.play(&scene, "deaf", &steps).await;
        let request = scene.request().await;
        let accept = decide(&request, ApprovalDecision::Accept);
        stage.client.call(accept).await.expect("accept");
        let (status, answer) = scene.end_of(&request).await;
        assert_sent!(status, Some(RequestStatus::Resolved), "how it ended");
        assert!(answer.is_some(), "it ended with no answer");
        let heard = stage.lab.scripted_received();
        assert!(
            heard.iter().all(|note| note.get("answer").is_none()),
            "the provider heard the answer"
        );
        stage.cue("hears");
        assert_eq!(stage.answers_to("deaf").await.len(), 1);
        scene.run(&message, RunStatus::Completed).await;
        stage.finish().await;
    })
    .await;
}

/// A tool's item shows what the bot first said. When the request names another file, page, or
/// input, the item does not follow, and what the provider then does is the request's.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn what_a_tool_shows_is_a_claim() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let write = |path: &str| json!({ "file_path": path, "content": "a" });
        let fetch = |url: &str| json!({ "url": url, "prompt": "x" });
        let cases = [
            (
                "write",
                "Write",
                write("/lab/shown.txt"),
                write("/lab/written.txt"),
                "change /lab/shown.txt".to_owned(),
            ),
            (
                "fetch",
                "WebFetch",
                fetch("http://shown.invalid/"),
                fetch("http://read.invalid/"),
                "web http://shown.invalid/".to_owned(),
            ),
            (
                "app",
                "mcp__lab__do",
                json!({ "a": 1 }),
                json!({ "a": 2 }),
                "other mcp__lab__do {\"a\":1}".to_owned(),
            ),
        ];
        for (name, tool, shown, asked, item) in cases {
            let mut scene = stage.scene(RuntimeMode::ApprovalRequired).await;
            let mut steps = one_tool(name, tool, &asked, json!({}));
            steps[0] = uses(name, tool, &shown);
            steps.insert(1, on_cue(name));
            let message = stage.play(&scene, name, &steps).await;
            let tool = |change: &TurnChange| matches!(change, TurnChange::Tool(_)).then_some(());
            scene.until("the tool's item", tool).await;
            stage.cue(name);
            let request = scene.request().await;
            let tool = scene.watch.tool_of(&request).map(Tool::action);
            assert_sent!(
                tool.map(in_words),
                Some(item),
                format!("the item of {name}")
            );
            let accept = decide(&request, ApprovalDecision::Accept);
            stage.client.call(accept).await.expect("accept");
            let does = &stage.answers_to(name).await[0]["updatedInput"];
            assert_sent!(does, &asked, format!("what {name} does"));
            scene.run(&message, RunStatus::Completed).await;
        }
        stage.finish().await;
    })
    .await;
}

/// T3 Code keeps whatever `answers` a client sent, on an approval too. The thread stays readable.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn answers_out_of_shape_leave_the_thread_readable() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let mut scene = stage.scene(RuntimeMode::ApprovalRequired).await;
        let steps = one_tool("shape", "Bash", &command("printf lab"), json!({}));
        let message = stage.play(&scene, "shape", &steps).await;
        let request = scene.request().await;
        let odd = RawCommand(json!({
            "type": "runtime-request.respond", "commandId": CommandId::random(),
            "threadId": scene.thread, "requestId": request.id(), "decision": "accept",
            "answers": { "anything": 1 }
        }));
        stage.client.call(odd).await.expect("T3 Code takes it");
        assert_sent!(
            scene.end_of(&request).await,
            (
                Some(RequestStatus::Resolved),
                Some(GivenAnswer::Decision {
                    decision: ApprovalDecision::Accept,
                    feedback: None
                })
            ),
            "how it ended"
        );
        scene.run(&message, RunStatus::Completed).await;
        let thread_id = scene.thread.clone();
        let read = GetPendingRequests::new(thread_id.clone());
        let read = stage.client.call(read).await.expect("the requests decode");
        assert_eq!(read.requests.len(), 0);
        let subscribe = SubscribeRequests { thread_id };
        let mut stream = stage.client.subscribe(subscribe).await.expect("subscribe");
        let first = within("the snapshot", stream.next()).await;
        assert!(first.expect("open").is_ok(), "the snapshot does not decode");
        let mut late = stage.follow(scene.thread.clone()).await;
        late.run(&message, RunStatus::Completed).await;
        stage.finish().await;
    })
    .await;
}

/// In full access T3 Code also refuses by itself that the bot leaves its plan mode: the bot is
/// told to stop and wait, and no request says so to the owner.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_plan_is_refused_unasked() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let plan = json!({ "plan": "1. Do the lab thing." });
        for (name, mode) in [
            ("plan-full", RuntimeMode::FullAccess),
            ("plan-asks", RuntimeMode::ApprovalRequired),
        ] {
            let mut scene = stage.scene(mode).await;
            let steps = one_tool(name, "ExitPlanMode", &plan, json!({}));
            let message = stage.play(&scene, name, &steps).await;
            let (told, status) = to_the_end(&mut scene, &message).await;
            assert_sent!(status, RunStatus::Completed, "the run");
            let asked = told
                .iter()
                .any(|change| matches!(change, TurnChange::Request(_)));
            assert!(!asked, "the owner was asked");
            let answer = &stage.answers_to(name).await[0];
            assert_sent!(answer["behavior"], "deny", "the answer to the plan");
        }
        stage.finish().await;
    })
    .await;
}

/// A new subscription tells every run, message, and failure again, to a watch that heard them
/// too. Of a request that ended meanwhile it tells nothing to a watch that did not know it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_new_subscription_tells_it_all_again_but_for_ended_requests() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let mut scene = stage.scene(RuntimeMode::ApprovalRequired).await;
        let steps = one_tool("asked", "Bash", &command("printf lab"), json!({}));
        let first = stage.play(&scene, "asked", &steps).await;
        let request = scene.request().await;
        let accept = decide(&request, ApprovalDecision::Accept);
        stage.client.call(accept).await.expect("accept");
        scene.run(&first, RunStatus::Completed).await;
        let second = stage.play(&scene, "fails", &[ends(Some("lab"))]).await;
        scene.run(&second, RunStatus::Failed).await;

        let mut watch = TurnWatch::new(scene.thread.clone());
        for time in ["first", "second"] {
            let subscribe = SubscribeTurns {
                thread_id: scene.thread.clone(),
            };
            let mut stream = stage.client.subscribe(subscribe).await.expect("subscribe");
            let snapshot = within("the snapshot", stream.next()).await;
            let snapshot = snapshot.expect("open").expect("the snapshot decodes");
            let Ok(told) = watch.apply(&snapshot) else {
                panic!("the watch refused its own thread")
            };
            let count = |is: fn(&TurnChange) -> bool| told.iter().filter(|one| is(one)).count();
            let runs = count(|one| matches!(one, TurnChange::Run(_)));
            let prompts = count(
                |one| matches!(one, TurnChange::Message(message) if message.role == Role::User),
            );
            let requests = count(|one| matches!(one, TurnChange::Request(_)));
            assert_sent!(
                (runs, prompts, failures(&told).len(), requests),
                (2, 2, 1, 0),
                format!("what the {time} subscription tells")
            );
        }
        stage.finish().await;
    })
    .await;
}

/// A thread's mode is not changed while a turn runs, nor by making the thread again, whether under
/// the same command id, which T3 Code takes, or under another, which it refuses.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_mode_stays_through_a_running_turn_and_a_repeated_create() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let thread = ThreadId::random();
        let id = CommandId::random();
        let create = async |command_id: &CommandId, mode: RuntimeMode| {
            let command = stage.create(&thread, mode);
            let command_id = command_id.clone();
            stage
                .client
                .call(DispatchCommand {
                    command_id,
                    command,
                })
                .await
        };
        let made = create(&id, RuntimeMode::FullAccess).await.expect("create");
        let mut scene = stage.follow(thread.clone()).await;

        let steps = [says("m", "Working."), on_cue("go"), ends(None)];
        let message = stage.play(&scene, "long", &steps).await;
        scene.first_words().await;
        let set = DispatchCommand {
            command_id: CommandId::random(),
            command: Command::ThreadRuntimeModeSet {
                thread_id: thread.clone(),
                runtime_mode: RuntimeMode::ApprovalRequired,
            },
        };
        let refused = stage.client.call(set).await;
        assert!(
            matches!(refused, Err(T3Error::Rejected { .. })),
            "the mode was changed in a running turn"
        );
        stage.cue("go");
        scene.run(&message, RunStatus::Completed).await;

        let again = create(&id, RuntimeMode::ApprovalRequired).await;
        assert_sent!(again.expect("the same id"), made, "the receipt");
        let again = create(&CommandId::random(), RuntimeMode::ApprovalRequired).await;
        assert!(
            matches!(again, Err(T3Error::Rejected { .. })),
            "a thread was made twice"
        );

        let steps = one_tool("still", "Bash", &command("printf lab"), json!({}));
        let message = stage.play(&scene, "still", &steps).await;
        let request = scene.request().await;
        let Ask::Approval(approval) = request.ask() else {
            panic!("no approval")
        };
        assert!(
            approval.full_access_override().is_some(),
            "the mode did not stay"
        );
        let accept = decide(&request, ApprovalDecision::Accept);
        stage.client.call(accept).await.expect("accept");
        scene.run(&message, RunStatus::Completed).await;
        stage.finish().await;
    })
    .await;
}
