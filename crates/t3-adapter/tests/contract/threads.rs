//! What a client can have T3 Code do with a bot's threads: under which one a thread shows, where it
//! works, what brings it back, and what a session sees of it. The service's plans for the bots' own
//! threads rest on these answers. The commands here are in T3 Code's own words: the adapter has no
//! types for most of them yet.

use std::path::{Path, PathBuf};

use t3_adapter::command::ModelSelection;
use t3_adapter::ids::ProjectId;
use t3_adapter::rpc::{CreateProject, StreamRpc};

use super::*;

raw!(Launch, "orchestration.launchThread");
raw!(RemoveWorktree, "vcs.removeWorktree");
raw!(ReadSettings, "server.getSettings");
raw!(ReadConfig, "server.getConfig");

/// Every thread of every project, and then each change.
#[derive(serde::Serialize)]
struct Shell {}

impl StreamRpc for Shell {
    const TAG: &'static str = "orchestration.subscribeShell";
    type Item = Value;
}

/// The stand-in, which also notes the folder it runs in, the session it was told to go on with, and
/// every message whole.
fn noting() -> String {
    let started = "note \"{\\\"started\\\"";
    let more = "printf '%s\\n' \"$PWD\" >>\"$here/folders\"\n\
                printf '%s\\n' \"$*\" | grep -oE -e '--(resume|session-id)[= ][0-9a-f-]+' >>\"$here/sessions\"\n";
    let script = SCRIPT.replacen(started, &format!("{more}{started}"), 1);
    let user = "note '{\"user\":true}'";
    let heard = format!("{user}\n      printf '%s\\n' \"$line\" >>\"$here/heard\"");
    let whole = script.replacen(user, &heard, 1);
    assert!(whole.contains("/folders") && whole.contains("/heard"));
    whole
}

/// What the stand-in noted in `file`.
fn noted(stage: &Stage, file: &str) -> Vec<String> {
    let notes = fs::read_to_string(stage.lab.scripted_dir().join(file)).unwrap_or_default();
    notes.lines().map(str::to_owned).collect()
}

fn on_stage() -> Value {
    json!({ "instanceId": "claude_lab", "model": "claude-opus-5-5" })
}

/// A command with an id of its own, unless it has one.
async fn tell(client: &T3Client, mut command: Value) -> Result<Value, T3Error> {
    if command.get("commandId").is_none() {
        command["commandId"] = json!(CommandId::random());
    }
    within("a command", client.call(RawCommand(command))).await
}

/// The command that makes `thread` in `project`, with `more` in it.
fn creation(project: &ProjectId, thread: &ThreadId, more: Value) -> Value {
    let mut command = json!({
        "type": "thread.create", "threadId": thread, "projectId": project, "title": "Lab thread",
        "titleRenamed": true, "modelSelection": on_stage(), "runtimeMode": "full-access",
        "interactionMode": "default", "branch": null, "worktreePath": null, "createdBy": "user",
        "creationSource": "web"
    });
    for (key, value) in more.as_object().expect("fields") {
        command[key] = value.clone();
    }
    command
}

async fn made(stage: &Stage, project: &ProjectId, more: Value) -> ThreadId {
    let thread = ThreadId::random();
    let made = tell(&stage.client, creation(project, &thread, more)).await;
    assert!(made.is_ok(), "no thread: {}", outcome(&made));
    thread
}

async fn project(client: &T3Client, title: &str, folder: &Path) -> ProjectId {
    client
        .call(CreateProject {
            project_id: ProjectId::random(),
            command_id: CommandId::random(),
            title: title.into(),
            workspace_root: folder.to_owned(),
            create_workspace_root_if_missing: true,
            default_model_selection: ModelSelection {
                instance_id: ProviderInstanceId::new("claude_lab"),
                model: "claude-opus-5-5".into(),
            },
        })
        .await
        .expect("create project")
        .id
}

/// The thread, its runs and its messages, as T3 Code answers them.
async fn read(client: &T3Client, thread: &ThreadId) -> Value {
    let fields = json!({ "threadId": thread, "fields": ["runs", "messages"] });
    within("the thread", client.call(RawThread(fields)))
        .await
        .expect("the thread")
}

fn count(value: &Value) -> usize {
    value.as_array().expect("a list").len()
}

/// Reads the thread until `is_so`.
async fn until(
    client: &T3Client,
    thread: &ThreadId,
    what: &str,
    is_so: fn(&Value) -> bool,
) -> Value {
    within(what, async {
        loop {
            let now = read(client, thread).await;
            if is_so(&now) {
                return now;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
}

fn last_run_completed(thread: &Value) -> bool {
    let last = thread["runs"].as_array().and_then(|runs| runs.last());
    last.is_some_and(|run| run["status"] == "completed")
}

/// Says `text` in `thread` and waits for the end of its turn.
async fn said_in(client: &T3Client, thread: &ThreadId, text: &str, more: Value) -> Value {
    let before = count(&read(client, thread).await["runs"]);
    let sent = tell(client, says_in(thread, text, more)).await;
    assert!(sent.is_ok(), "not sent: {}", outcome(&sent));
    within("the turn", async {
        loop {
            let now = read(client, thread).await;
            if count(&now["runs"]) > before && last_run_completed(&now) {
                return now;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
}

/// Every thread the shell stream begins with.
async fn shell(client: &T3Client) -> Vec<Value> {
    let mut stream = client.subscribe(Shell {}).await.expect("subscribe");
    within("the shell's snapshot", async {
        loop {
            let item: Value = stream.next().await.expect("open").expect("an item");
            if item["kind"] == "snapshot" {
                return item["snapshot"]["threads"]
                    .as_array()
                    .expect("threads")
                    .clone();
            }
        }
    })
    .await
}

fn git(folder: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("/usr/bin/git")
        .args([
            "-c",
            "user.name=lab",
            "-c",
            "user.email=lab@example.invalid",
        ])
        .args(args)
        .current_dir(folder)
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git {args:?} failed");
    String::from_utf8(output.stdout).expect("text")
}

/// A folder of a git repository with one commit.
fn repository(folder: &Path) {
    fs::create_dir_all(folder).expect("the folder");
    fs::write(folder.join("kept"), "kept\n").expect("a file");
    git(folder, &["init", "-q", "-b", "main"]);
    git(folder, &["add", "."]);
    git(folder, &["commit", "-q", "-m", "one"]);
}

/// T3 Code takes the command, and leaves out who the parent is and the first message: both are for
/// its own tools. A client that needs a thread and its first message in one act has `launchThread`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_client_cannot_name_a_threads_parent_or_its_first_message() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let parent = made(&stage, &stage.project, json!({})).await;
        let here = environment(&stage.lab.endpoint()).await.expect("environment");
        let more = json!({
            "linkOrigin": { "sessionId": "lab", "label": "lab", "access": "full-access" },
            "delegatedFrom": {
                "environmentId": here.environment_id, "threadId": parent, "title": "Lab thread"
            },
            "initialMessage": { "messageId": MessageId::random(), "text": "hello", "attachments": [] }
        });
        let child = made(&stage, &stage.project, more).await;
        let read = read(&stage.client, &child).await;
        assert!(read["thread"].get("delegatedFrom").is_none(), "it has a parent");
        assert!(read["thread"]["lineage"]["parentThreadId"].is_null());
        assert_eq!((count(&read["runs"]), count(&read["messages"])), (0, 0));
        stage.finish().await;
    })
    .await;
}

/// A group is what a client has to show threads together, in any project, once the owner's setting
/// for groups is on. While it is off, T3 Code takes the command and keeps no group.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_group_is_kept_only_while_the_owner_has_groups_on() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let group = json!({ "group": { "id": "foldbots-green", "name": "Green" } });
        let without = made(&stage, &stage.project, group.clone()).await;
        let read_group = |all: Vec<Value>, thread: &ThreadId| {
            let found = all.into_iter().find(|t| t["id"] == thread.as_str());
            found.expect("the thread is listed")["group"]["name"].clone()
        };
        assert!(read_group(shell(&stage.client).await, &without).is_null());

        let admin = stage
            .lab
            .client(&[
                Scope::OrchestrationRead,
                Scope::OrchestrationOperate,
                Scope::SettingsWrite,
            ])
            .await;
        let on = json!({ "patch": { "threadGroupsEnabled": true } });
        admin.call(RawSettings(on)).await.expect("settings");
        let other = project(&stage.client, "Other", &stage.lab.dir().join("other")).await;
        for project in [&stage.project, &other] {
            let with = made(&stage, project, group.clone()).await;
            assert_sent!(
                read_group(shell(&stage.client).await, &with),
                "Green",
                "the group"
            );
        }
        stage.finish().await;
    })
    .await;
}

/// `launchThread` makes a copy of the project, the thread and its first message under one command id
/// and a thread id of the caller's. Sent again, also after a crash in the middle, it makes nothing
/// twice. A crash before the turn began leaves it undone, and one before the copy leaves the thread
/// with no copy for good.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_launch_sent_again_after_a_crash_makes_one_copy_one_thread_and_one_message() {
    each_binary(|bin| async move {
        for wait in [None, Some(0), Some(60), Some(250)] {
            let mut stage = Stage::start_with(&bin, &noting()).await;
            let folder = stage.lab.dir().join("repository");
            repository(&folder);
            let project = project(&stage.client, "Repository", &folder).await;
            let thread = ThreadId::random();
            let launch = json!({
                "commandId": CommandId::random(), "threadId": thread, "projectId": project,
                "title": "Order", "modelSelection": on_stage(), "runtimeMode": "approval-required",
                "interactionMode": "default",
                "workspaceStrategy": {
                    "type": "worktree", "baseRef": "main", "branch": "foldbots/order",
                    "startFromOrigin": false
                },
                "initialMessage": {
                    "messageId": MessageId::random(), "text": "the order", "attachments": []
                }
            });
            match wait {
                None => {
                    let first = within("launch", stage.client.call(Launch(launch.clone()))).await;
                    assert!(first.is_ok(), "no launch: {}", outcome(&first));
                }
                Some(millis) => {
                    let sent = stage.client.call(Launch(launch.clone()));
                    let _ = tokio::time::timeout(Duration::from_millis(millis), sent).await;
                    stage.restart(true).await;
                }
            }
            let again = within("launch again", stage.client.call(Launch(launch))).await;
            assert!(again.is_ok(), "refused after {wait:?}: {}", outcome(&again));
            let over = |thread: &Value| {
                let last = thread["runs"].as_array().and_then(|runs| runs.last());
                last.is_some_and(|run| run["status"] == "cancelled") || last_run_completed(thread)
            };
            let read = until(&stage.client, &thread, "the order's turn", over).await;
            if !last_run_completed(&read) {
                // The crash came after the launch was taken and before its turn began. T3 Code gives that
                // turn up, and the launch sent again does not begin it: only another message has an answer.
                assert!(wait.is_some(), "with no crash");
                assert_eq!(read["runs"][0]["startedAt"], Value::Null, "{wait:?}");
                if read["thread"]["worktreePath"].is_null() {
                    // It came before the copy too. No copy is made later, so what is said next runs in
                    // the project's own folder.
                    said_in(&stage.client, &thread, "go on", json!({})).await;
                    let copies = git(&folder, &["worktree", "list"]);
                    assert_eq!(copies.lines().count(), 1, "{wait:?}");
                    let ran = noted(&stage, "folders");
                    assert!(
                        ran.iter().any(|noted| Path::new(noted) == folder),
                        "{wait:?}"
                    );
                    assert_eq!(shell(&stage.client).await.len(), 1, "{wait:?}");
                    stage.finish().await;
                    continue;
                }
                said_in(&stage.client, &thread, "go on", json!({})).await;
            }
            let messages = read["messages"].as_array().expect("messages").iter();
            assert_eq!(
                messages.filter(|m| m["text"] == "the order").count(),
                1,
                "{wait:?}"
            );
            let copy = PathBuf::from(read["thread"]["worktreePath"].as_str().expect("a copy"));
            assert!(copy != folder && copy.join("kept").exists(), "{wait:?}");
            assert_eq!(
                git(&folder, &["worktree", "list"]).lines().count(),
                2,
                "{wait:?}"
            );
            let mut folders = noted(&stage, "folders");
            folders.retain(|noted| Path::new(noted) == copy);
            assert!(!folders.is_empty(), "no turn ran in the copy, {wait:?}");
            let threads = shell(&stage.client).await;
            assert_eq!(threads.len(), 1, "{wait:?}");
            stage.finish().await;
        }
    })
    .await;
}

/// Whatever a client says of a message's author, T3 Code writes the owner down, and the provider is
/// told nothing else. It keeps only the thread the message is said to come from. A launch without a
/// message makes no copy, so the copy and the first message go together.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_client_cannot_say_that_a_bot_wrote_a_message() {
    each_binary(|bin| async move {
        let stage = Stage::start_with(&bin, &noting()).await;
        let folder = stage.lab.dir().join("repository");
        repository(&folder);
        let repository = project(&stage.client, "Repository", &folder).await;
        let bot = made(&stage, &stage.project, json!({})).await;
        let thread = ThreadId::random();
        let launch = json!({
            "commandId": CommandId::random(), "threadId": thread, "projectId": repository,
            "title": "Order", "modelSelection": on_stage(), "runtimeMode": "approval-required",
            "interactionMode": "default",
            "workspaceStrategy": {
                "type": "worktree", "baseRef": "main", "branch": "foldbots/order",
                "startFromOrigin": false
            }
        });
        within("launch", stage.client.call(Launch(launch)))
            .await
            .expect("launched");
        let read = read(&stage.client, &thread).await;
        assert!(read["thread"]["worktreePath"].is_null(), "a copy is there");
        let by_the_bot = json!({ "createdBy": "agent", "senderThreadId": bot });
        let read = said_in(&stage.client, &thread, "the order", by_the_bot).await;
        let message = &read["messages"][0];
        assert_sent!(message["createdBy"], "user", "the author");
        assert_sent!(
            message["senderThreadId"],
            bot.as_str(),
            "the sender's thread"
        );
        let heard = noted(&stage, "heard").join("\n");
        assert!(heard.contains("the order") && !heard.contains("not the user"));
        stage.finish().await;
    })
    .await;
}

/// One project can hold the threads of many bots, each at work in its bot's folder. Nothing T3 Code
/// has for a deleted thread's work tree takes such a folder away, whether it is a repository or not.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_thread_works_in_its_bots_folder_and_no_deletion_takes_the_folder() {
    each_binary(|bin| async move {
        let stage = Stage::start_with(&bin, &noting()).await;
        let admin = stage
            .lab
            .client(&[
                Scope::OrchestrationRead,
                Scope::OrchestrationOperate,
                Scope::SettingsWrite,
            ])
            .await;
        let rules = json!({
            "worktreeKeepWhen": "tracked-changes", "worktreeAfterDays": null, "worktreeSettledAfterDays": null,
            "worktreeOnMerge": true, "worktreeOnDelete": true, "worktreeUnchanged": true
        });
        let clean = json!({ "patch": { "worktreeCleanup": { "mode": "custom", "rules": rules } } });
        let set = admin.call(RawSettings(clean)).await;
        assert!(set.is_ok(), "the cleaning is not on: {}", outcome(&set));

        let shared = stage.lab.dir().join("foldbots");
        let foldbots = project(&stage.client, "FoldBots", &shared).await;
        let plain = stage.lab.dir().join("bots/green");
        fs::create_dir_all(&plain).expect("a bot's folder");
        fs::write(plain.join("kept"), "kept\n").expect("a file");
        let versioned = stage.lab.dir().join("bots/blue");
        repository(&versioned);

        for folder in [&plain, &versioned] {
            let thread = made(&stage, &foldbots, json!({ "worktreePath": folder })).await;
            said_in(&stage.client, &thread, "hello", json!({})).await;
            let last = noted(&stage, "folders").pop().expect("a folder");
            assert_eq!(Path::new(&last), folder.as_path(), "the turn ran elsewhere");
            let gone = json!({ "type": "thread.delete", "threadId": thread });
            assert!(tell(&stage.client, gone).await.is_ok(), "not deleted");
            for cwd in [&shared, folder] {
                let removal = json!({ "cwd": cwd, "path": folder, "force": true });
                let removed = within("a removal", stage.client.call(RemoveWorktree(removal))).await;
                assert!(removed.is_err(), "T3 Code says that it removed the folder");
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
            assert!(folder.join("kept").exists(), "the bot's folder is gone");
        }
        stage.finish().await;
    })
    .await;
}

/// A message brings a settled thread back. In an archived one it is refused, and in a deleted one.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_message_brings_back_a_settled_thread_and_no_archived_one() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let thread = made(&stage, &stage.project, json!({})).await;
        said_in(&stage.client, &thread, "hello", json!({})).await;
        let settle = json!({ "type": "thread.settle", "threadId": thread });
        tell(&stage.client, settle).await.expect("settled");
        let read = read(&stage.client, &thread).await;
        assert!(!read["thread"]["settledAt"].is_null(), "it is not settled");
        let read = said_in(&stage.client, &thread, "hello again", json!({})).await;
        assert!(read["thread"]["settledAt"].is_null(), "it is still settled");
        assert_ne!(read["thread"]["settledOverride"], "settled");

        let off = json!({ "type": "thread.auto-settle.set", "threadId": thread, "enabled": false });
        tell(&stage.client, off).await.expect("no settling by age");
        let read = self::read(&stage.client, &thread).await;
        assert!(!read["thread"]["autoSettleDisabledAt"].is_null());

        for (act, back) in [
            ("thread.archive", Some("thread.unarchive")),
            ("thread.delete", None),
        ] {
            let act = json!({ "type": act, "threadId": thread });
            tell(&stage.client, act).await.expect("the act");
            let refused = tell(&stage.client, says_in(&thread, "anyone?", json!({}))).await;
            assert!(refused.is_err(), "T3 Code took a message there");
            if let Some(back) = back {
                let back = json!({ "type": back, "threadId": thread });
                tell(&stage.client, back).await.expect("back");
                said_in(&stage.client, &thread, "hello once more", json!({})).await;
            }
        }
        stage.finish().await;
    })
    .await;
}

/// A new thread goes on with a provider's session that T3 Code has never seen, when the provider's
/// own record of it is where the instance keeps its sessions. Without the record it begins a new
/// one, and says nothing of it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_new_thread_goes_on_with_a_session_from_elsewhere() {
    each_binary(|bin| async move {
        let stage = Stage::start_with(&bin, &noting()).await;
        let session = "11111111-2222-4333-8444-555555555555";
        let resumed = format!("--resume={session}");
        for recorded in [false, true] {
            if recorded {
                let workspace = stage.lab.dir().join("workspace");
                let slug: String = workspace
                    .to_str()
                    .expect("a path")
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                    .collect();
                let line = |kind: &str, id: &str, parent: Value| {
                    json!({
                        "type": kind, "uuid": id, "parentUuid": parent, "sessionId": session,
                        "isSidechain": false, "cwd": workspace, "version": "2.1.354",
                        "timestamp": "2026-12-01T00:00:00.000Z",
                        "message": { "role": kind, "content": [{ "type": "text", "text": "old" }] }
                    })
                };
                let first = "11111111-2222-4333-8444-000000000001";
                let second = "11111111-2222-4333-8444-000000000002";
                let record = format!(
                    "{}\n{}\n",
                    line("user", first, Value::Null),
                    line("assistant", second, json!(first))
                );
                for home in ["home/.claude/projects", "home/projects"] {
                    let folder = stage.lab.scripted_dir().join(home).join(&slug);
                    fs::create_dir_all(&folder).expect("the provider's sessions");
                    fs::write(folder.join(format!("{session}.jsonl")), &record).expect("a record");
                }
            }
            let native = json!({
                "ref": { "driver": "claudeAgent", "nativeId": session, "strength": "strong" }
            });
            let more = json!({ "importedNativeThread": native });
            let thread = made(&stage, &stage.project, more).await;
            said_in(&stage.client, &thread, "do you remember?", json!({})).await;
            let last = noted(&stage, "sessions").pop().expect("a session");
            assert_eq!(last == resumed, recorded, "recorded: {recorded}");
        }
        stage.finish().await;
    })
    .await;
}

/// What a message carries in `context` reaches the provider, also of a kind T3 Code does not know,
/// when the words name it by a link. A record that no link names is stored and never sent on.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn the_context_of_a_message_reaches_the_provider_where_the_words_name_it() {
    each_binary(|bin| async move {
        let stage = Stage::start_with(&bin, &noting()).await;
        let thread = made(&stage, &stage.project, json!({})).await;
        let ours = json!({
            "version": 1, "contextId": "channel", "label": "Channel", "kind": "foldbots-channel",
            "payload": { "said": "what the others said" }
        });
        let text = json!({
            "version": 1, "contextId": "lines", "label": "Channel", "kind": "terminal",
            "terminalId": "channel", "terminalLabel": "Channel", "lineStart": 1, "lineEnd": 1,
            "text": "what the terminal said"
        });
        let context = json!({ "version": 1, "records": [ours, text] });
        let words = "hello [Channel](t3-context://v1/foldbots-channel/channel) and \
                     [Channel](t3-context://v1/terminal/lines)";
        let read = said_in(&stage.client, &thread, words, json!({ "context": context })).await;
        let message = &read["messages"][0];
        assert_sent!(message["text"], words, "the words");
        assert_eq!(count(&message["context"]["records"]), 2);
        let heard = noted(&stage, "heard").join("\n");
        assert!(
            heard.contains("what the others said"),
            "a kind of ours is lost"
        );
        assert!(
            heard.contains("what the terminal said"),
            "a terminal's lines are lost"
        );
        assert!(heard.contains("hello"));
        stage.finish().await;
    })
    .await;
}

/// A session that is taken back loses its open streams, and two thousand threads fit one listing.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_revoked_session_loses_its_streams_and_a_listing_holds_two_thousand_threads() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        for _ in 0..40 {
            let some = (0..50).map(|_| made(&stage, &stage.project, json!({})));
            futures_util::future::join_all(some).await;
        }
        let since = std::time::Instant::now();
        let threads = shell(&stage.client).await;
        assert_eq!(threads.len(), 2000);
        let project = stage.project.as_str();
        assert!(threads.iter().all(|thread| thread["projectId"] == project));
        println!("two thousand threads in {:?}", since.elapsed());

        let mut stream = stage.client.subscribe(Shell {}).await.expect("subscribe");
        within("the first item", stream.next())
            .await
            .expect("open")
            .expect("an item");
        let run = |args: Vec<String>| {
            let mut command = stage.lab.cli().command(&args);
            async move {
                within("t3 auth session", command.output())
                    .await
                    .expect("it runs")
            }
        };
        let words = |args: &[&str]| args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
        let listed = run(words(&["auth", "session", "list", "--json"])).await;
        let listed: Value = serde_json::from_slice(&listed.stdout).expect("a list");
        let sessions = listed.as_array().expect("sessions").clone();
        assert!(!sessions.is_empty());
        for session in sessions {
            let id = session["sessionId"].as_str().expect("an id").to_owned();
            let revoked = run(words(&["auth", "session", "revoke", &id])).await;
            assert!(revoked.status.success(), "not revoked");
        }
        within("the stream to close", async {
            while let Some(Ok(_)) = stream.next().await {}
        })
        .await;
        let call = stage.client.call(GetSettings {}).await;
        assert_eq!(outcome(&call), "Disconnected");
        stage.finish().await;
    })
    .await;
}

/// The name a client writes on a provider instance is the one T3 Code shows for it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn an_instance_shows_under_the_name_written_on_it() {
    each_binary(|bin| async move {
        let stage = Stage::start(&bin).await;
        let admin = stage
            .lab
            .client(&[
                Scope::OrchestrationRead,
                Scope::SettingsWrite,
                Scope::ProvidersManage,
            ])
            .await;
        let settings: Value = admin.call(ReadSettings(json!({}))).await.expect("settings");
        let mut instances = settings["providerInstances"].clone();
        let name = "Lia (FoldBots, só para o bot)";
        instances["claude_lab"]["displayName"] = json!(name);
        let named = json!({ "patch": { "providerInstances": instances } });
        admin.call(RawSettings(named)).await.expect("the name");
        let config = admin.call(ReadConfig(json!({}))).await.expect("config");
        let mut shown = config["providers"].as_array().expect("providers").iter();
        let shown = shown.find(|provider| provider["instanceId"] == "claude_lab");
        assert_sent!(
            shown.expect("the instance")["displayName"],
            name,
            "the name shown"
        );
        stage.finish().await;
    })
    .await;
}
