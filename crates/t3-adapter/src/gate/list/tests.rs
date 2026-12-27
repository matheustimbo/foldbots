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
            folder: folder.into(),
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
        message(),
        with(message(), json!({ "modelSelection": of(TEO) })),
        // T3 Code's own words for other things, and words like the one that signs out.
        with(message(), json!({ "text": "/compact" })),
        with(message(), json!({ "text": "what does /logout do?" })),
        command(
            "thread.model-selection.set",
            json!({ "modelSelection": of(LIA) }),
        ),
        command(
            "thread.runtime-mode.set",
            json!({ "runtimeMode": "full-access" }),
        ),
        command("thread.metadata.update", json!({ "title": "Lia" })),
        command("thread.metadata.update", at_limit(json!({}))),
        command("thread.stop", json!({})),
        command("thread.stop", json!({ "reason": "why" })),
        command("queue.resume", json!({})),
        command("run.interrupt", json!({ "runId": "r" })),
        command("queued-run.cancel", json!({ "runId": "r" })),
        command(RESPOND, json!({ "requestId": "q", "decision": "accept" })),
        command(
            RESPOND,
            json!({ "requestId": "q", "decision": "decline", "feedback": "no" }),
        ),
        command(
            RESPOND,
            json!({ "requestId": "q", "answers": { "a": "x", "b": ["y", "z"] } }),
        ),
        command("thread.user-input.dismiss", json!({ "requestId": "q" })),
    ];
    let commands = commands.map(|command| (COMMAND, command)).into_iter();
    let calls = [
        (READ, json!({ "threadId": "foldbots-t", "fields": [] })),
        (
            READ,
            json!({ "threadId": "foldbots-t", "fields": ["runs", "providerSessions"] }),
        ),
        (PROJECT, project()),
    ];
    for (tag, payload) in commands.chain(calls) {
        let on = Passed::Once {
            tag,
            payload: payload.clone(),
            first: First::Nothing,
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
    for (payload, first) in [(thread(), of_lia), (detach, of_the_thread)] {
        let on = Passed::Once {
            tag: COMMAND,
            payload: payload.clone(),
            first,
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
        (COMMAND, command("thread.archive", json!({}))),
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
