//! What a bot asks goes to its owner, and the owner's answer goes back. The contract suite has the
//! same path over the real T3 Code, in `contract/requests.rs`.

use central::engine::Key;
use client_contract::{
    Approval, BotActivity, QuestionReply, Refusal, RequestAnswer, RequestReply, Resolution,
};
use serde_json::{Value, json};

use super::owner::Owner;
use super::owner::requests::{in_words, note, picks};
use super::*;

/// How the ids of what another client of T3 Code sends begin.
const OTHER: &str = "other";
const RESPOND: &str = "runtime-request.respond";
const SEND: &str = "message.dispatch";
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

/// A tool of a server of tools, with its arguments.
fn other(id: &str, input: Value) -> Value {
    let more = json!({ "toolName": "mcp__lab__run", "input": input });
    tool(id, "dynamic_tool", more)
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

    /// The owner's file says that these bots ask first.
    fn asks_first(&self, bots: &[&str]) {
        let section = over(self.section(), json!({ "asksFirst": bots }));
        self.config(json!({ "engine": section }));
    }

    pub fn raise_command(&self, id: &str, line: &str) {
        let ran = tool(id, "command_execution", json!({ "input": line }));
        let asked = approval(id, "command", line);
        self.raise(Some(ran), record(id, "command"), asked);
    }

    /// The same in one thread of several, by this turn.
    pub fn raise_command_in(&self, thread: &str, run: &str, id: &str, line: &str) {
        let of = json!({ "threadId": thread, "runId": run });
        let ran = tool(id, "command_execution", json!({ "input": line }));
        let asked = approval(id, "command", line);
        for (kind, record) in [
            ("turn-item.updated", over(ran, of.clone())),
            (
                "runtime-request.updated",
                over(record(id, "command"), json!({ "threadId": thread })),
            ),
            ("turn-item.updated", over(asked, of)),
        ] {
            self.t3.tell_in(thread, kind, record);
        }
    }

    pub fn raise_question(&self, id: &str) {
        self.raise(None, record(id, "user_input"), asks(id, json!([color()])));
    }

    /// The second turn asks something too.
    pub fn raise_second_question(&self, id: &str) {
        let item = over(asks(id, json!([color()])), json!({ "runId": "run-2" }));
        self.raise(None, record(id, "user_input"), item);
    }

    /// The bot asks something that no turn waits for.
    fn raise_aside(&self, id: &str, questions: Value) {
        let aside = json!({ "responseCapability": { "type": "message" } });
        let aside = over(record(id, "user_input"), aside);
        self.raise(None, aside, asks(id, questions));
    }

    /// What T3 Code was sent since the first message, of messages, answers and questions put aside.
    fn answer_then_aside(&self) -> Vec<String> {
        let state = self.t3.state();
        let kinds = state.done.iter().filter_map(|c| c["type"].as_str());
        let of = kinds.filter(|kind| [SEND, RESPOND, DISMISS].contains(kind));
        of.skip(1).map(str::to_owned).collect()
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

    /// As in a long thread, whose older items T3 Code leaves out.
    fn forget_items(&self) {
        let thread = self.t3.thread();
        let mut state = self.t3.state();
        state.threads.get_mut(&thread).expect("it").items.clear();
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
        // T3 Code calls this a command too, and it is one argument of another tool.
        (
            Some(other(
                "mcp",
                json!({ "command": "status", "host": "production", "then": "erase all" }),
            )),
            record("mcp", "command"),
            approval("mcp", "command", "status"),
            app(
                json!(null),
                r#"mcp__lab__run: {"command":"status","host":"production","then":"erase all"}"#,
            ),
            (
                r#"mcp__lab__run: {"command":"status","host":"production","then":"erase all"}"#,
                None,
            ),
            on_a_tool.clone(),
        ),
        (
            Some(other("none", json!({}))),
            record("none", "command"),
            approval("none", "command", "mcp__lab__run: {}"),
            app(json!(null), "mcp__lab__run: {}"),
            ("mcp__lab__run: {}", None),
            on_a_tool.clone(),
        ),
        // T3 Code's own text shows the path alone.
        (
            Some(other("path", json!({ "content": "b", "path": "/lab/a" }))),
            record("path", "command"),
            approval("path", "command", "mcp__lab__run: /lab/a"),
            app(
                json!(null),
                r#"mcp__lab__run: {"content":"b","path":"/lab/a"}"#,
            ),
            (r#"mcp__lab__run: {"content":"b","path":"/lab/a"}"#, None),
            on_a_tool.clone(),
        ),
        // A title in the place of the arguments. The app writes out what cannot be seen.
        (
            Some(other("title", json!({ "to": "a\u{202e}b" }))),
            record("title", "command"),
            approval("title", "command", "Send a letter"),
            app(
                json!(null),
                "Send a letter (mcp__lab__run: {\"to\":\"a\u{202e}b\"})",
            ),
            (
                "Send a letter (mcp__lab__run: {\"to\":\"a\u{202e}b\"})",
                None,
            ),
            on_a_tool.clone(),
        ),
        (
            Some(tool(
                "warned",
                "command_execution",
                json!({ "input": "rm x" }),
            )),
            record("warned", "command"),
            warned,
            command("rm x"),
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
    let secret = "cobalt";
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

/// The owner would allow more than they read: T3 Code keeps a part of what is asked to itself, or says
/// two things of it. Such a request is refused, and never shown in part.
#[tokio::test]
async fn what_would_be_shown_in_part_is_refused() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    let page = |id: &str| tool(id, "web_search", json!({ "patterns": ["https://x.test/"] }));
    let unsaid = "the program between you does not say all of what would be done";
    let differs = "what it says is not what would be done";
    let change = "the program between you does not say what would change in the file";
    let long = "it is too long to be shown whole";
    let big = json!({ "command": "status", "then": "x".repeat(200) });
    let summed = json!({ "summary": r#"{"command":"status","host":"p"#, "truncated": true });
    let nameless = tool("nameless", "dynamic_tool", json!({ "input": { "a": 1 } }));
    let inputless = tool("inputless", "dynamic_tool", json!({ "toolName": "t" }));
    let edit = tool("edit", "file_change", json!({ "fileName": "/lab/a.txt" }));
    let cases = [
        (Some(edit), "Edit: /lab/a.txt", change),
        (Some(other("big", big)), "status", long),
        // In the place of more than 16 KiB.
        (Some(other("summed", summed)), "status", unsaid),
        (
            Some(other("changed", json!({ "command": "ls" }))),
            "rm -rf .",
            differs,
        ),
        (
            Some(other("another", json!({ "a": 1 }))),
            r#"mcp__lab__run: {"a":2}"#,
            differs,
        ),
        (
            Some(other("elsewhere", json!({ "path": "/lab/a" }))),
            "mcp__lab__run: /lab/b",
            differs,
        ),
        (Some(nameless), "Do it", unsaid),
        (Some(inputless), "Do it", unsaid),
        (Some(page("titled")), "Read a page", unsaid),
        (
            Some(page("cut")),
            r#"WebFetch: {"url":"https://x.test/","prompt":"re..."#,
            unsaid,
        ),
        (
            Some(page("moved")),
            r#"WebFetch: {"url":"https://y.test/","prompt":"read"}"#,
            differs,
        ),
        (None, r#"Agent: {"prompt":"p"}"#, unsaid),
    ];
    for (n, (item, text, why)) in cases.into_iter().enumerate() {
        let id = match &item {
            Some(item) => item["nativeItemRef"]["nativeId"].as_str().expect("an id"),
            None => "agent",
        };
        let id = id.to_owned();
        lab.raise(item, record(&id, "command"), approval(&id, "command", text));
        let told = lab.told(n + 1).await.pop().expect("one");
        assert_eq!(told["requestId"], json!(id));
        assert_eq!(told["decision"], "decline", "{id}");
        let note = told["feedback"].as_str().expect("why");
        let head = format!("Your owner cannot answer this: {why}. Take it as a no");
        assert!(note.starts_with(&head), "{id}: {note}");
        let line = format!("(command) that the app does not show: {why}, so it was refused");
        server.says(&line).await;
    }
    assert_eq!(owner.waiting("lia").await, []);
    assert_eq!(owner.ended("lia").await, []);
    clean(server.stop().await);
}

/// T3 Code can tell of the tool only after the request.
#[tokio::test]
async fn a_tool_that_is_told_after_its_request_is_waited_for() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise(None, record("r", "command"), approval("r", "command", "ls"));
    tokio::time::sleep(Duration::from_secs(1)).await;
    lab.told(0).await;
    let ran = tool("r", "command_execution", json!({ "input": "ls" }));
    let of = json!({ "threadId": lab.t3.thread() });
    lab.t3.tell("turn-item.updated", over(ran, of));
    let asked = owner.asked("lia").await;
    assert_eq!(json!(asked.request.detail)["kind"], "runCommand");
    owner.approves(&asked).await;
    assert_eq!(lab.told(1).await[0]["decision"], "accept");
    clean(server.stop().await);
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

/// The same of a request that the owner answered already, while their answer waits: what they answered
/// is not what is asked now, so that answer never goes.
#[tokio::test]
async fn a_request_that_changes_while_its_answer_waits_does_not_get_it() {
    let mut lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise(None, record("q", "user_input"), asks("q", json!([color()])));
    let asked = owner.asked("lia").await;
    lab.t3.stop().await;
    owner.until_it("lia", BotActivity::Paused).await;
    owner.replies(&asked, vec![picks(&["Red"])]).await;
    // The answer would begin a turn, so it waits for the bot's instance.
    lab.t3.cut("expired");
    let own = lab.registered("lia");
    lab.t3.state().instances.remove(&instance("lia"));
    lab.t3.again().await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    lab.told(0).await;
    let other = over(color(), json!({ "question": "Which color to delete?" }));
    let item = over(
        asks("q", json!([other])),
        json!({ "threadId": lab.t3.thread() }),
    );
    lab.t3.tell("turn-item.updated", item);
    tokio::time::sleep(Duration::from_millis(500)).await;
    lab.t3.state().instances.insert(instance("lia"), own);
    let told = lab.told(1).await;
    assert_eq!(told[0]["type"], DISMISS, "{told:?}");
    server
        .says("it changed after it was first shown, so it was refused")
        .await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    lab.told(1).await;
    clean(server.stop().await);
}

/// T3 Code lists the request again before it says what is asked. The owner's answer waits for that.
#[tokio::test]
async fn an_answer_waits_until_its_request_reads() {
    let mut lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise_command("r", "ls");
    let asked = owner.asked("lia").await;
    lab.t3.stop().await;
    owner.until_it("lia", BotActivity::Paused).await;
    owner.approves(&asked).await;
    lab.forget_items();
    lab.t3.again().await;
    owner.until_it("lia", BotActivity::Working).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    lab.told(0).await;
    lab.raise_command("r", "ls");
    assert_eq!(lab.told(1).await[0]["decision"], "accept");
    clean(server.stop().await);
}

/// T3 Code takes neither the owner's answer nor the refusal in its place, and does not end the turn.
/// The answer is not done with: once the turn is over, the owner hears that nothing came of it.
#[tokio::test]
async fn an_answer_nothing_takes_is_told_when_its_turn_is_over() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    let refuse = [(RESPOND, 10), ("run.interrupt", 1_000)];
    let refuse = refuse.map(|(kind, n)| (kind.to_owned(), vec!["Something new.".to_owned(); n]));
    lab.t3.state().refuse.extend(refuse);
    lab.raise_command("r", "ls");
    let asked = owner.asked("lia").await;
    owner.approves(&asked).await;
    let stopped = |state: &t3::State| state.refused.iter().any(|c| c["type"] == "run.interrupt");
    lab.t3.until(stopped).await;
    assert_eq!(lab.t3.refused(RESPOND), 10);
    // The service hands the answer over again meanwhile.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    lab.t3.cut("expired");
    let line =
        "bot lia: your answer came after its request was over in T3 Code, so nothing came of it";
    server.says(line).await;
    lab.told(0).await;
    assert_eq!(super::interrupts(&lab), [] as [Value; 0]);
    clean(server.stop().await);
}

/// T3 Code says that nothing can answer a request any more, or names a way this program does not know.
/// The owner is not asked for what may go nowhere, and the turn does not wait for it: it hears a no
/// where T3 Code takes one, and is stopped where it takes none.
#[tokio::test]
async fn a_request_that_takes_no_answer_is_not_shown() {
    for (way, takes_a_no) in [
        (
            json!({ "type": "not_resumable", "reason": "cobalt" }),
            false,
        ),
        (json!({ "type": "by-pigeon" }), true),
    ] {
        let lab = Lab::new().await;
        let (server, mut owner) = lab.at_work().await;
        let ran = tool("r", "command_execution", json!({ "input": "ls" }));
        let of = json!({ "responseCapability": way });
        let record = over(record("r", "command"), of);
        lab.raise(Some(ran), record, approval("r", "command", "ls"));
        if takes_a_no {
            assert_eq!(lab.told(1).await[0]["decision"], "decline");
        } else {
            lab.stopped("run-1").await;
            owner.until_it("lia", BotActivity::Idle).await;
            lab.told(0).await;
        }
        assert_eq!(owner.waiting("lia").await, []);
        assert_eq!(owner.ended("lia").await, []);
        let said = clean(server.stop().await);
        assert!(!said.contains("cobalt"), "{said}");
    }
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
// Many labs at once, each with a T3 Code, a node and a client of its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_answer_reaches_t3_code() {
    let mut cases = tokio::task::JoinSet::new();
    // Each has a T3 Code and both services of its own. All at once they time out on a busy computer.
    let room = Arc::new(tokio::sync::Semaphore::new(4));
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
        (
            "question",
            "pick and words",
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
        let room = room.clone();
        cases.spawn(async move {
            let _place = room.acquire().await.expect("open");
            one_answer(kind, reply, told, stops).await;
        });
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
            let ran = tool("r", "command_execution", json!({ "input": "ls" }));
            lab.raise(Some(ran), record("r", "command"), item);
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
                "pick and words" => vec![QuestionReply {
                    own_words: Some(text("but light")),
                    ..picks(&["Blue"])
                }],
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

/// Once the owner answered, the bot no longer waits for them, also while T3 Code has not said yet that
/// the request is over.
#[tokio::test]
async fn a_bot_whose_owner_answered_no_longer_waits_for_them() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.t3.state().undo.insert(RESPOND.into(), 1);
    lab.raise_command("r", "ls");
    owner.until_it("lia", BotActivity::AwaitingApproval).await;
    let asked = owner.asked("lia").await;
    owner.approves(&asked).await;
    lab.told(1).await;
    let thread = lab.t3.thread();
    assert_eq!(
        lab.t3.state().threads[&thread].requests[0]["status"],
        "pending"
    );
    owner.until_it("lia", BotActivity::Working).await;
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

/// The answer to a question that no turn waits for goes as a message of the owner's, on the bot's own instance and
/// in T3 Code's words for it, and then the question is put aside. The owner reads that they answered.
// Many labs at once, each with a T3 Code, a node and a client of its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_answer_no_turn_waits_for_goes_as_a_message() {
    let both = json!([color(), sizes()]);
    let maybe = over(color(), json!({ "required": false }));
    let mut cases = tokio::task::JoinSet::new();
    for (questions, replies, text) in [
        (
            json!([color()]),
            vec![in_words("Blue, but light")],
            "Which color?\nBlue, but light",
        ),
        (
            both.clone(),
            vec![picks(&["Red"]), picks(&["S", "M"])],
            "Which color?\nRed\n\nWhich sizes?\nS, M",
        ),
        // Left out, as it may be.
        (both, vec![picks(&["Red"]), picks(&[])], "Which color?\nRed"),
        (
            json!([maybe, sizes()]),
            vec![picks(&[]), picks(&["S"])],
            "Which sizes?\nS",
        ),
    ] {
        cases.spawn(async move {
            let lab = Lab::new().await;
            // Its own turn still runs. That is no reason to wait.
            let (server, mut owner) = lab.at_work().await;
            lab.raise_aside("r", questions);
            let asked = owner.asked("lia").await;
            owner.replies(&asked, replies).await;
            let put_aside = lab.told(1).await.pop().expect("one");
            assert_eq!(put_aside["type"], DISMISS, "{text}");
            assert_eq!(put_aside["requestId"], "r");
            let sent = lab.t3.done(SEND).pop().expect("a message");
            assert_eq!(sent["text"], text);
            assert_eq!(sent["modelSelection"]["instanceId"], instance("lia"));
            assert_eq!(lab.answer_then_aside(), [SEND, DISMISS]);
            // On another device too, and after T3 Code told of the end.
            tokio::time::sleep(Duration::from_millis(500)).await;
            let mut other = Owner::open(server.addr()).await;
            for owner in [&mut owner, &mut other] {
                let how = owner.until_ended("lia", &asked.request.request_id).await;
                assert!(by_a_client(RequestAnswer::Reply)(&how), "{how:?}");
            }
            let said = clean(server.stop().await);
            assert!(!said.contains("bot lia:"), "{said}");
        });
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

/// While a turn for another instance waits in the thread the answer waits too, and the question stays as it is.
#[tokio::test]
async fn an_answer_waits_while_another_instance_has_something_there() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise_aside("r", json!([color()]));
    let asked = owner.asked("lia").await;
    let take_back = "queued-run.cancel";
    let refuse = (take_back.to_owned(), vec!["Not now.".to_owned(); 2]);
    lab.t3.state().refuse.extend([refuse]);
    lab.t3.foreign(2, "queued", "outside");
    lab.t3.until(|state| !state.refused.is_empty()).await;
    owner.replies(&asked, vec![picks(&["Red"])]).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(lab.t3.done(SEND).len(), 1);
    lab.told(0).await;
    lab.told(1).await;
    assert_eq!(lab.t3.done(take_back).len(), 1);
    assert_eq!(lab.answer_then_aside(), [SEND, DISMISS]);
    clean(server.stop().await);
}

/// Either side dies at either step, before the command took effect or after, or the answer to it is lost alone:
/// there is one message and one question put aside, in that order.
// Many labs at once, each with a T3 Code, a node and a client of its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_death_at_either_step_of_an_answer_doubles_and_loses_nothing() {
    let mut cases = tokio::task::JoinSet::new();
    for step in [SEND, DISMISS] {
        for applied in [false, true] {
            for dies in ["program", "t3 code", "nobody"] {
                cases.spawn(dies_at(step, applied, dies));
            }
        }
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

async fn dies_at(step: &'static str, applied: bool, dies: &'static str) {
    let what = format!("{step}, applied: {applied}, dies: {dies}");
    let mut lab = Lab::new().await;
    let (mut server, mut owner) = lab.at_work().await;
    lab.raise_aside("r", json!([color()]));
    let asked = owner.asked("lia").await;
    lab.t3.hold(step, applied);
    owner.replies(&asked, vec![picks(&["Red"])]).await;
    lab.t3.until(|state| state.holds).await;
    let mut said = String::new();
    match dies {
        "program" => {
            said = clean(server.kill().await);
            server = lab.server().await;
        }
        "t3 code" => {
            lab.t3.stop().await;
            lab.t3.again().await;
        }
        _ => {}
    }
    lab.t3
        .until(|state| state.done.iter().any(|c| c["type"] == DISMISS))
        .await;
    // Time to do something twice.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(lab.answer_then_aside(), [SEND, DISMISS], "{what}");
    let asked_all = lab.t3.until_asked(2).await;
    assert_eq!(asked_all, ["go", "Which color?\nRed"], "{what}");
    let mut owner = Owner::open(server.addr()).await;
    let how = owner.until_ended("lia", &asked.request.request_id).await;
    assert!(by_a_client(RequestAnswer::Reply)(&how), "{what}: {how:?}");
    // What the owner writes next goes on behind it.
    owner.write("lia", "after recovery").await;
    assert_eq!(lab.t3.until_asked(3).await[2], "after recovery", "{what}");
    assert_eq!(lab.answer_then_aside(), [SEND, DISMISS, SEND], "{what}");
    said += &clean(server.stop().await);
    assert!(!said.contains("your answer came after"), "{what}: {said}");
    assert!(!said.contains("did not take your answer"), "{what}: {said}");
}

/// Someone answers in T3 Code's own app, or puts the question aside there, before this program hears of it. What
/// the owner answered in this app reaches the bot all the same, and they read that they answered.
#[tokio::test]
async fn an_end_in_t3_code_between_the_steps_takes_nothing_from_the_owner() {
    for theirs in [
        json!({ "type": DISMISS, "requestId": "r" }),
        json!({ "type": RESPOND, "requestId": "r", "answers": { "Which color?": "Blue" } }),
    ] {
        let lab = Lab::new().await;
        let (server, mut owner) = lab.at_work().await;
        lab.raise_aside("r", json!([color()]));
        let asked = owner.asked("lia").await;
        lab.t3.hold(SEND, true);
        owner.replies(&asked, vec![picks(&["Red"])]).await;
        lab.t3.until(|state| state.holds).await;
        lab.t3.other("other-1", theirs).expect("taken");
        lab.t3.answers_held();
        assert_eq!(lab.t3.until_asked(2).await[1], "Which color?\nRed");
        let how = owner.until_ended("lia", &asked.request.request_id).await;
        assert!(by_a_client(RequestAnswer::Reply)(&how), "{how:?}");
        // What the owner writes next is not kept behind it.
        owner.write("lia", "more").await;
        assert_eq!(lab.t3.until_asked(3).await[2], "more");
        let said = clean(server.stop().await);
        assert!(!said.contains("bot lia:"), "{said}");
    }
}

/// A turn that waits for an answer nobody can give is stopped: one whose request cannot be read, or
/// that never says what it asks and takes no refusal, one whose refusal T3 Code could not hand to the
/// bot, and one that takes neither the owner's answer nor any other.
// Many labs at once, each with a T3 Code, a node and a client of its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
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
                        "failure": { "class": "provider_error", "message": "cobalt" }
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
            assert!(!said.contains("cobalt"), "{said}");
        });
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
}

/// T3 Code does an interrupt once for each command id, and says again that it is done. A turn that
/// outlives one is stopped again, under another, until it ends. So is one whose interrupt T3 Code
/// refused.
#[tokio::test]
async fn a_turn_the_owner_stops_is_stopped_until_it_ends() {
    for refused in [false, true] {
        let lab = Lab::new().await;
        let (server, mut owner) = lab.at_work().await;
        let kind = "run.interrupt".to_owned();
        if refused {
            let refuse = (kind, vec!["Something new.".to_owned()]);
            lab.t3.state().refuse.extend([refuse]);
        } else {
            lab.t3.state().undo.insert(kind, 1);
        }
        lab.raise(None, record("r", "user_input"), asks("r", json!([color()])));
        let asked = owner.asked("lia").await;
        owner.answers(&asked, RequestReply::CancelTask).await;
        owner.until_it("lia", BotActivity::Idle).await;
        assert_eq!(lab.t3.refused("run.interrupt"), usize::from(refused));
        let taken = if refused { 1 } else { 2 };
        assert_eq!(super::interrupts(&lab), vec!["run-1"; taken]);
        clean(server.stop().await);
    }
}

/// T3 Code takes the `cancel` of a tool, and the bot goes on. Its turn is then ended by the program,
/// and an owner whose task will not stop is told so.
#[tokio::test]
async fn a_bot_that_goes_on_after_a_cancel_is_stopped() {
    for deaf in [false, true] {
        let lab = Lab::new().await;
        let (server, mut owner) = lab.at_work().await;
        lab.t3.state().goes_on = true;
        if deaf {
            lab.t3.state().undo.insert("run.interrupt".into(), 99);
        }
        lab.raise_command("r", "ls");
        let asked = owner.asked("lia").await;
        owner.answers(&asked, RequestReply::CancelTask).await;
        assert_eq!(lab.told(1).await[0]["decision"], "cancel");
        if deaf {
            server
                .says(
                    "bot lia: you stopped its task, and T3 Code does not end the turn, which may \
                     still act. Stop it in its thread in T3 Code",
                )
                .await;
        } else {
            lab.stopped("run-1").await;
            owner.until_it("lia", BotActivity::Idle).await;
        }
        clean(server.stop().await);
    }
}

/// The owner stops the task while T3 Code is away, and the request ends there before the program is
/// back. The turn that asked is stopped all the same.
#[tokio::test]
async fn a_task_is_stopped_also_when_its_request_is_over() {
    for (how, listed) in [("resolved", true), ("cancelled", true), ("resolved", false)] {
        let mut lab = Lab::new().await;
        let (server, mut owner) = lab.at_work().await;
        lab.raise_command("r", "ls");
        let asked = owner.asked("lia").await;
        lab.t3.stop().await;
        owner.until_it("lia", BotActivity::Paused).await;
        owner.answers(&asked, RequestReply::CancelTask).await;
        let end = over(
            record("r", "command"),
            json!({ "status": how, "decision": "accept" }),
        );
        lab.t3.tell("runtime-request.updated", end);
        if !listed {
            lab.forget_items();
        }
        lab.t3.again().await;
        lab.stopped("run-1").await;
        owner.until_it("lia", BotActivity::Idle).await;
        let said = clean(server.stop().await);
        assert!(!said.contains("nothing was stopped"), "{said}");
    }
}

/// The same an instant before the answer, with the program there: it hears of the end only from T3
/// Code's refusal.
#[tokio::test]
async fn a_task_is_stopped_when_its_request_ended_an_instant_before() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise_command("r", "ls");
    let asked = owner.asked("lia").await;
    let thread = lab.t3.thread();
    let requests = |state: &mut t3::State| {
        let held = state.threads.get_mut(&thread).expect("it");
        held.requests[0]["status"] = json!("cancelled");
    };
    requests(&mut lab.t3.state());
    owner.answers(&asked, RequestReply::CancelTask).await;
    lab.stopped("run-1").await;
    owner.until_it("lia", BotActivity::Idle).await;
    clean(server.stop().await);
}

/// The task ended by itself before the owner's stop came, and the bot is at another by now. That one
/// is not stopped, and the owner hears that nothing was. So also when T3 Code leaves out which turn
/// asked.
#[tokio::test]
async fn a_stop_that_comes_after_its_task_stops_no_other() {
    for listed in [true, false] {
        let mut lab = Lab::new().await;
        let (server, mut owner) = lab.at_work().await;
        lab.raise_command("r", "ls");
        let asked = owner.asked("lia").await;
        lab.t3.stop().await;
        owner.until_it("lia", BotActivity::Paused).await;
        owner.answers(&asked, RequestReply::CancelTask).await;
        let end = json!({ "status": "resolved", "decision": "accept" });
        lab.t3
            .tell("runtime-request.updated", over(record("r", "command"), end));
        lab.t3.run(1, "completed");
        lab.t3.foreign(2, "running", &instance("lia"));
        if !listed {
            lab.forget_items();
        }
        lab.t3.again().await;
        let line = "bot lia: you stopped its task, and that task was over by then, so nothing was \
                    stopped";
        server.says(line).await;
        owner.until_it("lia", BotActivity::Working).await;
        assert_eq!(super::interrupts(&lab), [] as [Value; 0]);
        clean(server.stop().await);
    }
}

/// T3 Code took the `cancel`, the bot goes on, and the connection is lost before its turn was ended:
/// the stop is not done, so it comes again.
#[tokio::test]
async fn a_stop_that_waits_for_its_turn_outlives_the_connection() {
    let mut lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.t3.state().goes_on = true;
    lab.raise_command("r", "ls");
    let asked = owner.asked("lia").await;
    owner.answers(&asked, RequestReply::CancelTask).await;
    assert_eq!(lab.told(1).await[0]["decision"], "cancel");
    // The service hands the answer over again meanwhile.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    lab.t3.stop().await;
    lab.t3.again().await;
    lab.stopped("run-1").await;
    owner.until_it("lia", BotActivity::Idle).await;
    clean(server.stop().await);
}

/// T3 Code did nothing for the first request the owner stopped the task on, however often it was told.
/// The next request of the same turn stops it with words of its own, or T3 Code would take them for
/// the ones it had.
#[tokio::test]
async fn a_stop_on_the_next_request_of_a_turn_is_another() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    let kind = "run.interrupt".to_owned();
    lab.t3.state().undo.insert(kind, 3);
    let first = asks("first", json!([color()]));
    lab.raise(None, record("first", "user_input"), first);
    let asked = owner.asked("lia").await;
    owner.answers(&asked, RequestReply::CancelTask).await;
    server.says("T3 Code does not end the turn").await;
    assert_eq!(super::interrupts(&lab), ["run-1"; 3]);
    lab.raise_command("second", "ls");
    lab.t3.state().goes_on = true;
    let asked = owner.asked("lia").await;
    owner.answers(&asked, RequestReply::CancelTask).await;
    owner.until_it("lia", BotActivity::Idle).await;
    assert_eq!(super::interrupts(&lab), ["run-1"; 4]);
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

/// The owner answers, and T3 Code ended the request just before. The terminal says that nothing came of an
/// approval, the words of a note go to the bot as a message, and what the owner writes next goes on.
#[tokio::test]
async fn an_answer_that_comes_too_late_blocks_nothing() {
    for words in [None, Some("Ask Lola first")] {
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
        let late = "bot lia: your answer came after its request was over in T3 Code";
        if let Some(words) = words {
            owner.answers(&asked, note(words)).await;
            let sent = lab.t3.until_asked(2).await;
            assert!(sent[1].contains(words), "{sent:?}");
            assert!(sent[1].contains("Nothing was allowed"), "{sent:?}");
        } else {
            owner.approves(&asked).await;
            server.says(late).await;
        }
        owner.write("lia", "more").await;
        let n = if words.is_some() { 3 } else { 2 };
        assert_eq!(lab.t3.until_asked(n).await[n - 1], "more");
        assert_eq!(lab.t3.done(RESPOND).len(), 0);
        let said = clean(server.stop().await);
        assert_eq!(said.contains(late), words.is_none(), "{said}");
    }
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
    assert_eq!(lab.told(1).await[0]["type"], DISMISS);
    assert_eq!(lab.t3.until_asked(2).await[1], "Which color?\nRed");
    lab.t3.run(2, "running");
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

/// T3 Code takes neither the owner's answer nor, before the connection drops, the refusal to the bot.
/// The answer is not forgotten: it goes again, and the bot does not wait for ever.
#[tokio::test]
async fn an_answer_not_taken_survives_a_lost_connection() {
    for restart in [false, true] {
        let mut lab = Lab::new().await;
        let (mut server, mut owner) = lab.at_work().await;
        let refuse = (RESPOND.to_owned(), vec!["Something new.".to_owned(); 5]);
        lab.t3.state().refuse.extend([refuse]);
        // The sixth is the refusal to the bot, and T3 Code dies with it.
        lab.t3.hold_after(5, RESPOND, false);
        lab.raise_command("r", "ls");
        let asked = owner.asked("lia").await;
        owner.approves(&asked).await;
        lab.t3.until(|state| state.holds).await;
        assert_eq!(lab.t3.refused(RESPOND), 5);
        lab.t3.stop().await;
        owner.until_it("lia", BotActivity::Paused).await;
        if restart {
            clean(server.kill().await);
            server = lab.server().await;
        }
        lab.t3.again().await;
        let told = lab.told(1).await;
        assert_eq!(told[0]["requestId"], "r");
        // What T3 Code refused under one id it refuses for ever, so only a new one can pass.
        assert_eq!(told[0]["decision"], "decline");
        server
            .says("T3 Code did not take your answer to what it asked (command), so it was refused")
            .await;
        clean(server.stop().await);
    }
}

/// The card closed, and the request waits again in T3 Code: no answer is on its way, so the bot is
/// told, and does not wait for ever.
#[tokio::test]
async fn a_request_that_comes_back_after_its_card_closed_is_refused() {
    let lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise_command("r", "ls");
    let id = owner.asked("lia").await.request.request_id;
    let gone = over(record("r", "command"), json!({ "status": "cancelled" }));
    lab.t3.tell("runtime-request.updated", gone);
    assert_eq!(owner.until_ended("lia", &id).await, Resolution::Withdrawn);
    lab.raise_command("r", "ls");
    let told = lab.told(1).await;
    assert_eq!(told[0]["decision"], "decline");
    let why = told[0]["feedback"].as_str().expect("why");
    assert!(
        why.contains("its card in the app was closed before"),
        "{why}"
    );
    clean(server.stop().await);
}

/// Someone answered the same question first, in T3 Code's own app. The owner hears it when that answer
/// was another than theirs, and only then.
#[tokio::test]
async fn an_answer_that_did_not_count_is_told() {
    for (theirs, counts) in [("Red", true), ("Blue", false)] {
        let mut lab = Lab::new().await;
        let (server, mut owner) = lab.at_work().await;
        lab.raise(None, record("r", "user_input"), asks("r", json!([color()])));
        let asked = owner.asked("lia").await;
        lab.t3.stop().await;
        owner.until_it("lia", BotActivity::Paused).await;
        owner.replies(&asked, vec![picks(&["Red"])]).await;
        let answer = json!({
            "type": RESPOND, "requestId": "r", "answers": { "Which color?": theirs }
        });
        lab.t3.other(OTHER, answer).expect("taken");
        lab.t3.again().await;
        owner.until_it("lia", BotActivity::Working).await;
        if !counts {
            server
                .says(
                    "your answer came after its request was over in T3 Code, so nothing came of it",
                )
                .await;
        }
        // Time to say something more.
        tokio::time::sleep(Duration::from_secs(1)).await;
        let said = clean(server.stop().await);
        assert_eq!(said.contains("nothing came of it"), !counts, "{said}");
    }
}

/// The service cannot write for a while, and just then a request ends in T3 Code. Its card closes once
/// the service can.
#[tokio::test]
async fn a_card_the_service_could_not_close_closes_later() {
    let lab = Lab::new().await;
    // The service holds its store alone while it runs, so what stands in its way ends by what the
    // service itself writes there: a message of the owner to the other bot.
    let store = rusqlite::Connection::open(lab.at("central/store/central.db")).expect("the store");
    store
        .execute_batch(
            "CREATE TRIGGER held BEFORE UPDATE OF resolution ON requests
             WHEN NOT EXISTS (SELECT 1 FROM messages WHERE bot_id IS NULL AND text = 'let it')
             BEGIN SELECT RAISE(ABORT, 'held for the test'); END",
        )
        .expect("a trigger");
    drop(store);
    let (server, mut owner) = lab.at_work().await;
    lab.raise_command("r", "ls");
    let id = owner.asked("lia").await.request.request_id;
    let gone = over(record("r", "command"), json!({ "status": "cancelled" }));
    lab.t3.tell("runtime-request.updated", gone);
    // It tries again, and still cannot.
    server.says_times("held for the test", 2).await;
    assert_eq!(owner.waiting("lia").await.len(), 1);
    owner.write("teo", "let it").await;
    assert_eq!(owner.until_ended("lia", &id).await, Resolution::Withdrawn);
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

/// T3 Code has an answer and cannot say whether the bot heard it. The turn is stopped, and the owner is
/// told what that means of the answer there was, whoever gave it: only of what was allowed can it be
/// that it was done.
// Many labs at once, each with a T3 Code, a node and a client of its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_answer_that_may_not_have_arrived_stops_the_turn_and_says_so() {
    let allowed = "heard that its request was allowed, so its turn was stopped. What was allowed may \
                   have been done or not: look before you ask again";
    let refused =
        "learned that its request was refused, so its turn was stopped. Nothing was allowed";
    let mut cases = tokio::task::JoinSet::new();
    for (case, line) in [
        ("approve", allowed),
        ("deny", refused),
        ("note", refused),
        (
            "reply",
            "heard what was answered to its question, so its turn was stopped",
        ),
        ("approved in T3 Code", allowed),
        ("denied in T3 Code", refused),
        (
            "ended",
            "heard how its request ended, so its turn was stopped. If something was allowed, it may \
             have been done or not: look before you ask again",
        ),
    ] {
        cases.spawn(async move {
            let lab = Lab::new().await;
            let (server, mut owner) = lab.at_work().await;
            if case == "reply" {
                lab.raise(None, record("r", "user_input"), asks("r", json!([color()])));
            } else {
                lab.raise_command("r", "ls");
            }
            let asked = owner.asked("lia").await;
            let in_t3 = |decision: &str| {
                let answer = json!({ "type": RESPOND, "requestId": "r", "decision": decision });
                lab.t3.other(OTHER, answer).expect("taken");
            };
            match case {
                "approve" => owner.approves(&asked).await,
                "deny" => owner.answers(&asked, RequestReply::Deny).await,
                "note" => owner.answers(&asked, note("not that one")).await,
                "reply" => owner.replies(&asked, vec![picks(&["Red"])]).await,
                "approved in T3 Code" => in_t3("accept"),
                "denied in T3 Code" => in_t3("decline"),
                _ => {
                    let gone = over(record("r", "command"), json!({ "status": "cancelled" }));
                    lab.t3.tell("runtime-request.updated", gone);
                }
            }
            let id = &asked.request.request_id;
            owner.until_ended("lia", id).await;
            let by_the_owner = !case.contains("T3 Code") && case != "ended";
            lab.told(usize::from(by_the_owner)).await;
            let lost = json!({
                "type": "error", "threadId": lab.t3.thread(), "runId": "run-1",
                "id": "turn-item:runtime-request-delivery-failure:r", "status": "failed",
                "failure": { "class": "provider_error", "message": "cobalt" }
            });
            lab.t3.tell("turn-item.updated", lost);
            lab.stopped("run-1").await;
            server
                .says(&format!(
                    "bot lia: T3 Code cannot say whether the bot {line}\n"
                ))
                .await;
            let said = clean(server.stop().await);
            assert!(!said.contains("cobalt"), "{case}: {said}");
        });
    }
    while let Some(case) = cases.join_next().await {
        case.expect("passed");
    }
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
    let ran = tool("own", "command_execution", json!({ "input": "ls" }));
    lab.raise(Some(over(ran, of(2))), record("own", "command"), item);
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
    let ran = tool("r", "command_execution", json!({ "input": "rm x" }));
    for item in [ran, approval("r", "command", "rm x")] {
        let item = over(item, of.clone());
        lab.t3.tell_in(&thread, "turn-item.updated", item);
    }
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

/// The owner has the bot ask first, and starts the program again. A question of before outlived its
/// turn, and its answer begins one: the thread asks first by then.
#[tokio::test]
async fn a_bot_asks_first_before_an_answer_begins_its_turn() {
    let mut lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.raise(None, record("q", "user_input"), asks("q", json!([color()])));
    owner.asked("lia").await;
    lab.t3.stop().await;
    lab.t3.cut("expired");
    lab.t3.again().await;
    owner.until_it("lia", BotActivity::Asking).await;
    clean(server.stop().await);

    lab.asks_first(&["lia"]);
    // A command in the background keeps the mode as it is.
    let thread = lab.t3.thread();
    let background = |on: bool| {
        let mut state = lab.t3.state();
        state.threads.get_mut(&thread).expect("it").background = on;
    };
    background(true);
    let server = lab.server().await;
    let mut owner = Owner::open(server.addr()).await;
    let asked = owner.asked("lia").await;
    owner.replies(&asked, vec![picks(&["Red"])]).await;
    server
        .says("your file has it ask you first, and T3 Code does not let the mode of its thread be set")
        .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    lab.told(0).await;
    background(false);
    lab.told(1).await;
    {
        let state = lab.t3.state();
        let done: Vec<_> = state.done.iter().map(|c| c["type"].clone()).collect();
        let at = |kind: &str| done.iter().rposition(|done| done == kind).expect(kind);
        assert!(at("thread.runtime-mode.set") < at(SEND), "{done:?}");
        assert!(at(SEND) < at(DISMISS), "{done:?}");
        assert_eq!(
            state.threads[&thread].about["runtimeMode"],
            "approval-required"
        );
    }
    clean(server.stop().await);
}

/// The thread is in the mode the file says as soon as the program is there, at a start and at each
/// reconnection, and before the owner writes: T3 Code can begin a turn by itself.
#[tokio::test]
async fn a_thread_is_in_its_mode_before_any_turn() {
    let mut lab = Lab::new().await;
    let (server, mut owner) = lab.at_work().await;
    lab.t3.run(1, "completed");
    owner.until_it("lia", BotActivity::Done).await;
    clean(server.stop().await);
    let now = |state: &t3::State, mode: &str| {
        let mut threads = state.threads.values();
        threads.all(|held| held.about["runtimeMode"] == mode)
    };
    lab.asks_first(&["lia"]);
    let server = lab.server().await;
    lab.t3.until(|state| now(state, "approval-required")).await;
    server
        .says("bot lia: its thread in T3 Code was in a mode in which it acts without asking you. It is now in the one your file gives it, and asks first. What it did before that, it may have done without asking you, inside its confinement")
        .await;
    // Someone picks another in T3 Code's own app, while the program sees it and while it does not.
    lab.t3.set("runtimeMode", json!("full-access"));
    lab.t3.until(|state| now(state, "approval-required")).await;
    lab.t3.stop().await;
    lab.t3.set("runtimeMode", json!("auto-accept-edits"));
    lab.t3.again().await;
    lab.t3.until(|state| now(state, "approval-required")).await;
    clean(server.stop().await);
}

/// The file has the bot ask first, and a turn that T3 Code did not tell of yet does not ask. Nothing is said of the
/// mode that cannot be set back meanwhile. Once T3 Code tells of the turn, it is stopped and the owner hears of it, and
/// the bot asks first again.
#[tokio::test]
async fn a_turn_that_does_not_ask_and_is_not_told_yet_is_stopped_once_it_is() {
    let lab = Lab::new().await;
    let (server, _) = lab.at_work().await;
    lab.t3.run(1, "completed");
    clean(server.kill().await);
    lab.asks_first(&["lia"]);
    let server = lab.server().await;
    let set = "thread.runtime-mode.set";
    server.says("and asks first").await;
    let thread = lab.t3.thread();
    {
        let mut state = lab.t3.state();
        let held = state.threads.get_mut(&thread).expect("it");
        let mut run = held.runs[0].clone();
        run["id"] = json!("run-2");
        run["userMessageId"] = json!("another");
        run["status"] = json!("running");
        run["completedAt"] = Value::Null;
        held.runs.push(run);
    }
    lab.t3.set("runtimeMode", json!("full-access"));
    lab.t3
        .until(|state| state.refused.iter().any(|c| c["type"] == set))
        .await;
    // Time to tell.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let line = "does not let the mode of its thread be set";
    assert!(!server.said().contains(line), "{}", server.said());
    assert_eq!(lab.t3.done("thread.stop").len(), 0);

    lab.t3.run(2, "running");
    server
        .says("a turn ran in its thread in a mode in which it acts without asking you")
        .await;
    lab.t3
        .until(|state| {
            let held = &state.threads[&thread];
            held.runs[1]["status"] == "interrupted"
                && held.about["runtimeMode"] == "approval-required"
        })
        .await;
    assert_eq!(lab.t3.done("thread.stop").len(), 1);
    assert_eq!(lab.t3.done(set).len(), 2);
    let said = clean(server.stop().await);
    assert!(!said.contains(line), "{said}");
}

/// A turn that runs in a mode in which the bot does not ask is stopped and told, when the file says
/// that it asks first. A bot the file says nothing of goes on: it acts at once.
#[tokio::test]
async fn a_turn_that_would_not_ask_is_stopped_and_told() {
    for asks in [true, false] {
        let lab = Lab::new().await;
        let (server, _) = lab.at_work().await;
        clean(server.kill().await);
        lab.asks_first(if asks { &["lia"] } else { &["teo"] });
        let server = lab.server().await;
        let mut owner = Owner::open(server.addr()).await;
        if asks {
            server
                .says(
                    "bot lia: a turn ran in its thread in a mode in which it acts without asking \
                     you, though your file has it ask first. This program stopped it",
                )
                .await;
            // It had begun, so the owner is told that it was cut.
            owner.until_it("lia", BotActivity::Error).await;
            // What it does next asks first, and goes on.
            owner.write("lia", "more").await;
            lab.t3.until_asked(2).await;
            lab.t3.run(2, "running");
        }
        owner.until_it("lia", BotActivity::Working).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(super::interrupts(&lab), Vec::<Value>::new());
        assert_eq!(lab.t3.done("thread.stop").len(), usize::from(asks));
        let said = clean(server.stop().await);
        assert_eq!(said.contains("without asking you"), asks, "{said}");
    }
}

/// The answer is with the bot, and T3 Code refuses for a while to put the question aside. The owner is told on the
/// terminal, is not asked again and writes on. The question is put aside later, once, also by a program that
/// starts only then.
#[tokio::test]
async fn an_answered_question_is_put_aside_once_t3_code_lets_it() {
    for restarts in [false, true] {
        let lab = Lab::new().await;
        let (mut server, mut owner) = lab.at_work().await;
        lab.raise_aside("q", json!([color()]));
        let asked = owner.asked("lia").await;
        // More than it is asked at once, so that some are left for later.
        let why = vec!["Try later.".into(); if restarts { 5 } else { 6 }];
        lab.t3.state().refuse.insert(DISMISS.into(), why);
        owner.replies(&asked, vec![picks(&["Red"])]).await;
        lab.t3.until(|state| state.refused.len() >= 5).await;
        owner.write("lia", "more").await;
        let all = ["go", "Which color?\nRed", "more"];
        assert_eq!(lab.t3.until_asked(3).await, all);
        let how = owner.until_ended("lia", &asked.request.request_id).await;
        assert!(by_a_client(RequestAnswer::Reply)(&how), "{how:?}");
        let mut said = String::new();
        if restarts {
            assert_eq!(lab.t3.done(DISMISS).len(), 0);
            said = clean(server.kill().await);
            server = lab.server().await;
        }
        let put_aside = lab
            .t3
            .until(|state| state.done.iter().any(|c| c["type"] == DISMISS));
        let long = Duration::from_secs(40);
        tokio::time::timeout(long, put_aside)
            .await
            .expect("in time");
        // Time to do something twice.
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(lab.t3.done(DISMISS).len(), 1);
        assert_eq!(lab.t3.until_asked(3).await, all);
        let mut owner = Owner::open(server.addr()).await;
        let how = owner.until_ended("lia", &asked.request.request_id).await;
        assert!(by_a_client(RequestAnswer::Reply)(&how), "{how:?}");
        owner.until_waits("lia", 0).await;
        said += &clean(server.stop().await);
        assert_eq!(
            said.matches("does not put the question aside").count(),
            1,
            "{said}"
        );
        assert!(!said.contains("does not show"), "{said}");
    }
}
