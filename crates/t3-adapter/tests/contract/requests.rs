//! What a confined bot asks, answered by its owner in the app: from a client of the contract through
//! `foldbots-server` and the real T3 Code to the stand-in, and back. `central/t3.rs`, the other suite's
//! T3 Code, answers as this one does here.

use std::collections::HashSet;

use client_contract::{
    Approval, EngineAnswer, Refusal, RequestAnswer, RequestRead, RequestReply, Resolution,
};

use super::super::owner::requests::{in_words, note, picks};
use super::super::turn::{one_tool, questions};
use super::*;

const ON_A_TOOL: [Refusal; 3] = [Refusal::Deny, Refusal::DenyWithNote, Refusal::CancelTask];

impl Talk {
    /// Everything runs, and the owner's file says that the bot asks first.
    async fn start_asking(bin: &Binary) -> (Self, Server, Owner) {
        let mut talk = Self::new(bin).await;
        talk.asks_first();
        talk.start_node().await;
        let server = talk.server().await;
        let owner = talk.owner(&server).await;
        (talk, server, owner)
    }

    /// The owner's file says that the bot asks first. The central service reads it when it starts.
    pub fn asks_first(&self) {
        let file = self.lab.dir().join("central/central.json");
        let central = fs::read_to_string(&file).expect("the file");
        let mut central: Value = serde_json::from_str(&central).expect("json");
        central["engine"]["asksFirst"] = json!([BOT]);
        write(&file, &central.to_string(), 0o600);
    }

    /// The mode of each session Claude Code was started in, in order.
    fn permission_modes(&self) -> Vec<String> {
        let notes = self.notes("received.jsonl");
        let notes = notes.lines().filter(|note| note.contains("\"kept\":true"));
        let modes = notes.filter_map(|note| {
            let (_, mode) = note.split_once("--permission-mode=")?;
            Some(mode.split('"').next()?.to_owned())
        });
        modes.collect()
    }

    async fn mode(&self, thread: &ThreadId) -> Value {
        self.raw_thread(thread).await["thread"]["runtimeMode"].clone()
    }

    /// Which requests of the stand-in were answered, in order. None may be answered twice.
    fn answered_ones(&self) -> Vec<String> {
        let answers = self.answers_by_request().into_iter();
        let ids: Vec<_> = answers.map(|(id, _)| id).collect();
        let once: HashSet<_> = ids.iter().collect();
        assert_eq!(
            once.len(),
            ids.len(),
            "a request was answered twice: {ids:?}"
        );
        ids
    }

    /// Waits until the stand-in got the answer to this request. The next one can be answered by then
    /// too: what the connector refuses by itself waits for nobody.
    async fn answered(&self, id: &str) -> Value {
        soon(async {
            while !self.answered_ones().iter().any(|one| one == id) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        let mut answers = self.answers_by_request().into_iter();
        answers.find(|(one, _)| one == id).expect("one").1
    }

    /// Nobody but the owner answers what the owner was asked.
    fn waits_for_its_owner(&self, id: &str) {
        let ids = self.answered_ones();
        assert!(
            !ids.iter().any(|one| one == id),
            "{id} was answered: {ids:?}"
        );
    }

    /// How the turns of the thread stand, in order.
    pub async fn stand(&self, thread: &ThreadId) -> Vec<String> {
        let raw = self.raw_thread(thread).await;
        let runs = raw["runs"].as_array().expect("runs").iter();
        runs.map(|run| run["status"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    /// Lets a tool of [`uses_another`] ask, once T3 Code made its item of what was named first.
    async fn asks_another(&self, owner: &mut Owner, id: &str) {
        let fields = json!({ "threadId": self.thread(owner).await, "fields": ["turnItems"] });
        let client = self.lab.operator().await;
        soon(async {
            loop {
                let raw = client
                    .call(RawThread(fields.clone()))
                    .await
                    .expect("the thread");
                let mut items = raw["turnItems"].as_array().expect("items").iter();
                if items.any(|item| item["nativeItemRef"]["nativeId"] == id) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        self.cue(id);
    }

    /// How many requests the thread has had. Each names the turn that asked, which is one of these.
    async fn asked_in(&self, owner: &mut Owner, turns: usize) -> usize {
        let fields = json!({
            "threadId": self.thread(owner).await,
            "fields": ["runs", "turnItems", "runtimeRequests"]
        });
        let client = self.lab.operator().await;
        let raw = client.call(RawThread(fields)).await.expect("the thread");
        let runs = raw["runs"].as_array().expect("runs").iter();
        let runs: Vec<_> = runs.map(|run| &run["id"]).collect();
        assert_eq!(runs.len(), turns);
        let kinds = ["approval_request", "user_input_request"];
        let items = raw["turnItems"].as_array().expect("items").iter();
        let asked = items.filter(|item| kinds.iter().any(|kind| item["type"] == *kind));
        let asked: Vec<_> = asked.map(|item| &item["runId"]).collect();
        self.asked_after_their_turn_began(&raw);
        assert!(
            asked.iter().all(|run| runs.contains(run)),
            "{asked:?} of {runs:?}"
        );
        asked.len()
    }

    /// The connector goes by these times when T3 Code leaves out which turn asked.
    fn asked_after_their_turn_began(&self, raw: &Value) {
        let of = |field: &str| raw[field].as_array().expect("a list").iter();
        for request in of("runtimeRequests") {
            let asks = of("turnItems").find(|item| item["requestId"] == request["id"]);
            let run = &asks.expect("its item")["runId"];
            let began = of("runs")
                .find(|known| known["id"] == *run)
                .expect("its turn");
            let (began, asked) = (&began["startedAt"], &request["createdAt"]);
            let times = (
                began.as_str().expect("a time"),
                asked.as_str().expect("a time"),
            );
            assert!(times.0 < times.1, "{times:?}");
        }
    }

    /// The one request of the thread that waits, by T3 Code's id.
    async fn waits_in(&self, thread: &ThreadId) -> String {
        let client = self.lab.operator().await;
        let pending = GetPendingRequests::new(thread.clone());
        let pending = client.call(pending).await.expect("the requests");
        let [request] = &pending.requests[..] else {
            panic!("not one request waits")
        };
        request.id().as_str().to_owned()
    }
}

/// The steps of a turn without its end.
fn uses_it(id: &str, tool: &str, input: &Value, more: Value) -> Vec<String> {
    let mut steps = one_tool(id, tool, input, more);
    steps.pop();
    steps
}

/// A tool that is named with one command and asks for another, as after a hook changed it.
fn uses_another(id: &str, first: &str, then: &str) -> Vec<String> {
    let mut steps = uses_it(id, "Bash", &command(then), json!({}));
    steps[0] = uses(id, "Bash", &command(first));
    steps.insert(1, on_cue(id));
    steps
}

/// A tool whose request the bot waits on, and what it says after the answer.
pub fn asks_then_says(id: &str, line: &str, text: &str) -> Vec<String> {
    let mut steps = uses_it(id, "Bash", &command(line), json!({}));
    steps.extend([says("after", text), ends(None)]);
    steps
}

fn shown(asked: &RequestRead) -> Value {
    json!({
        "detail": asked.request.detail, "reason": asked.request.reason,
        "summary": asked.request.summary
    })
}

fn is_by_a_client(how: &Resolution, answer: RequestAnswer) -> bool {
    matches!(how, Resolution::Client(client) if client.answer == answer)
}

/// Each kind of request and each answer, in one turn of a bot that asks first.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn each_request_reaches_the_owner_and_each_answer_the_bot() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start_asking(&bin).await;
        let file = json!({ "file_path": "/lab/a.txt", "old_string": "a", "new_string": "b" });
        let page = json!({ "url": "https://x.test/", "prompt": "read" });
        let mcp = json!({ "command": "status", "host": "production", "then": "erase all" });
        let letter = json!({ "to": "lab", "copies": 2 });
        // T3 Code tells how an input of more than 16 KiB begins, and allows all of it.
        let padded = json!({ "command": "status", "then": "erase all", "pad": " ".repeat(17_000) });
        let agent = json!({ "description": "look", "prompt": "p", "subagent_type": "Explore" });
        let mut more_than_said = command("printf lab");
        more_than_said["dangerouslyDisableSandbox"] = json!(true);
        more_than_said["timeout"] = json!(60_000);
        let ids = [
            "yes", "no", "note", "edit", "web", "mcp", "title", "agent", "padded", "other", "ask",
            "words", "app", "app-2",
        ];
        let mut steps = Vec::new();
        for (id, tool, input, more) in [
            ("yes", "Bash", more_than_said, json!({ "decision_reason": "a rule of yours" })),
            ("no", "Bash", command("rm a"), json!({})),
            ("note", "Bash", command("rm b"), json!({})),
            ("edit", "Edit", file, json!({})),
            ("web", "WebFetch", page, json!({})),
            ("mcp", "mcp__lab__run", mcp, json!({})),
            ("title", "mcp__lab__send", letter, json!({ "title": "Send a letter" })),
            ("agent", "Agent", agent, json!({})),
            ("padded", "mcp__lab__run", padded, json!({})),
        ] {
            steps.extend(uses_it(id, tool, &input, more));
        }
        steps.extend(uses_another("other", "ls", "rm -rf ."));
        steps.extend(uses_it("ask", "AskUserQuestion", &questions(), json!({})));
        steps.extend(uses_it("words", "AskUserQuestion", &questions(), json!({})));
        steps.extend([asks_as_app("app"), waits(), asks_as_app("app-2"), waits()]);
        steps.extend([says("n", "That is all."), ends(None)]);
        talk.play(&mut owner, "asks", &steps).await;

        let run = |line: &str| {
            json!({ "kind": "runCommand", "command": line, "directory": null, "destination": [] })
        };
        let app = |app: Value, action: &str| {
            json!({ "kind": "appPermission", "app": app, "action": action })
        };
        let refused = |why: &str| json!({ "refused": why });
        for (n, (detail, reason, refusals, reply)) in [
            (run("printf lab"), json!("a rule of yours"), &ON_A_TOOL[..], None),
            (run("rm a"), json!(null), &ON_A_TOOL, Some(RequestReply::Deny)),
            (run("rm b"), json!(null), &ON_A_TOOL, Some(note("not that one"))),
            (
                refused("the program between you does not say what would change in the file"),
                json!(null),
                &ON_A_TOOL,
                None,
            ),
            (
                app(json!(null), r#"WebFetch: {"url":"https://x.test/","prompt":"read"}"#),
                json!(null),
                &ON_A_TOOL,
                Some(RequestReply::Deny),
            ),
            (
                app(
                    json!(null),
                    r#"mcp__lab__run: {"command":"status","host":"production","then":"erase all"}"#,
                ),
                json!(null),
                &ON_A_TOOL,
                None,
            ),
            (
                app(
                    json!(null),
                    r#"Send a letter (mcp__lab__send: {"to":"lab","copies":2})"#,
                ),
                json!(null),
                &ON_A_TOOL,
                None,
            ),
            (
                refused("the program between you does not say all of what would be done"),
                json!(null),
                &ON_A_TOOL,
                None,
            ),
            (
                refused("the program between you does not say all of what would be done"),
                json!(null),
                &ON_A_TOOL,
                None,
            ),
            (
                app(json!(null), "rm -rf . (it first asked for: ls)"),
                json!(null),
                &ON_A_TOOL,
                Some(RequestReply::Deny),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let id = ids[n];
            if id == "other" {
                talk.asks_another(&mut owner, id).await;
            }
            if let Some(why) = detail["refused"].as_str() {
                let got = talk.answered(id).await;
                let told = got["message"].as_str().unwrap_or_default();
                println!("refused {n}: {told}");
                assert_eq!(got["behavior"], "deny", "{n}");
                assert!(told.contains(why), "{n}: {told}");
                continue;
            }
            let asked = owner.asked(BOT).await;
            println!("asked {n}: {}", shown(&asked));
            assert_eq!(json!(asked.request.detail), detail, "{n}");
            assert_eq!(json!(asked.request.reason), reason, "{n}");
            assert_eq!(*asked.request.approvals, [Approval::ApproveOnce], "{n}");
            assert_eq!(*asked.request.refusals, *refusals, "{n}");
            owner.until_it(BOT, BotActivity::AwaitingApproval).await;
            let noted = matches!(reply, Some(RequestReply::DenyWithNote(_)));
            let allowed = reply.is_none();
            talk.waits_for_its_owner(id);
            match reply {
                None => owner.approves(&asked).await,
                Some(reply) => owner.answers(&asked, reply).await,
            }
            let got = talk.answered(id).await;
            assert_eq!(got["behavior"], if allowed { "allow" } else { "deny" }, "{n}");
            let why = got["message"].as_str().unwrap_or_default();
            assert_eq!(why.ends_with("not that one"), noted, "{n}");
            owner.until_ended(BOT, &asked.request.request_id).await;
        }

        for (id, replies, color, sizes) in [
            ("ask", vec![picks(&["Blue"]), picks(&["S", "L"])], "Blue", "S, L"),
            ("words", vec![in_words("Green, please"), picks(&["M"])], "Green, please", "M"),
        ] {
            let asked = owner.asked(BOT).await;
            println!("asked: {}", shown(&asked));
            let detail = json!(asked.request.detail);
            let of = |n: usize, field: &str| detail["questions"][n][field].clone();
            assert_eq!(of(0, "prompt"), "Which color?");
            assert_eq!((of(0, "multiple"), of(1, "multiple")), (json!(false), json!(true)));
            assert_eq!((of(0, "ownWords"), of(1, "ownWords")), (json!(true), json!(true)));
            assert_eq!(of(0, "options")[0]["description"], "Paint it red.");
            assert_eq!(*asked.request.approvals, [Approval::Reply]);
            assert_eq!(*asked.request.refusals, [Refusal::CancelTask]);
            owner.until_it(BOT, BotActivity::Asking).await;
            talk.waits_for_its_owner(id);
            owner.replies(&asked, replies).await;
            let got = &talk.answered(id).await["updatedInput"]["answers"];
            assert_eq!((&got["Which color?"], &got["Which sizes?"]), (&json!(color), &json!(sizes)));
            owner.until_ended(BOT, &asked.request.request_id).await;
        }
        for (id, allowed) in [("app", true), ("app-2", false)] {
            let asked = owner.asked(BOT).await;
            println!("asked: {}", shown(&asked));
            assert_eq!(json!(asked.request.detail), app(json!("lab-app"), "May I?"));
            assert_eq!(*asked.request.refusals, [Refusal::Deny, Refusal::CancelTask]);
            talk.waits_for_its_owner(id);
            if allowed {
                owner.approves(&asked).await;
            } else {
                owner.answers(&asked, RequestReply::Deny).await;
            }
            let got = talk.answered(id).await;
            assert_eq!(got["action"], if allowed { "accept" } else { "decline" });
            owner.until_ended(BOT, &asked.request.request_id).await;
        }
        owner
            .until_reads_just(BOT, &[Said::whole("That is all.")])
            .await;
        assert_eq!(talk.asked_in(&mut owner, 1).await, ids.len());
        assert_eq!(talk.answered_ones(), ids);
        // What T3 Code keeps to itself of a command, and gives back when it is allowed. Once it tells
        // of it, the card has to say it.
        let got = &talk.answers()[0]["updatedInput"];
        assert_eq!(got["dangerouslyDisableSandbox"], true, "{got}");
        let thread = talk.thread(&mut owner).await;
        let all = json!({ "threadId": thread, "fields": ["turnItems", "runtimeRequests"] });
        let client = talk.lab.operator().await;
        let raw = client.call(RawThread(all)).await.expect("the thread");
        let raw = raw.to_string();
        assert!(raw.contains("printf lab") && !raw.contains("dangerouslyDisableSandbox"));
        assert!(!raw.contains("\"timeout\""));
        owner.until_it(BOT, BotActivity::Done).await;
        let said = server.said();
        let lines = said.matches("bot green:").count();
        assert_eq!((lines, said.matches("does not show").count()), (3, 3), "{said}");
        talk.finish(server).await;
    })
    .await;
}

/// "Stop the task" on a tool, on a question and on a form ends the turn, and the bot answers what the
/// owner writes next.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn the_owner_stops_the_task_on_any_request() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start_asking(&bin).await;
        let thread = talk.thread(&mut owner).await;
        // Claude Code ends a turn whose tool was denied with an interrupt.
        let tool = vec![
            uses("t", "Bash", &command("rm a")),
            asks("t", "Bash", &command("rm a"), json!({})),
            waits(),
            is_cut(),
        ];
        let question = one_tool("q", "AskUserQuestion", &questions(), json!({}));
        let form = vec![asks_as_app("app"), waits(), on_cue("never"), ends(None)];
        let mut read = Vec::new();
        for (n, (name, steps)) in [("tool", tool), ("question", question), ("form", form)]
            .into_iter()
            .enumerate()
        {
            talk.play(&mut owner, name, &steps).await;
            let asked = owner.asked(BOT).await;
            owner.answers(&asked, RequestReply::CancelTask).await;
            let how = owner.until_ended(BOT, &asked.request.request_id).await;
            assert!(is_by_a_client(&how, RequestAnswer::CancelTask), "{name}");
            owner.until_it(BOT, BotActivity::Idle).await;
            let stand = talk.stand(&thread).await;
            println!("the turn whose {name} was stopped: {}", stand[2 * n]);
            assert_eq!(stand[2 * n], "interrupted", "{name}");
            if name == "tool" {
                assert_eq!(talk.answers()[0]["interrupt"], true);
            }
            owner.write(BOT, "and now?").await;
            read.push(Said::whole("ok"));
            owner.until_reads_just(BOT, &read).await;
            owner.until_it(BOT, BotActivity::Done).await;
        }
        let said = server.said();
        assert!(!said.contains("bot green:"), "{said}");
        talk.finish(server).await;
    })
    .await;
}

/// Claude Code is told to end the turn whose tool was cancelled, and goes on. The program ends it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_turn_that_outlives_its_cancel_is_ended() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start_asking(&bin).await;
        let thread = talk.thread(&mut owner).await;
        let steps = [
            uses("t", "Bash", &command("rm a")),
            asks("t", "Bash", &command("rm a"), json!({})),
            waits(),
            says("n", "I go on."),
            on_cue("never"),
            ends(None),
        ];
        talk.play(&mut owner, "deaf", &steps).await;
        let asked = owner.asked(BOT).await;
        owner.answers(&asked, RequestReply::CancelTask).await;
        assert_eq!(talk.answered("t").await["interrupt"], true);
        tokio::time::sleep(Duration::from_secs(1)).await;
        println!("a second after its cancel: {:?}", talk.stand(&thread).await);
        owner.until_it(BOT, BotActivity::Idle).await;
        assert_eq!(talk.stand(&thread).await, ["interrupted"]);
        talk.finish(server).await;
    })
    .await;
}

/// The owner has the bot ask first, and starts the program again. What ran without asking is stopped
/// and told, and the answer to a question of before begins a turn that asks.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_bot_that_is_to_ask_first_does_so_before_the_owner_writes() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start(&bin).await;
        let thread = talk.thread(&mut owner).await;
        let question = one_tool("q", "AskUserQuestion", &questions(), json!({}));
        talk.play(&mut owner, "question", &question).await;
        let id = owner.asked(BOT).await.request.request_id;
        let endpoint = talk.lab.endpoint();
        talk.lab.kill();
        owner.until_it(BOT, BotActivity::Paused).await;
        talk.lab.serve_again(&endpoint).await;
        owner.until_it(BOT, BotActivity::Asking).await;
        talk.play(&mut owner, "busy", &[on_cue("never"), ends(None)])
            .await;
        owner.until_it(BOT, BotActivity::Working).await;
        assert_eq!(talk.mode(&thread).await, "full-access");
        talk.clean(server.kill().await);

        talk.asks_first();
        let server = talk.server().await;
        let mut owner = Owner::open(server.addr()).await;
        server
            .says("a turn ran in its thread in a mode in which it acts without asking you")
            .await;
        soon(async {
            while talk.mode(&thread).await != "approval-required" {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        owner.until_it(BOT, BotActivity::Asking).await;
        let stand = talk.stand(&thread).await;
        println!("the turns before the answer: {stand:?}");
        assert_eq!(stand.last().map(String::as_str), Some("interrupted"));
        let asked = owner.asked(BOT).await;
        assert_eq!(asked.request.request_id, id);
        owner
            .replies(&asked, vec![picks(&["Red"]), picks(&["S"])])
            .await;
        owner
            .until_reads(BOT, |read| read.last() == Some(&Said::whole("ok")))
            .await;
        let modes = talk.permission_modes();
        println!("the modes Claude Code was started in: {modes:?}");
        assert_eq!(modes.last().map(String::as_str), Some("default"));
        talk.finish(server).await;
    })
    .await;
}

/// The bot takes a request back, and someone answers others in T3 Code's own app. The turn was begun
/// there too, on the bot's own instance: what it asks is the bot's.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_request_that_ends_elsewhere_leaves_the_app() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start_asking(&bin).await;
        let thread = talk.thread(&mut owner).await;
        owner.write(BOT, "hello").await;
        owner.until_reads_just(BOT, &[Said::whole("ok")]).await;
        owner.until_it(BOT, BotActivity::Done).await;
        let back = json!({ "type": "control_cancel_request", "request_id": "ask-back" });
        let mut steps = vec![
            uses("back", "Bash", &command("rm a")),
            asks("back", "Bash", &command("rm a"), json!({})),
            on_cue("back"),
            back.to_string(),
            // T3 Code answers it all the same.
            waits(),
            gave("back"),
        ];
        for id in ["accept", "session", "decline", "note"] {
            steps.extend(uses_it(id, "Bash", &command(id), json!({})));
        }
        steps.extend(uses_it("ask", "AskUserQuestion", &questions(), json!({})));
        steps.extend([says("n", "That is all."), ends(None)]);
        write(
            &talk.bot.state("away.play"),
            &(steps.join("\n") + "\n"),
            0o600,
        );
        talk.other_says(&thread, "lab-play:away", json!({})).await;

        let asked = owner.asked(BOT).await;
        talk.cue("back");
        let how = owner.until_ended(BOT, &asked.request.request_id).await;
        assert_eq!(how, Resolution::Withdrawn);
        for (more, answer) in [
            (json!({ "decision": "accept" }), RequestAnswer::ApproveOnce),
            (
                json!({ "decision": "acceptForSession" }),
                RequestAnswer::ApproveForSession,
            ),
            (json!({ "decision": "decline" }), RequestAnswer::Deny),
            (
                json!({ "decision": "decline", "feedback": "no" }),
                RequestAnswer::DenyWithNote,
            ),
            (
                json!({ "answers": { "Which color?": "Red", "Which sizes?": ["S"] } }),
                RequestAnswer::Reply,
            ),
        ] {
            let asked = owner.asked(BOT).await;
            let mut command = json!({
                "type": "runtime-request.respond", "threadId": thread,
                "requestId": talk.waits_in(&thread).await
            });
            for (field, value) in more.as_object().expect("fields") {
                command[field] = value.clone();
            }
            talk.other(command).await.expect("taken");
            let how = owner.until_ended(BOT, &asked.request.request_id).await;
            assert_eq!(how, Resolution::Engine(EngineAnswer { answer }));
        }
        let all = [Said::whole("ok"), Said::whole("That is all.")];
        owner.until_reads_just(BOT, &all).await;
        let said = server.said();
        assert!(!said.contains("bot green:"), "{said}");
        talk.finish(server).await;
    })
    .await;
}

/// `foldbots-server` is killed while a request waits, and again while an answer is on its way to a T3
/// Code that stands still. The card is the same, and the bot gets the answer once.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_request_outlives_the_server_and_its_answer_comes_once() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start_asking(&bin).await;
        let steps = asks_then_says("t", "printf lab", "Done it.");
        talk.play(&mut owner, "one", &steps).await;
        let id = owner.asked(BOT).await.request.request_id;
        talk.clean(server.kill().await);

        let server = talk.server().await;
        let mut owner = Owner::open(server.addr()).await;
        owner.until_it(BOT, BotActivity::AwaitingApproval).await;
        let asked = owner.asked(BOT).await;
        assert_eq!(asked.request.request_id, id);
        assert_eq!(owner.waiting(BOT).await.len(), 1);

        talk.lab.freeze();
        owner.approves(&asked).await;
        // The answer is in a socket that T3 Code reads once it goes on.
        tokio::time::sleep(Duration::from_secs(2)).await;
        talk.clean(server.kill().await);
        assert_eq!(talk.answers().len(), 0);
        talk.lab.thaw();
        let server = talk.server().await;
        let mut owner = Owner::open(server.addr()).await;
        assert_eq!(talk.answered("t").await["behavior"], "allow");
        owner
            .until_reads_just(BOT, &[Said::whole("Done it.")])
            .await;
        owner.until_it(BOT, BotActivity::Done).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        // A second one would be in the stand-in's log of what it did not expect, too.
        talk.answered("t").await;
        assert_eq!(owner.waiting(BOT).await.len(), 0);
        let how = owner.until_ended(BOT, &id).await;
        assert!(is_by_a_client(&how, RequestAnswer::ApproveOnce));
        let said = server.said();
        assert!(!said.contains("came after its request was over"), "{said}");
        talk.finish(server).await;
    })
    .await;
}

/// T3 Code is killed while a tool waits for the owner, who approves while it is away. The request is
/// over when it comes back, so the tool never ran and nothing came of the answer.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn an_approval_dies_with_t3_code() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start_asking(&bin).await;
        let steps = asks_then_says("t", "printf lab", "Done it.");
        for (name, answers) in [("late", true), ("never", false)] {
            talk.play(&mut owner, name, &steps).await;
            let asked = owner.asked(BOT).await;
            let endpoint = talk.lab.endpoint();
            talk.lab.kill();
            owner.until_it(BOT, BotActivity::Paused).await;
            if answers {
                owner.approves(&asked).await;
            }
            talk.lab.serve_again(&endpoint).await;
            let how = owner.until_ended(BOT, &asked.request.request_id).await;
            if answers {
                assert!(is_by_a_client(&how, RequestAnswer::ApproveOnce));
                server
                    .says("your answer came after its request was over in T3 Code")
                    .await;
            } else {
                assert_eq!(how, Resolution::Withdrawn);
            }
            owner.until_it(BOT, BotActivity::Idle).await;
        }
        assert_eq!(talk.answers().len(), 0, "the bot was answered");
        owner.write(BOT, "and now?").await;
        owner.until_reads_just(BOT, &[Said::whole("ok")]).await;
        talk.finish(server).await;
    })
    .await;
}

/// T3 Code is killed while a question waits: the card stays, the same one, and its answer begins a
/// turn of the bot. Another is put aside, and a third is stopped.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_question_outlives_t3_code() {
    each_binary(|bin| async move {
        let (mut talk, server, mut owner) = Talk::start_asking(&bin).await;
        let thread = talk.thread(&mut owner).await;
        for name in ["reply", "elsewhere", "dismiss", "stop"] {
            let steps = one_tool("q", "AskUserQuestion", &questions(), json!({}));
            talk.play(&mut owner, name, &steps).await;
            let id = owner.asked(BOT).await.request.request_id;
            let endpoint = talk.lab.endpoint();
            talk.lab.kill();
            owner.until_it(BOT, BotActivity::Paused).await;
            talk.lab.serve_again(&endpoint).await;
            owner.until_it(BOT, BotActivity::Asking).await;
            let asked = owner.asked(BOT).await;
            assert_eq!(asked.request.request_id, id);
            // As it was opened: a request never changes.
            assert_eq!(*asked.request.refusals, [Refusal::CancelTask]);
            let turns = talk.stand(&thread).await.len();
            match name {
                "reply" => {
                    owner
                        .replies(&asked, vec![picks(&["Red"]), picks(&["S"])])
                        .await;
                    // The stand-in keeps no conversation, and says "ok" to a turn that plays nothing.
                    owner
                        .until_reads(BOT, |read| read.last() == Some(&Said::whole("ok")))
                        .await;
                    let raw = talk.raw_thread(&thread).await;
                    assert_eq!(raw["runs"].as_array().map(Vec::len), Some(turns + 1));
                    assert_eq!(talk.not_the_bots(&raw), 0);
                    let client = talk.lab.operator().await;
                    let words = "Which color?\nRed\n\nWhich sizes?\nS";
                    let held = projection(&client, &thread).await.messages;
                    let sent = held.iter().filter(|message| message.text == words);
                    assert_eq!(sent.count(), 1);
                    assert_eq!(raw["thread"]["runtimeMode"], "approval-required");
                    owner.until_it(BOT, BotActivity::Done).await;
                    // Its words went first, and then it was put aside.
                    soon(async {
                        let pending = || client.call(GetPendingRequests::new(thread.clone()));
                        while !pending().await.expect("the requests").requests.is_empty() {
                            tokio::time::sleep(Duration::from_millis(50)).await;
                        }
                    })
                    .await;
                }
                "elsewhere" => {
                    // T3 Code makes the message itself. Its id says which request it answers, exactly so.
                    let request = talk.waits_in(&thread).await;
                    let client = talk.lab.operator().await;
                    let fields = json!({ "threadId": thread });
                    let raw = client.call(RawThread(fields)).await.expect("the thread");
                    let of = |all: &str| raw[all].as_array().expect("some").clone();
                    let mut items = of("turnItems").into_iter();
                    let item = items.find(|item| item["requestId"] == json!(request));
                    let item = item.expect("what it asks");
                    let mut records = of("runtimeRequests").into_iter();
                    let record = records.find(|record| record["id"] == json!(request));
                    let then = record.expect("the request")["createdAt"].clone();
                    // Who asked can be told by the times too: one turn ran by then.
                    let then = then.as_str().expect("a time");
                    let at = |run: &Value, field: &str| run[field].as_str().map(str::to_owned);
                    let mut ran = of("runs");
                    ran.retain(|run| {
                        at(run, "startedAt").is_some_and(|at| *at <= *then)
                            && at(run, "completedAt").is_none_or(|at| *at >= *then)
                    });
                    assert_eq!(ran.len(), 1, "{:#}", raw["runs"]);
                    assert_eq!(ran[0]["id"], item["runId"]);

                    let questions = item["questions"].as_array().expect("questions").iter();
                    let words = questions.map(|q| {
                        let id = q["id"].as_str().expect("an id").to_owned();
                        (id, json!("Red"))
                    });
                    let words: serde_json::Map<_, _> = words.collect();
                    let answer = json!({
                        "type": "runtime-request.respond", "threadId": thread,
                        "requestId": request, "answers": words
                    });
                    talk.other(answer).await.expect("taken");
                    let how = owner.until_ended(BOT, &id).await;
                    let answer = RequestAnswer::Reply;
                    assert_eq!(how, Resolution::Engine(EngineAnswer { answer }));
                    owner.until_it(BOT, BotActivity::Done).await;
                    let raw = talk.raw_thread(&thread).await;
                    let runs = raw["runs"].as_array().expect("runs");
                    assert_eq!(runs.len(), turns + 1);
                    let message = format!("async-answer:{}", request.as_str());
                    assert_eq!(runs[turns]["userMessageId"], message);
                }
                "dismiss" => {
                    // One opened after the restart of T3 Code offers it; this one ends elsewhere.
                    let aside = json!({
                        "type": "thread.user-input.dismiss", "threadId": thread,
                        "requestId": talk.waits_in(&thread).await
                    });
                    talk.other(aside).await.expect("taken");
                    let how = owner.until_ended(BOT, &id).await;
                    let answer = RequestAnswer::Dismiss;
                    assert_eq!(how, Resolution::Engine(EngineAnswer { answer }));
                }
                _ => {
                    owner.answers(&asked, RequestReply::CancelTask).await;
                    let how = owner.until_ended(BOT, &id).await;
                    assert!(is_by_a_client(&how, RequestAnswer::CancelTask));
                    owner.until_it(BOT, BotActivity::Idle).await;
                    assert_eq!(talk.stand(&thread).await.len(), turns);
                    let client = talk.lab.operator().await;
                    let pending = GetPendingRequests::new(thread.clone());
                    let pending = client.call(pending).await.expect("the requests");
                    assert_eq!(pending.requests.len(), 0);
                }
            }
        }
        talk.finish(server).await;
    })
    .await;
}

/// A bot that acts at once can still ask, and gets its owner's answer. What cannot be shown whole and
/// exactly is refused, and the bot is told why.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_bot_that_acts_at_once_can_ask_and_hears_why_not() {
    each_binary(|bin| async move {
        let (talk, server, mut owner) = Talk::start(&bin).await;
        let rule = json!({ "decision_reason": "a rule of the owner" });
        let mut steps = uses_it("tool", "Bash", &command("printf lab"), rule);
        let long = format!("printf {}", "x".repeat(300));
        steps.extend(uses_another("long", "ls", &long));
        let option = json!({ "label": "A", "description": "a" });
        let twice = json!({ "questions": [{
            "question": "Which?", "header": "Which", "multiSelect": false,
            "options": [option, option]
        }]});
        steps.extend(uses_it("twice", "AskUserQuestion", &twice, json!({})));
        steps.extend([says("n", "I went on without."), ends(None)]);
        talk.play(&mut owner, "asks", &steps).await;
        let asked = owner.asked(BOT).await;
        println!("asked: {}", shown(&asked));
        owner.approves(&asked).await;
        talk.asks_another(&mut owner, "long").await;
        owner.until_reads_just(BOT, &[Said::whole("I went on without.")]).await;
        let [tool, long, twice] = &talk.answers()[..] else {
            panic!("not three answers");
        };
        assert_eq!(tool["behavior"], "allow");
        assert_eq!(long["behavior"], "deny");
        let why = long["message"].as_str().unwrap_or_default();
        println!("the bot was told: {why}");
        assert!(why.ends_with(
            "Your owner cannot answer this: it is too long to be shown whole. Take it as a no: \
             nothing was allowed. Ask again for less at a time, or go on without it, and say in your \
             answer what you needed and why."
        ));
        let why = twice["updatedInput"]["answers"]["Which?"].as_str();
        let why = why.unwrap_or_default();
        assert!(why.contains("two options of a question have the same name"));
        assert_eq!(owner.ended(BOT).await.len(), 1);
        let said = server.said();
        assert_eq!(said.matches("that the app does not show").count(), 2, "{said}");
        talk.finish(server).await;
    })
    .await;
}
