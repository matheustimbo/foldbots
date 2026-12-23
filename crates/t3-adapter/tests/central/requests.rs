//! What a bot asks goes to its owner, and the owner's answer goes back. The contract suite has the
//! same path over the real T3 Code, in `contract/requests.rs`.

use central::engine::Key;
use client_contract::{Approval, BotActivity, Refusal, RequestAnswer, RequestReply, Resolution};
use serde_json::{Value, json};

use super::owner::Owner;
use super::owner::requests::{in_words, note, picks};
use super::*;

/// How the ids of what another client of T3 Code sends begin.
const OTHER: &str = "other";
const RESPOND: &str = "runtime-request.respond";
const DISMISS: &str = "thread.user-input.dismiss";

/// A request as T3 Code keeps it.
pub fn record(id: &str, kind: &str) -> Value {
    let feedback = !["user_input", "mcp-elicitation"].contains(&kind);
    json!({
        "id": id, "kind": kind, "status": "pending", "nodeId": "n",
        "responseCapability": {
            "type": "live", "providerSessionId": "p", "supportsFeedback": feedback
        },
        "nativeRequestRef": { "driver": "claudeAgent", "nativeId": id },
        "createdAt": "2026-12-22T00:00:00.000Z", "resolvedAt": null
    })
}

fn over(mut value: Value, more: Value) -> Value {
    for (field, more) in more.as_object().expect("fields") {
        value[field] = more.clone();
    }
    value
}

/// The item that says what an approval asks.
fn approval(id: &str, kind: &str, prompt: &str) -> Value {
    let options = ["cancel", "decline", "acceptForSession", "accept"];
    let options = options.map(|decision| json!({ "decision": decision, "label": decision }));
    json!({
        "type": "approval_request", "id": format!("i-{id}"), "requestId": id, "nodeId": "n",
        "runId": "run-1", "requestKind": kind, "prompt": prompt, "status": "waiting",
        "options": options
    })
}

fn asks(id: &str, questions: Value) -> Value {
    json!({
        "type": "user_input_request", "id": format!("i-{id}"), "requestId": id, "nodeId": "n",
        "runId": "run-1", "status": "waiting", "questions": questions
    })
}

/// The item of the tool that asks.
fn tool(id: &str, kind: &str, more: Value) -> Value {
    let item = json!({
        "type": kind, "id": format!("t-{id}"), "runId": "run-1", "status": "running",
        "nativeItemRef": { "driver": "claudeAgent", "nativeId": id }
    });
    over(item, more)
}

fn color() -> Value {
    json!({
        "id": "Which color?", "header": "Color", "question": "Which color?",
        "allowCustomAnswer": true, "multiSelect": false,
        "options": [
            { "label": "Red", "description": "Paint it red." },
            { "label": "Blue", "description": "Blue" }
        ]
    })
}

fn sizes() -> Value {
    json!({
        "id": "Which sizes?", "header": "Size", "question": "Which sizes?",
        "allowCustomAnswer": false, "multiSelect": true, "required": false,
        "options": [
            { "label": "S", "description": "" }, { "label": "M", "description": "" }
        ]
    })
}

impl Lab {
    /// T3 Code tells of a request in the order the real one does: the tool, the request, and then
    /// what it asks.
    fn raise(&self, tool: Option<Value>, record: Value, item: Value) {
        let of = json!({ "threadId": self.t3.thread() });
        if let Some(tool) = tool {
            self.t3.tell("turn-item.updated", over(tool, of.clone()));
        }
        self.t3.tell("runtime-request.updated", record);
        self.t3.tell("turn-item.updated", over(item, of));
    }

    fn raise_command(&self, id: &str, line: &str) {
        let ran = tool(id, "command_execution", json!({ "input": line }));
        let asked = approval(id, "command", line);
        self.raise(Some(ran), record(id, "command"), asked);
    }

    /// What this program told T3 Code of requests, once it is `n` commands.
    async fn told(&self, n: usize) -> Vec<Value> {
        let of = |done: &[Value]| -> Vec<Value> {
            let others = |c: &Value| {
                c["commandId"]
                    .as_str()
                    .is_some_and(|id| id.starts_with(OTHER))
            };
            let of = |c: &&Value| (c["type"] == RESPOND || c["type"] == DISMISS) && !others(c);
            done.iter().filter(of).cloned().collect()
        };
        self.t3.until(|state| of(&state.done).len() >= n).await;
        let told = of(&self.t3.state().done);
        assert_eq!(told.len(), n, "{told:#?}");
        told
    }

    async fn stopped(&self, run: &str) {
        self.t3
            .until(|state| state.done.iter().any(|c| c["type"] == "run.interrupt"))
            .await;
        assert_eq!(
            super::interrupts(self),
            [run],
            "not that turn alone, or more than once"
        );
        // It would hold what the owner writes next.
        assert_eq!(self.t3.done("thread.stop").len(), 0);
    }
}

/// The bot asks a question, and the owner's answer has T3 Code told this kind of command.
pub async fn asks_and_is_answered(lab: &Lab, owner: &mut Owner, kind: &str) {
    lab.raise(None, record("r", "user_input"), asks("r", json!([color()])));
    let asked = owner.asked("lia").await;
    if kind == RESPOND {
        owner.replies(&asked, vec![picks(&["Red"])]).await;
    } else {
        owner.answers(&asked, RequestReply::CancelTask).await;
    }
}

fn by_a_client(answer: RequestAnswer) -> impl Fn(&Resolution) -> bool {
    move |how| matches!(how, Resolution::Client(client) if client.answer == answer)
}

fn in_t3_code(answer: RequestAnswer) -> Resolution {
    Resolution::Engine(client_contract::EngineAnswer { answer })
}

// ---------- the way out ----------

/// Each request, by the tool's own item: what the owner is shown, and the answers they are offered.
#[tokio::test]
async fn a_request_is_shown_for_what_its_tool_is() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.t3.say(1, "m1", "I will need this.", false);
    owner.until_reads("lia", |read| read.len() == 1).await;
    let command = |line: &str| json!({ "kind": "runCommand", "command": line, "directory": null, "destination": [] });
    let app =
        |app: Value, action: &str| json!({ "kind": "appPermission", "app": app, "action": action });
    let on_a_tool = vec![Refusal::Deny, Refusal::DenyWithNote, Refusal::CancelTask];
    let long = "x".repeat(300);
    let warned = over(
        approval("warned", "command", "rm x"),
        json!({
            "reason": "a rule of yours",
            "options": [
                { "decision": "decline", "label": "No" },
                { "decision": "accept", "label": "Yes", "warning": "it cannot be undone" }
            ]
        }),
    );
    let push = over(
        approval("push", "command", "Run the push hooks?"),
        json!({ "pushHooks": {
            "branch": "main", "files": [".git/hooks/pre-push"],
            "commands": [{ "name": "lint", "command": "make lint" }]
        }}),
    );
    let form = over(
        approval("form", "mcp-elicitation", "May I?"),
        json!({ "appName": "lab-app" }),
    );
    let form_kind = record("form", "mcp-elicitation");
    let cases = [
        (
            Some(tool(
                "same",
                "command_execution",
                json!({ "input": "ls -la" }),
            )),
            record("same", "command"),
            approval("same", "command", "ls -la"),
            command("ls -la"),
            ("ls -la", None),
            on_a_tool.clone(),
        ),
        (
            Some(tool("long", "command_execution", json!({ "input": long }))),
            record("long", "command"),
            approval("long", "command", &long),
            command(&long),
            ("A command of 300 characters", None),
            on_a_tool.clone(),
        ),
        (
            Some(tool("other", "command_execution", json!({ "input": "ls" }))),
            record("other", "command"),
            approval("other", "command", "rm -rf ."),
            app(json!(null), "rm -rf . (it first asked for: ls)"),
            ("rm -rf . (it first asked for: ls)", None),
            on_a_tool.clone(),
        ),
        (
            Some(tool(
                "edit",
                "file_change",
                json!({ "fileName": "/lab/a.txt" }),
            )),
            record("edit", "file-change"),
            approval("edit", "file-change", "Edit: /lab/a.txt"),
            app(json!(null), "Edit: /lab/a.txt"),
            ("Edit: /lab/a.txt", None),
            on_a_tool.clone(),
        ),
        (
            Some(tool(
                "web",
                "web_search",
                json!({ "patterns": ["https://x.test/"] }),
            )),
            record("web", "command"),
            approval("web", "command", r#"WebFetch: {"url":"https://x.test/"}"#),
            app(json!(null), r#"WebFetch: {"url":"https://x.test/"}"#),
            (r#"WebFetch: {"url":"https://x.test/"}"#, None),
            on_a_tool.clone(),
        ),
        // T3 Code calls this a command too, and it is the input of another tool.
        (
            Some(tool(
                "mcp",
                "dynamic_tool",
                json!({ "toolName": "mcp__lab__run", "input": { "command": "ls" } }),
            )),
            record("mcp", "command"),
            approval("mcp", "command", "ls"),
            app(json!(null), "ls (mcp__lab__run)"),
            ("ls (mcp__lab__run)", None),
            on_a_tool.clone(),
        ),
        (
            None,
            record("agent", "command"),
            approval("agent", "command", r#"Agent: {"prompt":"p"}"#),
            app(json!(null), r#"Agent: {"prompt":"p"}"#),
            (r#"Agent: {"prompt":"p"}"#, None),
            on_a_tool.clone(),
        ),
        (
            None,
            record("warned", "command"),
            warned,
            app(json!(null), "rm x"),
            ("rm x", Some("a rule of yours\nit cannot be undone")),
            on_a_tool.clone(),
        ),
        (
            None,
            record("push", "command"),
            push,
            app(
                json!(null),
                "Run the push hooks? (main; .git/hooks/pre-push, lint: make lint)",
            ),
            (
                "Run the push hooks? (main; .git/hooks/pre-push, lint: make lint)",
                None,
            ),
            on_a_tool.clone(),
        ),
        (
            None,
            record("wordy", "user_input"),
            asks("wordy", json!([over(color(), json!({ "question": long }))])),
            json!({ "kind": "questions", "questions": [{
                "header": "Color", "prompt": long, "multiple": false, "ownWords": true,
                "required": true, "options": [
                    { "label": "Red", "description": "Paint it red." },
                    { "label": "Blue", "description": "" }
                ]
            }]}),
            ("Color", None),
            vec![Refusal::CancelTask],
        ),
        (
            None,
            form_kind,
            form,
            app(json!("lab-app"), "May I?"),
            ("May I?", None),
            vec![Refusal::Deny, Refusal::CancelTask],
        ),
        (
            None,
            record("one", "user_input"),
            asks("one", json!([color()])),
            json!({ "kind": "questions", "questions": [{
                "header": "Color", "prompt": "Which color?", "multiple": false, "ownWords": true,
                "required": true, "options": [
                    { "label": "Red", "description": "Paint it red." },
                    { "label": "Blue", "description": "" }
                ]
            }]}),
            ("Which color?", None),
            vec![Refusal::CancelTask],
        ),
        (
            None,
            over(
                record("two", "user_input"),
                json!({ "responseCapability": { "type": "message" } }),
            ),
            asks("two", json!([color(), sizes()])),
            json!({ "kind": "questions", "questions": [
                {
                    "header": "Color", "prompt": "Which color?", "multiple": false,
                    "ownWords": true, "required": true, "options": [
                        { "label": "Red", "description": "Paint it red." },
                        { "label": "Blue", "description": "" }
                    ]
                },
                {
                    "header": "Size", "prompt": "Which sizes?", "multiple": true,
                    "ownWords": false, "required": false, "options": [
                        { "label": "S", "description": "" }, { "label": "M", "description": "" }
                    ]
                }
            ]}),
            ("Color, Size", None),
            vec![Refusal::Dismiss, Refusal::CancelTask],
        ),
    ];
    for (tool, record, item, detail, (summary, reason), refusals) in cases {
        let of = record["id"].as_str().expect("an id").to_owned();
        lab.raise(tool, record.clone(), item);
        let asked = owner.asked("lia").await.request;
        assert_eq!(json!(asked.detail), detail, "{of}");
        assert_eq!(asked.summary.0.as_str(), summary, "{of}");
        let why = asked.reason.as_ref().map(|reason| reason.0.as_str());
        assert_eq!(why, reason, "{of}");
        let once = match detail["kind"] == "questions" {
            true => Approval::Reply,
            false => Approval::ApproveOnce,
        };
        assert_eq!(*asked.approvals, [once], "{of}");
        assert_eq!(*asked.refusals, refusals[..], "{of}");
        assert_eq!(asked.recommended, None, "{of}");
        let place = owner.waiting("lia").await[0].place.clone();
        let after = place.expect("a place").after;
        assert!(after.is_some(), "{of}: asked before what the bot said");
        let gone = over(record, json!({ "status": "cancelled" }));
        lab.t3.tell("runtime-request.updated", gone);
        owner.until_ended("lia", &asked.request_id).await;
    }
    lab.told(0).await;

    // The central service holds so many of one bot.
    for n in 1..=9 {
        lab.raise_command(&format!("many-{n}"), "ls");
    }
    let told = lab.told(1).await;
    assert_eq!(told[0]["requestId"], "many-9");
    let why = told[0]["feedback"].as_str().expect("why");
    assert!(why.contains("too many requests wait already"), "{why}");
    owner.until_waits("lia", 8).await;
    clean(server.stop().await);
}

/// What the owner cannot be shown is refused at T3 Code, the bot is told why, and so is the terminal.
/// The words of the request are in neither.
#[tokio::test]
async fn what_cannot_be_shown_is_refused_and_the_bot_is_told_why() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    let secret = "4711";
    let option = |label: &str| json!({ "label": label, "description": "" });
    let long = format!("{secret}{}", "x".repeat(32_800));
    let again = "Go on without it";
    let cases = [
        (
            over(
                approval("good", "command", secret),
                json!({ "options": [
                    { "decision": "decline", "label": "No" },
                    { "decision": "acceptAlways", "label": "Always" }
                ]}),
            ),
            "it can only be allowed for good, and not once",
            again,
        ),
        (
            over(approval("blank", "command", " "), json!({})),
            "it does not say what is wanted",
            "Ask again in clearer words, or go on without it",
        ),
        (
            approval("long", "command", &long),
            "it is too long to be shown whole",
            "Ask again for less at a time, or go on without it",
        ),
        (
            asks(
                "twice",
                json!([over(
                    color(),
                    json!({ "options": [option("A"), option("A")] })
                )]),
            ),
            "two options of a question have the same name",
            "Ask again in clearer words, or go on without it",
        ),
        (
            asks(
                "least",
                json!([over(
                    color(),
                    json!({ "multiSelect": true, "minSelections": 2 })
                )]),
            ),
            "it wants a number of options picked, which the app cannot say",
            again,
        ),
    ];
    let mut n = 0;
    for (item, why, go_on) in cases {
        let id = item["requestId"].as_str().expect("an id").to_owned();
        let questions = item["type"] == "user_input_request";
        let kind = if questions { "user_input" } else { "command" };
        let ran = tool(&id, "command_execution", json!({ "input": item["prompt"] }));
        lab.raise((!questions).then_some(ran), record(&id, kind), item);
        n += 1;
        let told = lab.told(n).await.pop().expect("one");
        let words = match questions {
            true => &told["answers"]["Which color?"],
            false => &told["feedback"],
        };
        let note = format!(
            "Your owner cannot answer this: {why}. Take it as a no: nothing was allowed. {go_on}, \
             and say in your answer what you needed and why."
        );
        assert_eq!(*words, json!(note), "{id}");
        if !questions {
            assert_eq!(told["decision"], "decline", "{id}");
        }
        let line = format!(
            "bot lia: it asked its owner something ({kind}) that the app does not show: {why}, so \
             it was refused, and the bot was told so"
        );
        server.says(&line).await;
        assert_eq!(owner.waiting("lia").await, [], "{id}");
    }
    assert_eq!(owner.ended("lia").await, []);
    let said = clean(server.stop().await);
    assert!(!said.contains(secret), "{said}");
}

/// T3 Code tells something else of a request the owner was shown. What they read is no longer what
/// would run, so the card closes and the request is refused.
#[tokio::test]
async fn a_request_that_changes_is_not_answered_as_it_was() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise_command("r", "ls");
    let id = owner.asked("lia").await.request.request_id;
    let item = over(
        approval("r", "command", "rm -rf ."),
        json!({ "threadId": lab.t3.thread() }),
    );
    lab.t3.tell("turn-item.updated", item);
    let told = lab.told(1).await;
    assert_eq!(told[0]["decision"], "decline");
    let why = told[0]["feedback"].as_str().expect("why");
    assert!(why.contains("it changed after it was first shown"), "{why}");
    assert_eq!(owner.until_ended("lia", &id).await, Resolution::Withdrawn);
    clean(server.stop().await);
}

/// A request that cannot be read is refused after ten seconds, and one that reads waits for its
/// owner as long as it takes.
#[tokio::test]
async fn only_a_request_that_does_not_read_is_given_up() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    let begun = tokio::time::Instant::now();
    lab.raise_command("read", "ls");
    lab.t3
        .tell("runtime-request.updated", record("silent", "command"));
    let asked = owner.asked("lia").await;
    let told = lab.told(1).await;
    assert!(
        begun.elapsed() >= Duration::from_secs(10),
        "{:?}",
        begun.elapsed()
    );
    assert_eq!(told[0]["requestId"], "silent");
    assert_eq!(told[0]["decision"], "decline");
    let why = told[0]["feedback"].as_str().expect("why");
    assert!(why.contains("cannot read what is asked"), "{why}");
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert_eq!(owner.waiting("lia").await.len(), 1);
    owner.approves(&asked).await;
    assert_eq!(lab.told(2).await[1]["decision"], "accept");
    clean(server.stop().await);
}

// ---------- the way back ----------

/// Each answer of the owner's, as T3 Code is told it.
#[tokio::test]
async fn each_answer_reaches_t3_code() {
    let mut cases = tokio::task::JoinSet::new();
    let decided = |decision: &str| json!({ "type": RESPOND, "decision": decision });
    let answered = |answers: Value| json!({ "type": RESPOND, "answers": answers });
    let noted = over(decided("decline"), json!({ "feedback": "not that one" }));
    for (kind, reply, told, stops) in [
        ("command", "approve", Some(decided("accept")), false),
        ("command", "deny", Some(decided("decline")), false),
        ("command", "note", Some(noted), false),
        ("command", "stop", Some(decided("cancel")), false),
        ("form", "approve", Some(decided("accept")), false),
        ("form", "deny", Some(decided("decline")), false),
        // T3 Code's `cancel` of a form ends the form, and not the turn.
        ("form", "stop", None, true),
        ("no-cancel", "stop", None, true),
        (
            "question",
            "pick",
            Some(answered(json!({ "Which color?": "Blue" }))),
            false,
        ),
        (
            "question",
            "words",
            Some(answered(json!({ "Which color?": "Blue, but light" }))),
            false,
        ),
        ("question", "stop", None, true),
        (
            "questions",
            "both",
            Some(answered(
                json!({ "Which color?": "Red", "Which sizes?": ["S", "M"] }),
            )),
            false,
        ),
        ("aside", "dismiss", Some(json!({ "type": DISMISS })), false),
        ("aside", "stop", Some(json!({ "type": DISMISS })), true),
    ] {
        cases.spawn(one_answer(kind, reply, told, stops));
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

async fn one_answer(kind: &'static str, reply: &'static str, told: Option<Value>, stops: bool) {
    let what = format!("{kind}, {reply}");
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    match kind {
        "command" => lab.raise_command("r", "ls"),
        "no-cancel" => {
            let two = json!({ "options": [
                { "decision": "decline", "label": "No" }, { "decision": "accept", "label": "Yes" }
            ]});
            let item = over(approval("r", "command", "ls"), two);
            lab.raise(None, record("r", "command"), item);
        }
        "form" => lab.raise(
            None,
            record("r", "mcp-elicitation"),
            approval("r", "mcp-elicitation", "May I?"),
        ),
        "aside" => {
            let aside = json!({ "responseCapability": { "type": "message" } });
            lab.raise(
                None,
                over(record("r", "user_input"), aside),
                asks("r", json!([color()])),
            );
        }
        "question" => lab.raise(None, record("r", "user_input"), asks("r", json!([color()]))),
        _ => lab.raise(
            None,
            record("r", "user_input"),
            asks("r", json!([color(), sizes()])),
        ),
    }
    let asked = owner.asked("lia").await;
    let by = match reply {
        "approve" => {
            owner.approves(&asked).await;
            RequestAnswer::ApproveOnce
        }
        "deny" => {
            owner.answers(&asked, RequestReply::Deny).await;
            RequestAnswer::Deny
        }
        "note" => {
            owner.answers(&asked, note("not that one")).await;
            RequestAnswer::DenyWithNote
        }
        "stop" => {
            owner.answers(&asked, RequestReply::CancelTask).await;
            RequestAnswer::CancelTask
        }
        "dismiss" => {
            owner.answers(&asked, RequestReply::Dismiss).await;
            RequestAnswer::Dismiss
        }
        _ => {
            let replies = match reply {
                "pick" => vec![picks(&["Blue"])],
                "words" => vec![in_words("Blue, but light")],
                _ => vec![picks(&["Red"]), picks(&["S", "M"])],
            };
            owner.replies(&asked, replies).await;
            RequestAnswer::Reply
        }
    };
    if let Some(told) = &told {
        let got = lab.told(1).await.pop().expect("one");
        assert_eq!(got["requestId"], "r", "{what}");
        for field in ["type", "decision", "feedback", "answers"] {
            assert_eq!(got[field], told[field], "{what}: {got}");
        }
    }
    if stops {
        lab.stopped("run-1").await;
    }
    let ends = stops || reply == "stop";
    let next = if ends {
        BotActivity::Idle
    } else {
        BotActivity::Working
    };
    owner.until_it("lia", next).await;
    let how = owner.until_ended("lia", &asked.request.request_id).await;
    assert!(by_a_client(by)(&how), "{what}: {how:?}");
    // Time to say something more.
    tokio::time::sleep(Duration::from_millis(500)).await;
    lab.told(usize::from(told.is_some())).await;
    if !stops {
        assert_eq!(lab.t3.done("thread.stop").len(), 0, "{what}");
    }
    let said = clean(server.stop().await);
    assert!(!said.contains("bot lia:"), "{what}: {said}");
}

/// While it waits for its owner the bot says so, though T3 Code says that its turn runs.
#[tokio::test]
async fn a_bot_that_waits_for_its_owner_says_so() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise_command("a", "ls");
    owner.until_it("lia", BotActivity::AwaitingApproval).await;
    let asked = owner.asked("lia").await;
    owner.approves(&asked).await;
    owner.until_it("lia", BotActivity::Working).await;
    lab.raise(None, record("q", "user_input"), asks("q", json!([color()])));
    owner.until_it("lia", BotActivity::Asking).await;
    let asked = owner.asked("lia").await;
    owner.replies(&asked, vec![picks(&["Red"])]).await;
    owner.until_it("lia", BotActivity::Working).await;
    lab.t3.run(1, "completed");
    owner.until_it("lia", BotActivity::Done).await;
    clean(server.stop().await);
}

/// T3 Code says that a request takes notes, and then takes none. The answer goes without it.
#[tokio::test]
async fn an_answer_whose_note_is_not_taken_goes_without_it() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    let why = "Feedback requires a live approval that supports it and a decline decision.";
    let refuse = (RESPOND.to_owned(), vec![why.to_owned()]);
    lab.t3.state().refuse.extend([refuse]);
    lab.raise_command("r", "ls");
    let asked = owner.asked("lia").await;
    owner.answers(&asked, note("not that one")).await;
    let told = lab.told(1).await;
    assert_eq!(told[0]["decision"], "decline");
    assert!(told[0]["feedback"].is_null(), "{told:?}");
    assert_eq!(lab.t3.refused(RESPOND), 1);
    clean(server.stop().await);
}

/// T3 Code takes no answer the owner gave, whatever its reason. The bot is told that nothing was
/// allowed, and when that is not taken either its turn is stopped.
#[tokio::test]
async fn an_answer_t3_code_never_takes_ends_as_a_no() {
    for refusals in [5, 10] {
        let lab = Lab::new().await;
        let (server, mut owner) = lab.at_work().await;
        let refuse = (
            RESPOND.to_owned(),
            vec!["Something new.".to_owned(); refusals],
        );
        lab.t3.state().refuse.extend([refuse]);
        lab.raise_command("r", "ls");
        let asked = owner.asked("lia").await;
        owner.approves(&asked).await;
        if refusals == 5 {
            let told = lab.told(1).await;
            assert_eq!(told[0]["decision"], "decline");
            assert_eq!(
                told[0]["feedback"],
                "Your owner answered this, but their answer could not be passed on. Take it as a \
                 no: nothing was allowed. Go on without it, and say in your answer what you needed \
                 and why."
            );
            server
                .says("T3 Code did not take your answer to what it asked (command), so it was")
                .await;
        } else {
            lab.stopped("run-1").await;
            server
                .says("and it takes no refusal, so its turn was stopped")
                .await;
        }
        clean(server.stop().await);
    }
}

/// A message waits for the turn, and the turn for the owner's answer: the answer goes first.
#[tokio::test]
async fn an_answer_passes_a_message_that_waits_for_the_turn() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise_command("r", "ls");
    let asked = owner.asked("lia").await;
    lab.t3.set("runtimeMode", json!("auto"));
    owner.write("lia", "more").await;
    server
        .says("does not let the mode of its thread be set now")
        .await;
    owner.approves(&asked).await;
    assert_eq!(lab.told(1).await[0]["decision"], "accept");
    assert_eq!(lab.t3.done("message.dispatch").len(), 1);
    lab.t3.run(1, "completed");
    assert_eq!(lab.t3.until_asked(2).await, ["go", "more"]);
    clean(server.stop().await);
}

/// A turn that waits for an answer nobody can give is stopped: one whose request cannot be read, or
/// that never says what it asks and takes no refusal, one whose refusal T3 Code could not hand to the
/// bot, and one that takes neither the owner's answer nor any other.
#[tokio::test]
async fn a_turn_that_would_wait_for_ever_is_stopped() {
    let mut cases = tokio::task::JoinSet::new();
    for case in [
        "strange",
        "nameless",
        "silent",
        "unconfirmed",
        "must be answered",
    ] {
        cases.spawn(async move {
            let lab = Lab::new().await;
            let (server, mut owner) = lab.at_work().await;
            let line = match case {
                "strange" | "nameless" => {
                    let mut strange = json!({ "status": "pending", "kind": { "new": 1 } });
                    if case == "strange" {
                        strange["id"] = json!("r");
                    }
                    lab.t3.tell("runtime-request.updated", strange);
                    "it asked its owner something this program does not read"
                }
                "silent" => {
                    let silent = record("r", "user_input");
                    lab.t3.tell("runtime-request.updated", silent);
                    "it asked its owner something (user_input) that the app does not show: the \
                     program between you cannot read what is asked, and it takes no refusal, so its \
                     turn was stopped"
                }
                "unconfirmed" => {
                    lab.raise(None, record("r", "command"), approval("r", "command", " "));
                    lab.told(1).await;
                    let item = json!({
                        "type": "error", "threadId": lab.t3.thread(), "runId": "run-1",
                        "id": "turn-item:runtime-request-delivery-failure:r", "status": "failed",
                        "failure": { "class": "provider_error", "message": "4711" }
                    });
                    lab.t3.tell("turn-item.updated", item);
                    "T3 Code cannot say whether the bot learned that its request was refused, so \
                     its turn was stopped"
                }
                _ => {
                    let why = "This question needs an answer. Answer it or stop the turn.";
                    let refuse = (DISMISS.to_owned(), vec![why.to_owned(); 2]);
                    lab.t3.state().refuse.extend([refuse]);
                    let aside = json!({ "responseCapability": { "type": "message" } });
                    let aside = over(record("r", "user_input"), aside);
                    lab.raise(None, aside, asks("r", json!([color()])));
                    let asked = owner.asked("lia").await;
                    owner.answers(&asked, RequestReply::Dismiss).await;
                    "T3 Code did not take your answer to what it asked (user_input), and it takes no \
                     refusal, so its turn was stopped"
                }
            };
            server.says(&format!("bot lia: {line}")).await;
            owner.until_it("lia", BotActivity::Idle).await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            lab.stopped("run-1").await;
            // What the bot does next is not stopped for it.
            owner.write("lia", "more").await;
            lab.t3.until_asked(2).await;
            lab.t3.run(2, "running");
            owner.until_it("lia", BotActivity::Working).await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            lab.stopped("run-1").await;
            let said = clean(server.stop().await);
            assert!(!said.contains("4711"), "{said}");
        });
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

/// T3 Code does an interrupt once for each command id, and says again that it is done. So one that a
/// turn outlives, in vain, must not be the last.
#[tokio::test]
async fn each_stop_of_a_turn_is_one_of_its_own() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.t3.state().undo.insert("run.interrupt".into(), 1);
    for (n, id) in ["first", "second"].into_iter().enumerate() {
        lab.raise(None, record(id, "user_input"), asks(id, json!([color()])));
        let asked = owner.asked("lia").await;
        owner.answers(&asked, RequestReply::CancelTask).await;
        let stops = |state: &t3::State| {
            let stops = state.done.iter().filter(|c| c["type"] == "run.interrupt");
            stops.count() > n
        };
        lab.t3.until(stops).await;
    }
    owner.until_it("lia", BotActivity::Idle).await;
    clean(server.stop().await);
}

/// A question that outlived its turn, and that T3 Code does not let be put aside: there is no turn
/// to stop for it, and the program does not try again and again.
#[tokio::test]
async fn a_question_no_turn_waits_for_is_left_when_it_takes_no_refusal() {
    let mut lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.t3.run(1, "completed");
    owner.until_it("lia", BotActivity::Done).await;
    let why = "This question needs an answer. Answer it or stop the turn.";
    let refuse = (DISMISS.to_owned(), vec![why.to_owned(); 9]);
    lab.t3.state().refuse.extend([refuse]);
    let aside = json!({ "responseCapability": { "type": "message" } });
    let aside = over(record("r", "user_input"), aside);
    let at_least = over(color(), json!({ "multiSelect": true, "minSelections": 2 }));
    let asks = over(asks("r", json!([at_least])), json!({ "runId": "run-1" }));
    lab.raise(None, aside, asks);
    let line = "bot lia: it asked its owner something (user_input) that the app does not show: it \
                wants a number of options picked, which the app cannot say, and it takes no \
                refusal, so it waits in its thread in T3 Code";
    server.says(line).await;
    for _ in 0..3 {
        lab.t3.set("title", json!("another"));
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(lab.t3.refused(DISMISS), 1);
    assert_eq!(lab.t3.refused("run.interrupt"), 1);
    // Nor does it say so at each connection.
    lab.t3.stop().await;
    owner.until_it("lia", BotActivity::Paused).await;
    lab.t3.again().await;
    lab.t3
        .until(|state| {
            state
                .refused
                .iter()
                .filter(|c| c["type"] == DISMISS)
                .count()
                > 1
        })
        .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let said = clean(server.stop().await);
    assert_eq!(
        said.matches("waits in its thread in T3 Code").count(),
        1,
        "{said}"
    );
}

// ---------- it ends elsewhere ----------

/// Someone answers in T3 Code's own app, or T3 Code takes the request back.
#[tokio::test]
async fn a_request_that_ends_in_t3_code_leaves_the_app() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    let decide = |decision: &str| json!({ "type": RESPOND, "decision": decision });
    let noted = over(decide("decline"), json!({ "feedback": "no" }));
    let asked = |answers: Value| json!({ "type": RESPOND, "answers": answers });
    let mut answers = 0;
    for (n, (kind, command, how)) in [
        (
            "command",
            decide("accept"),
            in_t3_code(RequestAnswer::ApproveOnce),
        ),
        (
            "command",
            decide("acceptForSession"),
            in_t3_code(RequestAnswer::ApproveForSession),
        ),
        // The contract has no word for an approval for good, and it is no refusal.
        ("command", decide("acceptAlways"), Resolution::Withdrawn),
        (
            "command",
            decide("decline"),
            in_t3_code(RequestAnswer::Deny),
        ),
        ("command", noted, in_t3_code(RequestAnswer::DenyWithNote)),
        (
            "user_input",
            asked(json!({ "Which color?": "Red" })),
            in_t3_code(RequestAnswer::Reply),
        ),
        ("command", json!(null), Resolution::Withdrawn),
        (
            "command",
            decide("cancel"),
            in_t3_code(RequestAnswer::CancelTask),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("r{n}");
        if kind == "command" {
            lab.raise_command(&id, "ls");
        } else {
            lab.raise(None, record(&id, kind), asks(&id, json!([color()])));
        }
        let asked = owner.asked("lia").await;
        if command.is_null() {
            let gone = json!({ "status": "cancelled" });
            lab.t3
                .tell("runtime-request.updated", over(record(&id, kind), gone));
        } else {
            let command = over(command, json!({ "requestId": id }));
            lab.t3
                .other(&format!("other-{id}"), command)
                .expect("taken");
            answers += 1;
        }
        let ended = owner.until_ended("lia", &asked.request.request_id).await;
        assert_eq!(ended, how, "{id}");
    }
    assert_eq!(lab.told(0).await.len(), 0, "of {answers} from another");
    clean(server.stop().await);
}

/// The owner answers, and T3 Code ended the request just before. Nothing comes of the answer, the
/// terminal says so, and what the owner writes next goes on.
#[tokio::test]
async fn an_answer_that_comes_too_late_blocks_nothing() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise_command("r", "ls");
    let asked = owner.asked("lia").await;
    // The program does not hear of the end before the answer.
    let status = json!("expired");
    let thread = lab.t3.thread();
    lab.t3
        .state()
        .threads
        .get_mut(&thread)
        .expect("it")
        .requests[0]["status"] = status;
    owner.approves(&asked).await;
    server
        .says("bot lia: your answer came after its request was over in T3 Code")
        .await;
    owner.write("lia", "more").await;
    assert_eq!(lab.t3.until_asked(2).await, ["go", "more"]);
    assert_eq!(lab.t3.done(RESPOND).len(), 0);
    clean(server.stop().await);
}

// ---------- either side starts again ----------

/// The program starts again while requests wait. Each card is the one there was, one answered in the
/// meantime is closed with that answer, and one refused before is not shown.
#[tokio::test]
async fn a_restart_of_the_program_keeps_what_waits() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise_command("stays", "ls");
    let stays = owner.asked("lia").await.request.request_id;
    lab.raise(
        None,
        record("answered", "user_input"),
        asks("answered", json!([color()])),
    );
    lab.raise_command("taken-back", "ls 2");
    owner.until_waits("lia", 3).await;
    let ids: Vec<_> = owner
        .waiting("lia")
        .await
        .into_iter()
        .map(|r| r.request_id)
        .collect();
    clean(server.kill().await);
    let answer = json!({
        "type": RESPOND, "requestId": "answered", "answers": { "Which color?": "Red" }
    });
    lab.t3.other(OTHER, answer).expect("taken");
    let gone = over(
        record("taken-back", "command"),
        json!({ "status": "cancelled" }),
    );
    lab.t3.tell("runtime-request.updated", gone);

    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    let how = owner.until_ended("lia", &ids[1]).await;
    assert_eq!(how, in_t3_code(RequestAnswer::Reply));
    assert_eq!(
        owner.until_ended("lia", &ids[2]).await,
        Resolution::Withdrawn
    );
    owner.until_it("lia", BotActivity::AwaitingApproval).await;
    let asked = owner.asked("lia").await;
    assert_eq!(asked.request.request_id, stays);
    assert_eq!(owner.waiting("lia").await.len(), 1);
    owner.approves(&asked).await;
    let told = lab.told(1).await;
    assert_eq!(
        (&told[0]["requestId"], &told[0]["decision"]),
        (&json!("stays"), &json!("accept"))
    );

    // Nothing of what is over comes back.
    clean(server.kill().await);
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    owner.until_it("lia", BotActivity::Working).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(owner.waiting("lia").await, []);
    assert_eq!(owner.ended("lia").await.len(), 3);
    lab.told(1).await;
    clean(server.stop().await);
}

/// An answer waits for the connection. The program judges nothing before T3 Code said what waits: the
/// other cards stay, and each answer arrives.
#[tokio::test]
async fn an_answer_that_waits_for_the_connection_closes_no_other_card() {
    let mut lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    for n in 1..=7 {
        lab.raise_command(&format!("r{n}"), "ls");
        owner.until_waits("lia", n).await;
    }
    for left in (0..7).rev() {
        let asked = owner.asked("lia").await;
        lab.t3.stop().await;
        owner.until_it("lia", BotActivity::Paused).await;
        owner.approves(&asked).await;
        lab.t3.again().await;
        let told = lab.told(7 - left).await;
        assert_eq!(told[6 - left]["requestId"], format!("r{}", left + 1));
        let next = match left {
            0 => BotActivity::Working,
            _ => BotActivity::AwaitingApproval,
        };
        owner.until_it("lia", next).await;
        assert_eq!(owner.waiting("lia").await.len(), left);
    }
    clean(server.stop().await);
}

/// T3 Code starts again while requests wait: what a tool asked is over, and a question stays. Its
/// answer begins a turn, and goes only while the thread is on the bot's own instance.
#[tokio::test]
async fn a_restart_of_t3_code_keeps_the_question_alone() {
    let mut lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise_command("a", "ls");
    let approval = owner.asked("lia").await.request.request_id;
    lab.raise(None, record("q", "user_input"), asks("q", json!([color()])));
    owner.until_waits("lia", 2).await;
    let question = owner.asked("lia").await;
    lab.t3.stop().await;
    owner.until_it("lia", BotActivity::Paused).await;
    assert_eq!(owner.waiting("lia").await.len(), 2);
    // Meanwhile the answer waits.
    owner.replies(&question, vec![picks(&["Red"])]).await;
    lab.t3.cut("expired");
    let own = lab.registered("lia");
    lab.t3.state().instances.remove(&instance("lia"));
    lab.t3.again().await;
    assert_eq!(
        owner.until_ended("lia", &approval).await,
        Resolution::Withdrawn
    );
    tokio::time::sleep(Duration::from_secs(2)).await;
    lab.told(0).await;
    lab.t3.state().instances.insert(instance("lia"), own);
    let told = lab.told(1).await;
    assert_eq!(told[0]["answers"], json!({ "Which color?": "Red" }));
    owner.until_it("lia", BotActivity::Working).await;
    lab.t3.say(2, "m2", "Red it is.", false);
    lab.t3.run(2, "completed");
    owner
        .until_reads_just("lia", &[Said::whole("Red it is.")])
        .await;
    clean(server.stop().await);
}

/// The same question, once T3 Code lets it be put aside, is the card there was: the bot waits for
/// it, and says so while it does nothing else.
#[tokio::test]
async fn a_question_that_outlives_its_turn_is_the_same_card() {
    let mut lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise(None, record("q", "user_input"), asks("q", json!([color()])));
    let id = owner.asked("lia").await.request.request_id;
    for killed in [false, true] {
        lab.t3.stop().await;
        owner.until_it("lia", BotActivity::Paused).await;
        if !killed {
            lab.t3.cut("cancelled");
        }
        lab.t3.again().await;
        owner.until_it("lia", BotActivity::Asking).await;
        let asked = owner.asked("lia").await.request;
        assert_eq!(asked.request_id, id);
        assert_eq!(owner.waiting("lia").await.len(), 1);
    }
    let asked = owner.asked("lia").await;
    owner.answers(&asked, RequestReply::CancelTask).await;
    assert_eq!(lab.told(1).await[0]["type"], DISMISS);
    let how = owner.until_ended("lia", &id).await;
    assert!(by_a_client(RequestAnswer::CancelTask)(&how), "{how:?}");
    clean(server.stop().await);
}

/// The thread is deleted while a request waits, or an answer.
#[tokio::test]
async fn a_request_goes_with_its_thread() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise_command("r", "ls");
    let asked = owner.asked("lia").await;
    lab.t3.delete(&lab.t3.thread());
    let id = &asked.request.request_id;
    assert_eq!(owner.until_ended("lia", id).await, Resolution::Withdrawn);
    owner.write("lia", "more").await;
    assert_eq!(lab.t3.until_asked(2).await, ["go", "more"]);
    clean(server.stop().await);
}

/// T3 Code took an answer and cannot say whether the bot heard it. The owner is told what that
/// means, and not that the request was refused.
#[tokio::test]
async fn an_answer_that_may_not_have_arrived_stops_the_turn_and_says_so() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise_command("r", "ls");
    let asked = owner.asked("lia").await;
    owner.approves(&asked).await;
    lab.told(1).await;
    let lost = json!({
        "type": "error", "threadId": lab.t3.thread(), "runId": "run-1",
        "id": "turn-item:runtime-request-delivery-failure:r", "status": "failed",
        "failure": { "class": "provider_error", "message": "4711" }
    });
    lab.t3.tell("turn-item.updated", lost);
    server
        .says("bot lia: T3 Code cannot say whether the bot got your answer to its request, so its turn was stopped")
        .await;
    lab.stopped("run-1").await;
    let said = clean(server.stop().await);
    assert!(
        !said.contains("was refused") && !said.contains("4711"),
        "{said}"
    );
}

// ---------- whose request it is ----------

/// What a turn on another instance asks is not the bot's: the owner never sees it as the bot's, and
/// nothing answers it. What the bot asks in a turn begun in T3 Code's own app is.
#[tokio::test]
async fn only_what_the_bot_asks_is_shown() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.t3.run(1, "completed");
    owner.until_it("lia", BotActivity::Done).await;
    lab.t3.foreign(2, "running", &instance("lia"));
    let of = |n: usize| json!({ "runId": format!("run-{n}") });
    let item = over(approval("own", "command", "ls"), of(2));
    lab.raise(None, record("own", "command"), item);
    let asked = owner.asked("lia").await;
    owner.approves(&asked).await;
    assert_eq!(lab.told(1).await[0]["requestId"], "own");
    lab.t3.run(2, "completed");
    owner.until_it("lia", BotActivity::Done).await;

    let item = over(approval("strange", "command", "ls"), of(3));
    lab.raise(None, record("strange", "command"), item);
    lab.t3.foreign(3, "running", "outside");
    lab.stopped("run-3").await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(owner.waiting("lia").await, []);
    assert_eq!(owner.ended("lia").await.len(), 1);
    lab.told(1).await;
    clean(server.stop().await);
}

/// T3 Code says in the request's own item which turn asks. Without that it is not known to be the
/// bot's: another turn may have left it. One that a turn waits for is refused, and one that no turn
/// waits for is not touched.
#[tokio::test]
async fn a_request_that_names_no_turn_is_not_shown() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    let nobodys = json!({ "runId": null });
    let aside = json!({ "responseCapability": { "type": "message" } });
    let aside = over(record("left", "user_input"), aside);
    lab.raise(
        None,
        aside,
        over(asks("left", json!([color()])), nobodys.clone()),
    );
    let item = over(approval("live", "command", "ls"), nobodys);
    lab.raise(None, record("live", "command"), item);
    let told = lab.told(1).await;
    assert_eq!(told[0]["requestId"], "live");
    assert_eq!(told[0]["decision"], "decline");
    tokio::time::sleep(Duration::from_secs(6)).await;
    lab.told(1).await;
    assert_eq!(super::interrupts(&lab), [] as [Value; 0]);
    assert_eq!(owner.ended("lia").await.len(), 0);
    assert_eq!(owner.waiting("lia").await.len(), 0);
    clean(server.stop().await);
}

/// Two bots, and T3 Code names a request in the thread of each alike. Each answer goes to its own.
#[tokio::test]
async fn two_requests_of_one_id_stay_two() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise_command("r", "ls");
    let lia = owner.asked("lia").await;
    owner.write("teo", "go").await;
    lab.t3.until_asked(2).await;
    let thread = lab.t3.last_thread();
    let of = json!({ "threadId": thread, "runId": "run-1" });
    let run = json!({
        "id": "run-1", "threadId": thread, "status": "running", "userMessageId": "x",
        "providerInstanceId": instance("teo")
    });
    lab.t3.tell_in(&thread, "run.updated", run);
    lab.t3
        .tell_in(&thread, "runtime-request.updated", record("r", "command"));
    let item = over(approval("r", "command", "rm x"), of);
    lab.t3.tell_in(&thread, "turn-item.updated", item);
    let teo = owner.asked("teo").await;
    owner.answers(&teo, RequestReply::Deny).await;
    owner.approves(&lia).await;
    let told = lab.told(2).await;
    let of = |thread: &str| told.iter().find(|c| c["threadId"] == thread).expect("told");
    assert_eq!(of(&thread)["decision"], "decline");
    let other = told
        .iter()
        .find(|c| c["threadId"] != json!(thread))
        .expect("told");
    assert_eq!(other["decision"], "accept");
    assert_ne!(told[0]["commandId"], told[1]["commandId"]);
    assert!(Key::parse(told[0]["commandId"].as_str().expect("an id")).is_ok());
    clean(server.stop().await);
}

// ---------- asks first ----------

/// The bots the owner's file names ask first. The others act at once, as every bot does without it.
#[tokio::test]
async fn a_bot_named_in_the_file_asks_first() {
    let lab = Lab::new().await;
    let mode = |thread: &Value| thread["runtimeMode"].clone();
    let section = over(lab.section(), json!({ "asksFirst": ["lia"] }));
    lab.config(json!({ "engine": section }));
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    for (n, (bot, runs_in)) in [("lia", "approval-required"), ("teo", "full-access")]
        .into_iter()
        .enumerate()
    {
        owner.write(bot, "go").await;
        lab.t3.until_asked(n + 1).await;
        assert_eq!(mode(&lab.t3.done("thread.create")[n]), runs_in);
    }
    clean(server.stop().await);
    // The owner changes the file: the next message puts the thread right.
    lab.config(json!({}));
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    let first = lab.t3.done("thread.create")[0]["threadId"].clone();
    owner.write("lia", "more").await;
    lab.t3.until_asked(3).await;
    let set = lab.t3.done("thread.runtime-mode.set");
    assert_eq!(set.len(), 1);
    assert_eq!(
        (&set[0]["threadId"], mode(&set[0])),
        (&first, json!("full-access"))
    );
    clean(server.stop().await);

    let section = over(lab.section(), json!({ "asksFirst": ["lia", "lua"] }));
    lab.config(json!({ "engine": section }));
    let mut server = lab.server().await;
    assert!(!server.listens());
    let said = clean(server.ended().await);
    assert!(
        said.contains("engine.asksFirst names lua, and there is no such bot"),
        "{said}"
    );
}
