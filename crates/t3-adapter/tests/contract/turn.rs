//! Whole turns on real T3 Code servers, with a stand-in that speaks as Claude Code: what the
//! adapter reads of each, what T3 Code tells the provider, and what a restart leaves.

mod reader;
pub(super) mod stage;
pub mod steps;

use serde_json::Value;
use stage::*;
use t3_adapter::command::RuntimeMode;
use t3_adapter::rpc::RespondToRequest;
use t3_adapter::turn::{FailureClass, RunStatus, ToolAction, TurnChange};

use super::*;

pub(super) fn command(line: &str) -> Value {
    json!({ "command": line, "description": "lab" })
}

/// A turn that uses one tool, with the provider's request for it. `more` is what else that
/// request holds.
pub(super) fn one_tool(id: &str, tool: &str, input: &Value, more: Value) -> Vec<String> {
    vec![
        uses(id, tool, input),
        asks(id, tool, input, more),
        waits(),
        gave(id),
        ends(None),
    ]
}

fn in_words(action: &ToolAction) -> String {
    match action {
        ToolAction::Command(line) => format!("command {}", line.as_str()),
        ToolAction::ChangeFile { path } => format!("change {}", path.as_str()),
        ToolAction::Web(about) => {
            let about: Vec<_> = about.iter().map(|text| text.as_str()).collect();
            format!("web {}", about.join(" "))
        }
        ToolAction::Other { name, input } => {
            let name = name.as_ref().map_or("", |name| name.as_str());
            format!("other {name} {}", input.as_json())
        }
    }
}

/// The decisions a request offers.
fn offered(request: &PendingRequest) -> Vec<ApprovalDecision> {
    let Ask::Approval(approval) = request.ask() else {
        panic!("the request is no approval")
    };
    let options = approval.options().iter();
    options.map(|option| option.decision().clone()).collect()
}

fn decide(request: &PendingRequest, decision: ApprovalDecision) -> RespondToRequest {
    request.decide(decision).expect("offered")
}

/// The message grows, each time whole and marked as growing. A second message sent meanwhile
/// waits in the queue, neither lost nor pushed into the turn, and is answered after it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_message_grows_and_the_next_one_waits_for_the_turn_to_end() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let mut scene = stage.scene(RuntimeMode::FullAccess).await;
        let whole = "First.\n\nSecond, longer.\n\nThird.";
        let mut steps = begins("m1");
        steps.extend([grows("First.\n\n"), on_cue("more")]);
        steps.extend([grows("Second, longer.\n\nThi"), on_cue("rest")]);
        steps.push(grows("rd."));
        steps.extend(is_whole("m1", whole));
        steps.push(ends(None));
        let first = stage.play(&scene, "grow", &steps).await;
        let running = scene.run(&first, RunStatus::Running).await;

        let mut texts = Vec::new();
        let mut growing = async |scene: &mut Scene, until: &str| {
            let message = scene
                .until("the message to grow", |change| match change {
                    TurnChange::Message(m) if m.role == Role::Assistant => {
                        texts.push(m.text.clone());
                        m.text.contains(until).then(|| m.clone())
                    }
                    _ => None,
                })
                .await;
            assert_sent!(
                message.run_id,
                Some(running.id.clone()),
                "the message's run"
            );
            message.streaming
        };
        assert!(growing(&mut scene, "First.").await);
        let answers = [says("m2", "An answer to the second."), ends(None)];
        let second = stage.play(&scene, "second", &answers).await;
        let queued = scene.run(&second, RunStatus::Queued).await;
        assert!(!queued.held);
        stage.cue("more");
        assert!(growing(&mut scene, "Second, longer.").await);
        stage.cue("rest");
        while growing(&mut scene, "Third.").await {}
        assert!(
            texts.windows(2).all(|pair| pair[1].starts_with(&pair[0])),
            "a text changed in a part already sent"
        );
        assert_sent!(
            texts.last().map(String::as_str),
            Some(whole),
            "the whole text"
        );
        scene.run(&first, RunStatus::Completed).await;
        scene.run(&second, RunStatus::Completed).await;
        stage.finish().await;
    })
    .await;
}

/// The run says that it failed, and a failure of its own says why.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_turn_that_fails_says_why() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let mut scene = stage.scene(RuntimeMode::FullAccess).await;
        let why = "The lab turn failed.";
        let message = stage.play(&scene, "fail", &[ends(Some(why))]).await;
        let failure = scene
            .until("the failure", |change| match change {
                TurnChange::Failure(failure) => Some(failure.clone()),
                _ => None,
            })
            .await;
        let run = scene.run(&message, RunStatus::Failed).await;
        assert_sent!(failure.message.as_str(), why, "the reason");
        assert_sent!(failure.class, FailureClass::ProviderError, "its class");
        assert_sent!(failure.run_id, Some(run.id), "its run");
        stage.finish().await;
    })
    .await;
}

/// Each tool Claude Code asks for: the kind T3 Code gives the request, its text, and what the
/// tool's own item says while the request waits.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn each_tool_waits_with_what_t3_code_knows_of_it() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let path = stage.lab.dir().join("workspace/a.txt");
        let path = path.to_str().expect("a plain path");
        let named = |tool: &str, input: &Value| Some(format!("other {tool} {input}"));
        let read = json!({ "file_path": path });
        let app = json!({ "a": 1 });
        let runner = json!({ "command": "make lab" });
        let edit = json!({ "file_path": path, "old_string": "a\nb", "new_string": "c" });
        let write = json!({ "file_path": path, "content": "one\ntwo\n" });
        let page = json!({ "url": "http://example.invalid/", "prompt": "x" });
        let search = json!({ "query": "lab words" });
        let agent = json!({ "description": "d", "prompt": "p", "subagent_type": "lab" });
        let change = Some(format!("change {path}"));
        let web = |about: &str| Some(format!("web {about}"));
        let cases = [
            (
                "bash",
                "Bash",
                command("printf lab"),
                RequestKind::Command,
                Some("command printf lab".into()),
            ),
            (
                "edit",
                "Edit",
                edit,
                RequestKind::FileChange,
                change.clone(),
            ),
            ("write", "Write", write, RequestKind::FileChange, change),
            (
                "read",
                "Read",
                read.clone(),
                RequestKind::FileRead,
                named("Read", &read),
            ),
            (
                "page",
                "WebFetch",
                page,
                RequestKind::Command,
                web("http://example.invalid/"),
            ),
            (
                "search",
                "WebSearch",
                search,
                RequestKind::Command,
                web("lab words"),
            ),
            (
                "app",
                "mcp__lab__do",
                app.clone(),
                RequestKind::Command,
                named("mcp__lab__do", &app),
            ),
            (
                "runner",
                "mcp__lab__run",
                runner.clone(),
                RequestKind::Command,
                named("mcp__lab__run", &runner),
            ),
            ("agent", "Agent", agent, RequestKind::Command, None),
        ];
        let on = &stage;
        let each = cases.map(|(name, tool, input, kind, item)| async move {
            let mut scene = on.scene(RuntimeMode::ApprovalRequired).await;
            let steps = one_tool(name, tool, &input, json!({}));
            let message = on.play(&scene, name, &steps).await;
            let request = scene.request().await;
            assert_sent!(request.kind(), &kind, format!("the kind of {name}"));
            let live = ResponseCapability::Live {
                supports_feedback: true,
            };
            assert_sent!(
                request.response_capability(),
                &live,
                format!("how {name} is answered")
            );
            let Ask::Approval(approval) = request.ask() else {
                panic!("{name} is no approval")
            };
            // Whatever the tool, an input with a `command` is shown by it.
            let exact = approval.prompt() == input["command"].as_str();
            let has_command = matches!(name, "bash" | "runner");
            assert_eq!(exact, has_command, "whether {name} shows a command");
            let tool = scene.watch.tool_of(&request);
            let shown = tool.map(|tool| in_words(tool.action()));
            assert_sent!(shown, item, format!("the item of {name}"));
            let accept = decide(&request, ApprovalDecision::Accept);
            on.client.call(accept).await.expect("accept");
            let answer = &on.answers_to(name).await[0];
            assert_sent!(answer["behavior"], "allow", format!("the answer to {name}"));
            assert_sent!(answer["updatedInput"], input, format!("what {name} runs"));
            assert_sent!(
                scene.end_of(&request).await,
                (
                    Some(RequestStatus::Resolved),
                    Some(GivenAnswer::Decision {
                        decision: ApprovalDecision::Accept,
                        feedback: None
                    })
                ),
                format!("how {name} ended")
            );
            scene.run(&message, RunStatus::Completed).await;
        });
        futures_util::future::join_all(each).await;
        stage.finish().await;
    })
    .await;
}

/// What the provider is told for each answer. "For the session" passes on every rule the provider
/// suggested, and where it suggested none, allows the whole tool. A request that says no standing
/// approval may be given offers no such answer, and no `cancel` either.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn each_answer_reaches_the_provider_as_t3_code_words_it() {
    use ApprovalDecision::{Accept, AcceptForSession, Cancel, Decline};
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let on = &stage;
        // One turn with one command, answered with `answer`, that the provider then ends with
        // `end`. What the provider was told, and how the run ended.
        let told = async |name: &str,
                          more: Value,
                          end: String,
                          answer: fn(&PendingRequest) -> RespondToRequest| {
            let mut scene = on.scene(RuntimeMode::ApprovalRequired).await;
            let mut steps = one_tool(name, "Bash", &command("printf lab"), more);
            steps[4] = end;
            let message = on.play(&scene, name, &steps).await;
            let request = scene.request().await;
            on.client.call(answer(&request)).await.expect("the answer");
            let told = on.answers_to(name).await.remove(0);
            let status = scene
                .until("the run to end", |change| match change {
                    TurnChange::Run(run) if run.message_id == message && run.status.ended() => {
                        Some(run.status.clone())
                    }
                    _ => None,
                })
                .await;
            (offered(&request), told, status)
        };
        let rule = |text: &str| {
            json!({
                "type": "addRules", "behavior": "allow",
                "rules": [{ "toolName": "Bash", "ruleContent": text }],
                "destination": "localSettings"
            })
        };
        let edits = json!({ "type": "setMode", "mode": "acceptEdits", "destination": "session" });
        let suggested = json!({ "permission_suggestions": [rule("printf:*"), edits] });
        let once = json!({ "suppress_always_allow_rule": true });

        let (narrow, whole, noted, single, stopped) = tokio::join!(
            told("narrow", suggested, ends(None), |r| decide(
                r,
                AcceptForSession
            )),
            told("whole", json!({}), ends(None), |r| decide(
                r,
                AcceptForSession
            )),
            told("noted", json!({}), ends(None), |r| r
                .decline_with_feedback("Not that one.")
                .expect("feedback")),
            told("single", once, ends(None), |r| decide(r, Decline)),
            told("stopped", json!({}), is_cut(), |r| decide(r, Cancel)),
        );

        let (offers, answer, status) = narrow;
        assert_sent!(
            offers,
            [Cancel, Decline, AcceptForSession, Accept],
            "the usual answers"
        );
        let mut kept = rule("printf:*");
        kept["destination"] = json!("session");
        assert_sent!(answer["behavior"], "allow", "the answer for the session");
        assert_sent!(
            answer["updatedPermissions"],
            json!([kept, edits]),
            "the rules it adds"
        );
        assert_sent!(status, RunStatus::Completed, "the run");

        let (_, answer, _) = whole;
        assert_sent!(
            answer["updatedPermissions"],
            json!([{
                "type": "addRules", "behavior": "allow", "rules": [{ "toolName": "Bash" }],
                "destination": "session"
            }]),
            "the rule for a request with no suggestion"
        );

        let (_, answer, status) = noted;
        assert_sent!(answer["behavior"], "deny", "the answer with feedback");
        let said = answer["message"].as_str().unwrap_or_default();
        assert!(
            said.ends_with("Not that one."),
            "the note did not reach the provider"
        );
        assert_sent!(status, RunStatus::Completed, "the run");

        let (offers, answer, _) = single;
        assert_sent!(
            offers,
            [Decline, Accept],
            "the answers without a standing one"
        );
        assert_sent!(answer["behavior"], "deny", "the answer to it");

        let (_, answer, status) = stopped;
        assert_sent!(answer["behavior"], "deny", "the answer that stops");
        assert_sent!(answer["interrupt"], true, "whether it stops the turn");
        assert_sent!(status, RunStatus::Interrupted, "the run it stops");
        stage.finish().await;
    })
    .await;
}

/// The same answer under the same command id, sent again by another client and after the turn went
/// on, is taken as the first one, and the provider hears it once. Under another id it is late.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn an_answer_sent_twice_under_one_id_is_one_answer() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let mut scene = stage.scene(RuntimeMode::ApprovalRequired).await;
        let steps = one_tool("twice", "Bash", &command("printf lab"), json!({}));
        let message = stage.play(&scene, "twice", &steps).await;
        let request = scene.request().await;
        let id = CommandId::random();
        let answer = || decide(&request, ApprovalDecision::Accept).with_command_id(id.clone());
        let first = stage.client.call(answer()).await.expect("the answer");
        scene.run(&message, RunStatus::Completed).await;
        let again = stage.lab.operator().await.call(answer()).await;
        assert_sent!(again.expect("the same answer"), first, "the receipt");
        let late = decide(&request, ApprovalDecision::Decline);
        let refused = stage.client.call(late).await.expect_err("a late answer");
        assert_sent!(
            RequestRefusal::read(&refused),
            Some(RequestRefusal::Ended(RequestStatus::Resolved)),
            "the refusal"
        );
        assert_eq!(stage.answers_to("twice").await.len(), 1);
        stage.finish().await;
    })
    .await;
}

/// T3 Code makes a tool's item from the first it hears of the tool. When the request then names
/// another command, as after a hook changed it, the item still shows the first, and what runs is
/// the request's.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_request_can_name_another_command_than_the_tools_item() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let on = &stage;
        let same = async |name: &str, shown: &str, asked: &str| {
            let mut scene = on.scene(RuntimeMode::ApprovalRequired).await;
            let mut steps = one_tool(name, "Bash", &command(asked), json!({}));
            // Claude Code names the tool first, and its hooks run before it asks.
            steps[0] = uses(name, "Bash", &command(shown));
            steps.insert(1, on_cue(name));
            on.play(&scene, name, &steps).await;
            let tool = |change: &TurnChange| matches!(change, TurnChange::Tool(_)).then_some(());
            scene.until("the tool's item", tool).await;
            on.cue(name);
            let request = scene.request().await;
            let Ask::Approval(approval) = request.ask() else {
                panic!("no approval")
            };
            assert_sent!(
                approval.prompt(),
                Some(asked),
                "the command the request names"
            );
            let tool = scene.watch.tool_of(&request).expect("the tool's item");
            let same = tool.is_command(asked);
            assert!(tool.is_command(shown), "the item shows neither command");
            let accept = decide(&request, ApprovalDecision::Accept);
            on.client.call(accept).await.expect("accept");
            let runs = &on.answers_to(name).await[0]["updatedInput"]["command"];
            assert_sent!(runs, asked, "the command that runs");
            same
        };
        let (changed, blanks) = tokio::join!(
            same("changed", "printf lab", "printf other"),
            same("blanks", "  printf lab\n", "  printf lab\n"),
        );
        assert!(!changed, "the item follows the request");
        assert!(blanks, "the blanks around a command tell it from its item");
        stage.finish().await;
    })
    .await;
}

pub(super) fn questions() -> Value {
    json!({ "questions": [
        {
            "question": "Which color?", "header": "Color", "multiSelect": false,
            "options": [
                { "label": "Red", "description": "Paint it red." },
                { "label": "Blue", "description": "Paint it blue." }
            ]
        },
        {
            "question": "Which sizes?", "header": "Size", "multiSelect": true,
            "options": [
                { "label": "S", "description": "Small." },
                { "label": "M", "description": "Medium." },
                { "label": "L", "description": "Large." }
            ]
        }
    ] })
}

fn answers(request: &PendingRequest) -> RespondToRequest {
    let answers = BTreeMap::from([
        (
            QuestionId::new("Which color?"),
            Answer::Text("Neither".into()),
        ),
        (
            QuestionId::new("Which sizes?"),
            Answer::Choices(vec!["S".into(), "L".into()]),
        ),
    ]);
    request.answer(answers).expect("answers the questions take")
}

/// Claude Code's question reaches the owner even in full access, and the answers reach it by the
/// question's own text.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_question_waits_and_its_answers_reach_the_provider() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let mut scene = stage.scene(RuntimeMode::FullAccess).await;
        let steps = one_tool("ask", "AskUserQuestion", &questions(), json!({}));
        let message = stage.play(&scene, "ask", &steps).await;
        let request = scene.request().await;
        assert_sent!(request.kind(), &RequestKind::UserInput, "the kind");
        let Ask::Questions(asked) = request.ask() else {
            panic!("no questions")
        };
        let read: Vec<_> = asked
            .iter()
            .map(|q| {
                (
                    q.header(),
                    q.question(),
                    q.options().len(),
                    q.multi_select(),
                    q.allow_custom_answer(),
                )
            })
            .collect();
        assert_sent!(
            read,
            [
                ("Color", "Which color?", 2, false, true),
                ("Size", "Which sizes?", 3, true, true)
            ],
            "the questions"
        );
        assert_eq!(request.dismiss().err(), Some(AnswerError::NotDismissible));
        stage
            .client
            .call(answers(&request))
            .await
            .expect("the answers");
        let told = &stage.answers_to("ask").await[0];
        assert_sent!(
            told["updatedInput"]["answers"],
            json!({ "Which color?": "Neither", "Which sizes?": "S, L" }),
            "the answers the provider got"
        );
        let given = GivenAnswer::Answers(BTreeMap::from([
            (QuestionId::new("Which color?"), vec!["Neither".into()]),
            (
                QuestionId::new("Which sizes?"),
                vec!["S".into(), "L".into()],
            ),
        ]));
        assert_sent!(
            scene.end_of(&request).await,
            (Some(RequestStatus::Resolved), Some(given)),
            "how it ended"
        );
        scene.run(&message, RunStatus::Completed).await;
        stage.finish().await;
    })
    .await;
}

/// An app behind a tool server asks with no tool of its own: it names itself, and takes no note.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn an_app_asks_by_its_own_name() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let mut scene = stage.scene(RuntimeMode::FullAccess).await;
        let message = stage
            .play(&scene, "app", &[asks_as_app("app"), waits(), ends(None)])
            .await;
        let request = scene.request().await;
        assert_sent!(request.kind(), &RequestKind::McpElicitation, "the kind");
        let silent = ResponseCapability::Live {
            supports_feedback: false,
        };
        assert_sent!(request.response_capability(), &silent, "how it is answered");
        let Ask::Approval(approval) = request.ask() else {
            panic!("no approval")
        };
        assert_sent!(approval.app_name(), Some("lab-app"), "the app");
        assert!(scene.watch.tool_of(&request).is_none());
        let accept = decide(&request, ApprovalDecision::Accept);
        stage.client.call(accept).await.expect("accept");
        let told = &stage.answers_to("app").await[0];
        assert_sent!(told["action"], "accept", "the answer");
        scene.run(&message, RunStatus::Completed).await;
        stage.finish().await;
    })
    .await;
}

/// A mode is the thread's, set when it is made or changed later, and the next turn starts the
/// provider in it. Whether a tool then asks is the provider's own choice, and T3 Code raises
/// every request that comes, in full access too.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn each_mode_starts_the_provider_in_its_own() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let cases = [
            (RuntimeMode::FullAccess, "bypassPermissions"),
            (RuntimeMode::Auto, "auto"),
            (RuntimeMode::AutoAcceptEdits, "acceptEdits"),
            (RuntimeMode::ApprovalRequired, "default"),
        ];
        for (mode, provider_mode) in cases {
            let name = provider_mode.to_lowercase();
            // Made in another mode, so that what the provider starts in is what was set.
            let made = match mode {
                RuntimeMode::ApprovalRequired => RuntimeMode::FullAccess,
                _ => RuntimeMode::ApprovalRequired,
            };
            let mut scene = stage.scene(made).await;
            let set = Command::ThreadRuntimeModeSet {
                thread_id: scene.thread.clone(),
                runtime_mode: mode,
            };
            dispatch(&stage.client, set).await;
            let before = stage.lab.scripted_received().len();
            let more = json!({ "decision_reason": "a rule of the owner" });
            let steps = one_tool(&name, "Bash", &command("printf lab"), more);
            stage.play(&scene, &name, &steps).await;
            let request = scene.request().await;
            let Ask::Approval(approval) = request.ask() else {
                panic!("no approval")
            };
            let overridden = approval.full_access_override().is_some();
            assert_eq!(overridden, matches!(mode, RuntimeMode::FullAccess));
            let notes = stage.lab.scripted_received();
            let started: Vec<&Value> = notes[before..]
                .iter()
                .filter(|note| note["kept"] == true)
                .map(|note| &note["started"])
                .collect();
            let [started] = &started[..] else {
                panic!("the turn started the provider {} times", started.len())
            };
            let has = |argument: &str| {
                let started = started.as_array().expect("a list");
                started.iter().any(|one| one == argument)
            };
            assert!(
                has(&format!("--permission-mode={provider_mode}")),
                "{provider_mode} is not the mode the provider started in"
            );
            assert!(
                has("--permission-prompt-tool=stdio"),
                "{provider_mode} cannot ask"
            );
            assert_eq!(
                has("--allow-dangerously-skip-permissions"),
                matches!(mode, RuntimeMode::FullAccess)
            );
            let accept = decide(&request, ApprovalDecision::Accept);
            stage.client.call(accept).await.expect("accept");
        }
        stage.finish().await;
    })
    .await;
}

/// "Stop the task" on a question is a stop of the thread. The question ends unanswered, the run
/// is interrupted, and the next message is answered.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_stop_ends_the_turn_and_the_question_it_waits_on() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let mut scene = stage.scene(RuntimeMode::FullAccess).await;
        let steps = one_tool("stop", "AskUserQuestion", &questions(), json!({}));
        let message = stage.play(&scene, "stop", &steps).await;
        let request = scene.request().await;
        let stop = Command::ThreadStop {
            thread_id: scene.thread.clone(),
            reason: None,
        };
        dispatch(&stage.client, stop).await;
        let ended = scene.end_of(&request).await;
        assert_sent!(
            ended,
            (Some(RequestStatus::Cancelled), None),
            "how it ended"
        );
        scene.run(&message, RunStatus::Interrupted).await;
        let next = stage.say(&scene, "go on").await;
        scene.run(&next, RunStatus::Completed).await;
        stage.finish().await;
    })
    .await;
}

/// The provider takes a request back: it ends with no answer, and the turn goes on.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_request_the_provider_takes_back_ends_unanswered() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let mut scene = stage.scene(RuntimeMode::ApprovalRequired).await;
        let input = command("printf lab");
        let back = json!({ "type": "control_cancel_request", "request_id": "ask-back" });
        let steps = [
            uses("back", "Bash", &input),
            asks("back", "Bash", &input, json!({})),
            on_cue("back"),
            back.to_string(),
            // T3 Code answers it all the same.
            waits(),
            on_cue("done"),
            gave("back"),
            ends(None),
        ];
        let message = stage.play(&scene, "back", &steps).await;
        let request = scene.request().await;
        stage.cue("back");
        let ended = scene.end_of(&request).await;
        assert_sent!(
            ended,
            (Some(RequestStatus::Cancelled), None),
            "how it ended"
        );
        let late = decide(&request, ApprovalDecision::Accept);
        let refused = stage.client.call(late).await.expect_err("a late answer");
        assert_sent!(
            RequestRefusal::read(&refused),
            Some(RequestRefusal::Ended(RequestStatus::Cancelled)),
            "the refusal"
        );
        stage.cue("done");
        scene.run(&message, RunStatus::Completed).await;
        stage.finish().await;
    })
    .await;
}

/// `server.updateSettings` for the one setting that says whether a turn a restart cut goes on by
/// itself. The adapter has no type for it: the owner decides it, not the node.
#[derive(Serialize)]
struct GoOnAfterRestart {
    patch: Value,
}

impl Rpc for GoOnAfterRestart {
    const TAG: &'static str = "server.updateSettings";
    type Response = Value;
}

async fn go_on_after_restart(stage: &Stage, on: bool) {
    let admin = stage
        .lab
        .client(&[Scope::OrchestrationRead, Scope::SettingsWrite])
        .await;
    let patch = json!({ "continueThreadsAfterServerUpdate": on });
    admin
        .call(GoOnAfterRestart { patch })
        .await
        .expect("the setting");
}

/// What a restart leaves of an approval and of a question that waited, for one that T3 Code was
/// told of and for one that came as a crash. The approval is over and its command never runs. The
/// question still waits, now for an answer that begins a new turn, and can be put aside.
async fn a_restart_with_requests_waiting(bin: Binary, crash: bool, approval_ends: RequestStatus) {
    let mut stage = Stage::start(&bin).await;
    let mut approval = stage.scene(RuntimeMode::ApprovalRequired).await;
    let steps = one_tool("approve", "Bash", &command("printf lab"), json!({}));
    let asked = stage.play(&approval, "approve", &steps).await;
    let to_approve = approval.request().await;
    let mut question = stage.scene(RuntimeMode::FullAccess).await;
    let steps = one_tool("ask", "AskUserQuestion", &questions(), json!({}));
    let questioned = stage.play(&question, "ask", &steps).await;
    let to_answer = question.request().await;
    let mut aside = stage.scene(RuntimeMode::FullAccess).await;
    stage.play(&aside, "ask", &steps).await;
    aside.request().await;

    stage.restart(crash).await;

    approval.reopen(&stage).await;
    let ended = approval.end_of(&to_approve).await;
    assert_sent!(
        ended,
        (Some(approval_ends.clone()), None),
        "how the approval ended"
    );
    let late = decide(&to_approve, ApprovalDecision::Accept);
    let refused = stage.client.call(late).await.expect_err("a late answer");
    assert_sent!(
        RequestRefusal::read(&refused),
        Some(RequestRefusal::Ended(approval_ends)),
        "the refusal"
    );

    question.reopen(&stage).await;
    let kept = question.request().await;
    assert_sent!(kept.id(), to_answer.id(), "the question that is kept");
    assert_sent!(
        kept.response_capability(),
        &ResponseCapability::Message,
        "how it is answered"
    );
    stage
        .client
        .call(answers(&kept))
        .await
        .expect("the answers");
    let mut unsent = Vec::new();
    let begun = question
        .until("a new turn for the answers", |change| match change {
            TurnChange::Message(message) if message.role == Role::User => {
                unsent.push((message.id.clone(), message.creation_source.clone()));
                None
            }
            TurnChange::Run(run) if run.message_id != questioned && run.status.ended() => {
                Some(run.clone())
            }
            _ => None,
        })
        .await;
    assert_sent!(
        begun.status,
        RunStatus::Completed,
        "the turn the answers began"
    );
    // The answers show as a message of the owner's that nobody sent.
    assert_sent!(
        unsent.last(),
        Some(&(begun.message_id, CreationSource::Server)),
        "the message of that turn"
    );

    aside.reopen(&stage).await;
    let kept = aside.request().await;
    let dismiss = kept.dismiss().expect("a question of a turn that is over");
    let dismiss = dismiss.with_command_id(CommandId::random());
    let first = stage.client.call(dismiss.clone()).await;
    let id = dismiss.command_id().clone();
    let again = kept.dismiss().expect("the same question");
    let again = stage.client.call(again.with_command_id(id)).await;
    let first = first.expect("the dismiss");
    assert_sent!(again.expect("the same dismiss"), first, "the receipt");
    let given = GivenAnswer::Decision {
        decision: ApprovalDecision::Cancel,
        feedback: None,
    };
    let ended = aside.end_of(&kept).await;
    assert_sent!(
        ended,
        (Some(RequestStatus::Resolved), Some(given)),
        "the dismiss"
    );

    // The turn that waited is over, nothing went on with it, and the bot still answers.
    let next = stage.say(&approval, "go on").await;
    approval.run(&next, RunStatus::Completed).await;
    let runs = &approval.runs;
    assert!(
        runs.iter().all(|run| run.continues.is_none()),
        "a turn went on by itself"
    );
    let cut = runs.iter().rev().find(|run| run.message_id == asked);
    assert_sent!(
        cut.map(|run| &run.status),
        Some(&RunStatus::Cancelled),
        "the turn that waited"
    );
    let told = stage.lab.scripted_received();
    let allowed = told
        .iter()
        .any(|note| note["answer"]["response"]["response"]["behavior"] == "allow");
    assert!(!allowed, "a command was allowed");
    stage.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_restart_ends_a_waiting_approval_and_keeps_a_question() {
    each_binary(|bin| a_restart_with_requests_waiting(bin, false, RequestStatus::Cancelled)).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_crash_expires_a_waiting_approval_and_keeps_a_question() {
    each_binary(|bin| a_restart_with_requests_waiting(bin, true, RequestStatus::Expired)).await;
}

/// A turn cut by a restart goes on by itself, in a run that names the one it goes on with, while
/// `continueThreadsAfterServerUpdate` is on, as it is by default. With it off nothing goes on. A
/// message that waited in the queue is kept, and held until the owner sends another.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_setting_decides_whether_a_cut_turn_goes_on() {
    each_binary(|bin| async move {
        let mut stage = Stage::start(&bin).await;
        let long = [says("m", "Working."), on_cue("never"), ends(None)];
        for on in [true, false] {
            if !on {
                go_on_after_restart(&stage, false).await;
            }
            let mut scene = stage.scene(RuntimeMode::FullAccess).await;
            let message = stage.play(&scene, "long", &long).await;
            let cut = scene.run(&message, RunStatus::Running).await;
            // A turn the provider had not begun does not go on.
            scene.first_words().await;
            let queued = stage.say(&scene, "and then?").await;
            stage.restart(false).await;
            scene.reopen(&stage).await;
            if on {
                scene
                    .until("the turn to go on", |change| match change {
                        TurnChange::Run(run) => {
                            let goes_on = run.continues.as_ref() == Some(&cut.id);
                            (goes_on && run.status.ended()).then_some(())
                        }
                        _ => None,
                    })
                    .await;
                let mut late = stage.follow(scene.thread.clone()).await;
                let queued = late.run(&queued, RunStatus::Queued).await;
                assert!(queued.held, "the turn that went on let the queue go");
                continue;
            }
            let queued = scene.run(&queued, RunStatus::Queued).await;
            assert!(
                queued.held,
                "a queued message starts by itself after a restart"
            );
            // The owner's next message is answered first, and lets it go after.
            let next = stage.say(&scene, "go on").await;
            scene.run(&next, RunStatus::Completed).await;
            scene.run(&queued.message_id, RunStatus::Completed).await;
            let on_its_own = scene.runs.iter().any(|run| run.continues.is_some());
            assert!(!on_its_own, "a turn went on with the setting off");
        }
        stage.finish().await;
    })
    .await;
}

/// In full access T3 Code itself refuses a removal the provider calls dangerous, and the owner
/// never hears of it. In a mode that asks, the owner decides.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_dangerous_removal_is_refused_unasked_in_full_access_alone() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let removal = command("rm -rf ./lab");
        let more = json!({ "decision_reason": "Dangerous rm operation on ./lab" });

        let mut full = stage.scene(RuntimeMode::FullAccess).await;
        let steps = one_tool("unasked", "Bash", &removal, more.clone());
        let message = stage.play(&full, "unasked", &steps).await;
        let mut asked = false;
        full.until("the run to end", |change| match change {
            TurnChange::Request(_) => {
                asked = true;
                None
            }
            TurnChange::Run(run) if run.message_id == message => run.status.ended().then_some(()),
            _ => None,
        })
        .await;
        assert!(!asked, "the owner was asked");
        let told = &stage.answers_to("unasked").await[0];
        assert_sent!(told["behavior"], "deny", "the answer in full access");

        let mut edits = stage.scene(RuntimeMode::AutoAcceptEdits).await;
        let steps = one_tool("asked", "Bash", &removal, more);
        let message = stage.play(&edits, "asked", &steps).await;
        let request = edits.request().await;
        let decline = decide(&request, ApprovalDecision::Decline);
        stage.client.call(decline).await.expect("decline");
        edits.run(&message, RunStatus::Completed).await;
        stage.finish().await;
    })
    .await;
}
