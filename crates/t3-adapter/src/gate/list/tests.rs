use super::*;
use crate::gate::Registered;
use serde_json::json;

const LIA: &str = "claudeAgent_foldbots_lia";
const TEO: &str = "claudeAgent_foldbots_teo";
const RESPOND: &str = "runtime-request.respond";

fn bots() -> Bots {
    let bots = Bots::default();
    for (instance, folder) in [(LIA, "/home/o/lia"), (TEO, "/home/o/teo")] {
        let bot = Registered {
            place: broker::Workplace::walled(folder.as_ref()),
            program: "/run/provider".into(),
        };
        bots.put(instance, bot);
    }
    bots
}

fn judged(tag: &str, payload: Value) -> Result<Passed, Refused> {
    judge(tag, payload, &bots())
}

/// `base` with these fields over its own.
fn with(base: Value, over: Value) -> Value {
    let mut all = base;
    for (field, value) in over.as_object().expect("fields") {
        all[field] = value.clone();
    }
    all
}

fn without(mut base: Value, field: &str) -> Value {
    base.as_object_mut().expect("fields").remove(field);
    base
}

fn of(instance: &str) -> Value {
    json!({ "instanceId": instance, "model": "m" })
}

fn message() -> Value {
    json!({
        "type": "message.dispatch", "commandId": "foldbots-1", "threadId": "foldbots-t",
        "messageId": "foldbots-m", "text": "oi", "attachments": [], "createdBy": "user",
        "creationSource": "web", "dispatchMode": { "type": "start_immediately" },
        "modelSelection": of(LIA)
    })
}

fn thread() -> Value {
    json!({
        "type": "thread.create", "commandId": "foldbots-1", "threadId": "foldbots-t",
        "projectId": "p", "title": "Lia", "titleRenamed": true, "modelSelection": of(LIA),
        "runtimeMode": "approval-required", "interactionMode": "default", "branch": null,
        "worktreePath": null, "createdBy": "user", "creationSource": "web"
    })
}

fn project() -> Value {
    json!({
        "type": "project.create", "commandId": "foldbots-1.2", "projectId": "foldbots-p",
        "title": "Lia", "workspaceRoot": "/home/o/lia", "createWorkspaceRootIfMissing": false,
        "defaultModelSelection": of(LIA)
    })
}

/// What keeps a turn from going on by itself after the usage limit, with these fields.
fn at_limit(over: Value) -> Value {
    let base = json!({ "runId": "r", "resetAt": "2026-12-27T00:00:00.000Z", "autoResume": false });
    json!({ "limitRecovery": with(base, over) })
}

/// A command for a thread, with these fields.
fn command(kind: &str, over: Value) -> Value {
    let base = json!({ "type": kind, "commandId": "foldbots-1", "threadId": "foldbots-t" });
    with(base, over)
}

/// All that passes goes on as it was asked, field by field.
#[test]
fn what_is_on_the_list_goes_on_as_it_was_asked() {
    let commands = [
        command(
            "thread.model-selection.set",
            json!({ "modelSelection": of(LIA) }),
        ),
        command("thread.metadata.update", json!({ "title": "Lia" })),
        command("thread.metadata.update", at_limit(json!({}))),
        command("thread.stop", json!({})),
        command("thread.stop", json!({ "reason": "why" })),
        command("run.interrupt", json!({ "runId": "r" })),
        command("queued-run.cancel", json!({ "runId": "r" })),
    ];
    let commands = commands.map(|command| (COMMAND, command)).into_iter();
    let calls = [
        (READ, json!({ "threadId": "foldbots-t", "fields": [] })),
        (
            READ,
            json!({ "threadId": "foldbots-t", "fields": ["runs", "providerSessions"] }),
        ),
        (
            READ,
            json!({ "threadId": "foldbots-t", "fields": ["runs", "messages"] }),
        ),
        (PROJECT, project()),
    ];
    for (tag, payload) in commands.chain(calls) {
        let named = ["modelSelection", "defaultModelSelection"];
        let mut named = named.iter().map(|of| &payload[of]["instanceId"]);
        let on = Passed::Once {
            tag,
            payload: payload.clone(),
            first: First::Nothing,
            names: named.find_map(|of| of.as_str().map(str::to_owned)),
        };
        assert_eq!(judged(tag, payload), Ok(on));
    }
    let payload = json!({ "threadId": "foldbots-t" });
    let on = Passed::Follow {
        tag: FOLLOW,
        payload: payload.clone(),
    };
    assert_eq!(judged(FOLLOW, payload), Ok(on));
    assert_eq!(judged(ENVIRONMENT, json!({})), Ok(Passed::Environment));
    assert_eq!(judged(SETTINGS, json!({})), Ok(Passed::Instances));
    assert_eq!(judged(PROJECTS, json!({})), Ok(Passed::Projects));
    let named = Passed::Name {
        instance: LIA.into(),
        name: "Lia".into(),
    };
    assert_eq!(
        judged(NAME, json!({ "instanceId": LIA, "name": "Lia" })),
        Ok(named)
    );
}

/// A picture is asked for by its message in a thread of the central service's, and by nothing more.
#[test]
fn a_picture_is_asked_for_by_its_message() {
    let asked = || json!({ "threadId": "foldbots-t", "messageId": "m", "path": "a.png" });
    let on = Passed::File {
        thread: "foldbots-t".into(),
        message: "m".into(),
        path: "a.png".into(),
    };
    assert_eq!(judged(FILE, asked()), Ok(on));
    for wrong in [
        with(asked(), json!({ "threadId": "t" })),
        with(asked(), json!({ "folder": "/" })),
        with(asked(), json!({ "instanceId": TEO })),
        without(asked(), "messageId"),
        without(asked(), "path"),
        without(asked(), "threadId"),
    ] {
        assert!(judged(FILE, wrong.clone()).is_err(), "{wrong}");
    }
}

/// Only what a turn's own message shows, by the path that it wrote, is a picture of that turn's instance.
#[test]
fn a_picture_is_of_the_turn_whose_message_shows_it() {
    let said = |id: &str, role: &str, run: Value, text: &str| json!({ "id": id, "role": role, "runId": run, "text": text });
    let now = json!({
        "runs": [{ "id": "r1", "providerInstanceId": LIA }, { "id": "r2", "providerInstanceId": TEO }],
        "messages": [
            said("bot", "assistant", json!("r1"), "Look: ![a](a.png)"),
            said("other", "assistant", json!("r2"), "![b](b.png)"),
            said("words", "assistant", json!("r1"), "The file a.png, and `![a](a.png)`"),
            said("owner", "user", json!("r1"), "![a](a.png)"),
            said("lost", "assistant", json!("gone"), "![a](a.png)"),
            said("loose", "assistant", Value::Null, "![a](a.png)"),
        ]
    });
    for (message, path, of) in [
        ("bot", "a.png", Some(LIA)),
        ("other", "b.png", Some(TEO)),
        ("bot", "b.png", None),
        ("bot", "./a.png", None),
        ("words", "a.png", None),
        ("owner", "a.png", None),
        ("lost", "a.png", None),
        ("loose", "a.png", None),
        ("none", "a.png", None),
    ] {
        assert_eq!(
            shown_by(&now, message, path).as_deref(),
            of,
            "{message} {path}"
        );
    }
    assert_eq!(shown_by(&json!({}), "bot", "a.png"), None);
}

/// A thread is made only in a project of its bot's folder, and a session ended only in its own thread.
#[test]
fn what_t3_code_must_say_first_is_asked() {
    let detach = command(
        "provider-session.detach",
        json!({ "providerSessionId": "s" }),
    );
    let of_lia = First::ProjectIsOf {
        project: "p".into(),
        folder: "/home/o/lia".into(),
    };
    let of_the_thread = First::SessionIsOf {
        session: "s".into(),
        thread: "foldbots-t".into(),
    };
    let over = First::IsOver {
        thread: "foldbots-t".into(),
    };
    let mode = |mode: &str| command("thread.runtime-mode.set", json!({ "runtimeMode": mode }));
    let answer = |over: Value| command(RESPOND, with(json!({ "requestId": "q" }), over));
    let teo = json!({ "modelSelection": of(TEO) });
    let of = |of: Of| First::IsABots {
        thread: "foldbots-t".into(),
        of,
    };
    let answers = |only_no| {
        of(Of::Request {
            id: "q".into(),
            only_no,
        })
    };
    let asked = || answers(false);
    let aside = command("thread.user-input.dismiss", json!({ "requestId": "q" }));
    for (payload, first) in [
        (thread(), of_lia),
        (message(), of(Of::Next)),
        (with(message(), teo), of(Of::Next)),
        // T3 Code's own words for other things, and words like the one that signs out.
        (with(message(), json!({ "text": "/compact" })), of(Of::Next)),
        (
            with(message(), json!({ "text": "what does /logout do?" })),
            of(Of::Next),
        ),
        (detach, of_the_thread),
        (command("thread.archive", json!({})), over),
        (mode("full-access"), of(Of::Next)),
        (mode("approval-required"), of(Of::Next)),
        (command("queue.resume", json!({})), of(Of::Next)),
        (answer(json!({ "decision": "accept" })), asked()),
        (
            answer(json!({ "decision": "decline", "feedback": "no" })),
            asked(),
        ),
        (
            answer(json!({ "answers": { "a": "x", "b": ["y", "z"] } })),
            asked(),
        ),
        (aside, answers(true)),
        (answer(json!({ "decision": "decline" })), answers(true)),
        (answer(json!({ "decision": "cancel" })), answers(true)),
    ] {
        let on = Passed::Once {
            tag: COMMAND,
            payload: payload.clone(),
            first,
            names: payload["modelSelection"]["instanceId"]
                .as_str()
                .map(str::to_owned),
        };
        assert_eq!(judged(COMMAND, payload), Ok(on));
    }
}

/// What a central service in other hands would send.
#[test]
fn what_is_not_on_the_list_is_refused() {
    let owners = || json!({ "modelSelection": of("claudeAgent") });
    let read = |over: Value| with(json!({ "threadId": "foldbots-t", "fields": [] }), over);
    let answer = |over: Value| command(RESPOND, with(json!({ "requestId": "q" }), over));

    // Calls that no caller of the gate's has.
    for tag in [
        "server.updateSettings",
        "server.getConfig",
        "orchestration.subscribeShell",
        "orchestration.searchThreads",
        "orchestration.launchThread",
        "attachments.createUploadUrl",
        "assets.createUrl",
        "terminal.open",
        "",
    ] {
        assert_eq!(judged(tag, json!({})), Err(Refused::Call), "{tag}");
    }

    let shapes = [
        (SETTINGS, json!({ "patch": {} })),
        // Another thread, and more of a bot's than is needed.
        (READ, read(json!({ "threadId": "4f1c2a9e" }))),
        (READ, read(json!({ "threadId": "foldbots-" }))),
        (READ, read(json!({ "threadId": "foldbots-a/../b" }))),
        (READ, read(json!({ "threadId": "Foldbots-t" }))),
        (READ, read(json!({ "threadId": ["foldbots-t"] }))),
        (READ, read(json!({ "fields": ["messages"] }))),
        (
            READ,
            read(json!({ "fields": ["runs", "messages", "runtimeRequests"] })),
        ),
        (READ, json!({ "threadId": "foldbots-t" })),
        (FOLLOW, json!({ "threadId": "4f1c2a9e" })),
        (
            FOLLOW,
            json!({ "threadId": "foldbots-t", "afterSequence": 1 }),
        ),
        // Another project, a folder to be made, and scripts to be run.
        (PROJECT, with(project(), json!({ "projectId": "p" }))),
        (PROJECT, with(project(), json!({ "scripts": [] }))),
        (
            PROJECT,
            with(project(), json!({ "createWorkspaceRootIfMissing": true })),
        ),
        (
            PROJECT,
            json!({ "type": "project.delete", "commandId": "foldbots-1", "projectId": "p" }),
        ),
        // No instance, where the thread's own could be any, and an option of one.
        (COMMAND, without(message(), "modelSelection")),
        (
            COMMAND,
            with(
                message(),
                json!({ "modelSelection": with(of(LIA), json!({ "options": [] })) }),
            ),
        ),
        // Another thread in a command, and an id that may be another client's.
        (COMMAND, with(message(), json!({ "threadId": "4f1c2a9e" }))),
        (COMMAND, with(message(), json!({ "commandId": "c" }))),
        (COMMAND, with(message(), json!({ "messageId": "m" }))),
        (COMMAND, command("thread.stop", json!({ "threadId": "x" }))),
        // What a message can carry besides words.
        (
            COMMAND,
            with(
                message(),
                json!({ "attachments": [{ "type": "file", "id": "a" }] }),
            ),
        ),
        (COMMAND, with(message(), json!({ "context": {} }))),
        (COMMAND, with(message(), json!({ "senderThreadId": "x" }))),
        (COMMAND, with(message(), json!({ "createdBy": "agent" }))),
        (
            COMMAND,
            with(
                message(),
                json!({ "dispatchMode": { "type": "defer_start" } }),
            ),
        ),
        // A thread elsewhere, and one whose title an instance that no jail confines would write.
        (
            COMMAND,
            with(thread(), json!({ "worktreePath": "/home/o" })),
        ),
        (COMMAND, with(thread(), json!({ "branch": "main" }))),
        (COMMAND, with(thread(), json!({ "titleRenamed": false }))),
        (COMMAND, without(thread(), "titleRenamed")),
        (COMMAND, with(thread(), json!({ "delegatedFrom": "x" }))),
        (COMMAND, with(thread(), json!({ "runtimeMode": "auto" }))),
        // Another part of a thread, a turn that goes on by itself, and two things or none at once.
        (
            COMMAND,
            command("thread.metadata.update", json!({ "worktreePath": "/x" })),
        ),
        (
            COMMAND,
            command(
                "thread.metadata.update",
                at_limit(json!({ "autoResume": true })),
            ),
        ),
        (
            COMMAND,
            command("thread.metadata.update", at_limit(json!({ "more": 1 }))),
        ),
        (
            COMMAND,
            command("thread.metadata.update", json!({ "limitRecovery": null })),
        ),
        (
            COMMAND,
            command(
                "thread.metadata.update",
                with(at_limit(json!({})), json!({ "title": "x" })),
            ),
        ),
        (COMMAND, command("thread.metadata.update", json!({}))),
        // Answers the owner is not offered.
        (COMMAND, answer(json!({ "decision": "acceptForSession" }))),
        (COMMAND, answer(json!({}))),
        (
            COMMAND,
            answer(json!({ "decision": "accept", "answers": {} })),
        ),
        // Commands that the connector has no use for.
        (COMMAND, command("thread.delete", json!({}))),
        (COMMAND, command("thread.unarchive", json!({}))),
        (COMMAND, command("thread.archive", json!({ "reason": "x" }))),
        (
            COMMAND,
            command("thread.archive", json!({ "threadId": "4f1c2a9e" })),
        ),
        (COMMAND, command("thread.settle", json!({}))),
        (COMMAND, command("thread.fork", json!({}))),
        (
            COMMAND,
            command("queued-run.edit", json!({ "runId": "r", "text": "x" })),
        ),
        (COMMAND, command("checkpoint.rollback", json!({}))),
        (COMMAND, json!([message()])),
        (COMMAND, Value::Null),
    ];
    for (tag, payload) in shapes {
        assert_eq!(
            judged(tag, payload.clone()),
            Err(Refused::Shape(tag)),
            "{payload}"
        );
    }

    for (tag, payload) in [
        (
            PROJECT,
            with(
                project(),
                json!({ "defaultModelSelection": of("claudeAgent") }),
            ),
        ),
        (COMMAND, with(message(), owners())),
        (COMMAND, with(thread(), owners())),
        (COMMAND, command("thread.model-selection.set", owners())),
        (NAME, json!({ "instanceId": "claudeAgent", "name": "x" })),
    ] {
        assert_eq!(
            judged(tag, payload.clone()),
            Err(Refused::Instance),
            "{payload}"
        );
    }
    // A project of the owner's, and one of another bot's folder.
    for folder in ["/home/o", "/home/o/teo", "/home/o/lia/..", "lia"] {
        let payload = with(project(), json!({ "workspaceRoot": folder }));
        assert_eq!(judged(PROJECT, payload), Err(Refused::Place), "{folder}");
    }
    for text in ["/logout", " \u{feff}\n/LogOut ", "/logout now"] {
        let payload = with(message(), json!({ "text": text }));
        assert_eq!(judged(COMMAND, payload), Err(Refused::SignOut), "{text:?}");
    }
}

/// A bot that is paused or gone is registered no more: nothing is sent to it, and its thread still stops.
#[test]
fn a_bot_that_is_not_registered_is_sent_nothing_and_still_stops() {
    let bots = bots();
    bots.take(LIA);
    let judged = |payload| judge(COMMAND, payload, &bots);
    assert_eq!(judged(message()), Err(Refused::Instance));
    assert_eq!(judged(thread()), Err(Refused::Instance));
    assert!(judged(command("thread.stop", json!({}))).is_ok());
}

/// The log tells the kind, and no word of what was asked.
#[test]
fn a_refusal_quotes_nothing() {
    let payload = with(message(), json!({ "secret-field": "secret-value" }));
    let why = judged(COMMAND, payload).expect_err("refused").to_string();
    assert!(!why.contains("secret"), "{why}");
    assert!(why.contains(COMMAND), "{why}");
}

/// A question that no turn waits for takes the plain no and nothing else, whatever goes on in the thread: T3 Code
/// would make a message of any other answer, which names no instance.
#[test]
fn a_question_no_turn_waits_for_takes_only_a_plain_no() {
    let texts = json!({ "a": "x" });
    let shapes = [
        (json!({ "decision": "decline" }), true),
        (json!({ "decision": "cancel" }), true),
        (json!({ "decision": "accept" }), false),
        (json!({ "decision": "accept", "feedback": "x" }), false),
        (json!({ "decision": "decline", "feedback": "x" }), false),
        (json!({ "decision": "decline", "feedback": "" }), false),
        (json!({ "decision": "cancel", "feedback": "x" }), false),
        (json!({ "decision": "cancel", "feedback": "" }), false),
        (json!({ "decision": "decline", "answers": texts }), false),
        (json!({ "decision": "cancel", "answers": {} }), false),
        (json!({ "decision": "acceptForSession" }), false),
        (json!({ "decision": null }), false),
        (json!({ "answers": texts }), false),
        (json!({ "answers": texts, "feedback": "x" }), false),
        (json!({ "answers": { "a": ["x", "y"] } }), false),
        (json!({ "answers": { "a": [] } }), false),
        (json!({ "answers": { "a": "" } }), false),
        (json!({ "answers": {} }), false),
        (json!({ "feedback": "x" }), false),
        (json!({}), false),
    ];
    let answers = shapes.map(|(shape, passes)| {
        let of = with(json!({ "requestId": "q" }), shape);
        (command(RESPOND, of), passes)
    });
    let aside = command("thread.user-input.dismiss", json!({ "requestId": "q" }));
    let bots = bots();
    let all = [None, Some("completed"), Some("running"), Some("queued")];
    for (payload, passes) in answers.into_iter().chain([(aside, true)]) {
        for status in all {
            let run = |status| json!({ "id": "r", "status": status, "providerInstanceId": LIA });
            let now = json!({
                "thread": { "modelSelection": of(LIA) },
                "runs": status.map(run).into_iter().collect::<Vec<_>>(),
                "runtimeRequests": [{ "id": "q", "responseCapability": { "type": "message" } }]
            });
            let goes = match judged(COMMAND, payload.clone()) {
                Ok(Passed::Once {
                    first: First::IsABots { of, .. },
                    ..
                }) => is_a_bots(&now, &of, &bots),
                Ok(other) => panic!("nothing is asked first: {other:?}"),
                Err(_) => false,
            };
            assert_eq!(goes, passes, "{payload} with {status:?}");
        }
    }
}

/// Someone can pick an instance of the owner's own in a bot's thread. What asks, waits or would begin there is
/// then no bot's, and neither is what T3 Code does not say.
#[test]
fn what_runs_on_another_instance_is_no_bots() {
    let run =
        |status: &str, on: &str| json!({ "id": "r", "status": status, "providerInstanceId": on });
    let now = |thread: &str, runs: Value| {
        json!({
            "thread": { "modelSelection": of(thread) }, "runs": runs,
            "providerSessions": [
                { "id": "bots", "providerInstanceId": LIA },
                { "id": "owners", "providerInstanceId": "claudeAgent" },
                { "id": "unknown" }
            ],
            "runtimeRequests": [
                { "id": "bots", "responseCapability": { "type": "live", "providerSessionId": "bots" } },
                { "id": "owners", "responseCapability": { "type": "live", "providerSessionId": "owners" } },
                { "id": "of-an-unknown", "responseCapability": { "type": "live", "providerSessionId": "unknown" } },
                { "id": "of-none", "responseCapability": { "type": "live", "providerSessionId": "x" } },
                { "id": "aside", "responseCapability": { "type": "message" } },
                { "id": "over", "responseCapability": { "type": "not_resumable" } },
                { "id": "new", "responseCapability": { "type": "carrier_pigeon" } },
                { "id": "bare" }
            ]
        })
    };
    let bots = bots();
    let is = |now: &Value, of: Of| is_a_bots(now, &of, &bots);
    let asks = |id: &str| Of::Request {
        id: id.into(),
        only_no: false,
    };
    let no = |id: &str| Of::Request {
        id: id.into(),
        only_no: true,
    };

    let own = now(
        LIA,
        json!([run("completed", "claudeAgent"), run("running", LIA)]),
    );
    assert!(is(&own, Of::Next));
    for id in ["bots", "over"] {
        assert!(is(&own, asks(id)), "{id}");
    }
    // An answer that begins a turn would keep to no instance.
    for status in ["completed", "preparing", "running", "queued", "new"] {
        let now = now(LIA, json!([run(status, LIA)]));
        assert!(!is(&now, asks("aside")), "{status}");
        assert!(is(&now, no("aside")), "{status}");
    }
    for id in [
        "owners",
        "of-an-unknown",
        "of-none",
        "new",
        "bare",
        "nowhere",
    ] {
        assert!(!is(&own, asks(id)), "{id}");
    }
    // A way to answer that is not known takes a no, where nothing else runs.
    assert!(is(&own, no("new")));
    for id in ["owners", "of-an-unknown", "of-none", "bare", "nowhere"] {
        assert!(!is(&own, no(id)), "{id}");
    }
    // A message for the owner's own waits behind the bot's turn: that turn is answered, and nothing goes on.
    let behind = now(
        LIA,
        json!([run("running", LIA), run("queued", "claudeAgent")]),
    );
    assert!(is(&behind, asks("bots")));
    assert!(is(&behind, no("aside")));
    assert!(!is(&behind, asks("aside")));
    assert!(!is(&behind, Of::Next));

    for (what, elsewhere) in [
        ("the thread", now("claudeAgent", json!([]))),
        ("its turn", now(LIA, json!([run("running", "claudeAgent")]))),
        (
            "a status not known",
            now(LIA, json!([run("new", "claudeAgent")])),
        ),
        (
            "a turn on none",
            now(LIA, json!([{ "id": "r", "status": "running" }])),
        ),
        ("no turns told", now(LIA, Value::Null)),
        ("nothing", json!({})),
    ] {
        assert!(!is(&elsewhere, Of::Next), "{what}");
        for id in ["bots", "owners", "aside"] {
            assert!(!is(&elsewhere, asks(id)), "{what}: {id}");
            assert!(!is(&elsewhere, no("new")), "{what}");
        }
    }
}

#[test]
fn a_message_can_carry_only_bounded_picture_bytes_and_never_an_upload_id() {
    let check = |attachments| judged(COMMAND, with(message(), json!({"attachments":attachments})));
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=";
    assert!(check(json!([png])).is_ok());
    assert!(check(json!(vec![png; 9])).is_err());
    assert!(check(json!(["PHN2Zy8+"])).is_err());
    assert!(check(json!([{"type":"image","id":"foreign"}])).is_err());
    // One that is longer than a device may send came from no device.
    let long = |length: usize| {
        use base64::Engine;
        let mut bytes = super::super::BASE64.decode(png).expect("base64");
        bytes.resize(length, 0);
        json!([super::super::BASE64.encode(bytes)])
    };
    assert!(check(long(client_contract::bounds::UPLOAD_BYTES_MAX)).is_ok());
    assert!(check(long(client_contract::bounds::UPLOAD_BYTES_MAX + 1)).is_err());
}
