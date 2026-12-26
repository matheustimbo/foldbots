//! Contract tests: what real T3 Code servers answer, once per binary in `T3_BINS`.
//! Run them with `mise run contract`.

mod owner;
mod support;

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Serialize;
use serde_json::json;
use support::*;
use t3_adapter::cli::Scope;
use t3_adapter::command::Command;
use t3_adapter::ids::{
    CommandId, MessageId, ProviderInstanceId, QuestionId, RuntimeRequestId, ThreadId,
};
use t3_adapter::model::{
    Actor, CreationSource, ProviderInstance, ProviderInstanceConfig, Role, Settings, ThreadEvent,
    ThreadStreamItem,
};
use t3_adapter::requests::{
    Answer, AnswerError, ApprovalDecision, Ask, GivenAnswer, PendingRequest, QuestionOption,
    RequestChange, RequestKind, RequestRefusal, RequestStatus, RequestStreamItem, RequestWatch,
    RequestWatchError, ResponseCapability,
};
use t3_adapter::rpc::{
    DispatchCommand, GetPendingRequests, GetSettings, Rpc, SearchThreads, SettingsPatch,
    SubscribeRequests, SubscribeThread, UpdateSettings,
};
use t3_adapter::secret::SessionToken;
use t3_adapter::{Subscription, T3Client, T3Error, environment};

/// Asserts that a value T3 Code sent is the one the test expects, without printing either. A
/// failing contract test's output can reach a public CI log, and what T3 Code sent can hold
/// anything, so no assertion in this file prints it.
macro_rules! assert_sent {
    ($sent:expr, $expected:expr, $what:expr $(,)?) => {
        assert!($sent == $expected, "{} is not what the test expects", $what)
    };
}

/// Which way a call went, naming no value T3 Code sent.
fn outcome<T>(result: &Result<T, T3Error>) -> &'static str {
    match result {
        Ok(_) => "an answer",
        Err(T3Error::InvalidInput { .. }) => "InvalidInput",
        Err(T3Error::Connection { .. }) => "Connection",
        Err(T3Error::Status { .. }) => "Status",
        Err(T3Error::Auth { .. }) => "Auth",
        Err(T3Error::ForeignPath { .. }) => "ForeignPath",
        Err(T3Error::Disconnected) => "Disconnected",
        Err(T3Error::Timeout { .. }) => "Timeout",
        Err(T3Error::Rejected { .. }) => "Rejected",
        Err(T3Error::Defect { .. }) => "Defect",
        Err(T3Error::Decode { .. }) => "Decode",
        Err(T3Error::Cli { .. }) => "Cli",
    }
}

/// The provider instance `id` in `settings`, in the adapter's own type.
fn typed(settings: &Settings, id: &ProviderInstanceId) -> Option<ProviderInstance> {
    serde_json::from_value(settings.provider_instances.get(id)?.clone()).ok()
}

/// The one request in `requests`.
fn only(requests: Vec<PendingRequest>) -> PendingRequest {
    let count = requests.len();
    let Ok([request]) = <[PendingRequest; 1]>::try_from(requests) else {
        panic!("expected one pending request, read {count}")
    };
    request
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn environment_descriptor_needs_no_session() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let descriptor = environment(&lab.endpoint()).await.expect("environment");
        assert!(!descriptor.environment_id.as_str().is_empty());
        assert_sent!(
            descriptor.orchestration_protocol_version,
            2,
            "the orchestration protocol version"
        );
        assert!(!descriptor.server_version.is_empty());
        lab.finish().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn an_operate_session_answers_a_unary_call() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let client = lab.operator().await;
        let settings: Settings = client
            .call(GetSettings {})
            .await
            .expect("server.getSettings");
        assert!(
            settings.provider_instances.is_empty(),
            "a fresh lab lists {} provider instances",
            settings.provider_instances.len()
        );
        lab.finish().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_deferred_message_is_stored_with_its_author() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let client = lab.operator().await;
        let (_, thread) = project_and_thread(&lab, &client).await;
        let message = deferred(&thread, "a deferred hello");
        dispatch(&client, Command::MessageDispatch(message.clone())).await;

        let stored = projection(&client, &thread).await;
        assert_sent!(stored.thread.id, thread, "the thread id");
        let found = stored
            .messages
            .iter()
            .find(|m| m.id == message.message_id)
            .expect("message in projection");
        assert_sent!(found.text, "a deferred hello", "the stored text");
        assert_sent!(found.role, Role::User, "the role");
        assert_sent!(found.created_by, Actor::User, "the author");
        assert_sent!(found.creation_source, CreationSource::Web, "the source");
        lab.finish().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn the_same_command_id_twice_is_one_command() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let client = lab.operator().await;
        let (_, thread) = project_and_thread(&lab, &client).await;
        let message = deferred(&thread, "sent twice at once");
        let command_id = CommandId::random();
        let send = || DispatchCommand {
            command_id: command_id.clone(),
            command: Command::MessageDispatch(message.clone()),
        };

        let (first, second) = tokio::join!(client.call(send()), client.call(send()));
        let (first, second) = (first.expect("first send"), second.expect("second send"));
        assert_sent!(first.sequence, second.sequence, "the second sequence");
        let replay = client.call(send()).await.expect("replay");
        assert_sent!(replay.sequence, first.sequence, "the replay's sequence");

        let stored = projection(&client, &thread).await;
        assert_eq!(
            stored
                .messages
                .iter()
                .filter(|m| m.id == message.message_id)
                .count(),
            1
        );
        assert_eq!(stored.messages.len(), 1);
        lab.finish().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn an_uploaded_file_travels_on_a_message_and_downloads_intact() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let client = lab.operator().await;
        let (_, thread) = project_and_thread(&lab, &client).await;
        let bytes = b"delivery = 42\nline two\n".to_vec();
        let upload = client
            .upload_attachment("offer.txt", "text/plain", bytes.clone())
            .await
            .expect("upload");
        assert_sent!(upload.size_bytes, bytes.len() as u64, "the uploaded size");

        let mut message = deferred(&thread, "the file");
        message.attachments = vec![upload.clone()];
        dispatch(&client, Command::MessageDispatch(message.clone())).await;

        let stored = projection(&client, &thread).await;
        let file = stored
            .messages
            .iter()
            .flat_map(|m| &m.attachments)
            .find(|a| a.name == "offer.txt")
            .expect("stored attachment by file name");
        assert!(
            file.id != upload.id,
            "T3 Code gives the stored file its own id"
        );
        let downloaded = client.download_asset(&file.id).await.expect("download");
        assert_sent!(downloaded, bytes, "the downloaded file");
        lab.finish().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_message_sent_with_the_cli_shows_up() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let client = lab.operator().await;
        let (_, thread) = project_and_thread(&lab, &client).await;
        let text = marker("fromcli");
        let output = tokio::time::timeout(
            Duration::from_secs(60),
            lab.cli()
                .command(["thread", "send", thread.as_str(), &text, "--json"])
                .output(),
        )
        .await
        .expect("t3 thread send in time")
        .expect("t3 thread send runs");
        assert!(
            output.status.success(),
            "t3 thread send failed with {}",
            output.status
        );

        let stored = projection(&client, &thread).await;
        let found = stored
            .messages
            .iter()
            .find(|m| m.text == text)
            .expect("CLI message in projection");
        // The CLI speaks to T3 Code as an MCP client, so T3 Code records it as an agent's message.
        assert_sent!(found.created_by, Actor::Agent, "the author");
        assert_sent!(found.creation_source, CreationSource::Mcp, "the source");
        assert_sent!(found.role, Role::User, "the role");
        dispatch(
            &client,
            Command::ThreadStop {
                thread_id: thread.clone(),
                reason: None,
            },
        )
        .await;
        lab.finish().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_subscription_delivers_another_clients_messages() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let writer = lab.operator().await;
        let (_, thread) = project_and_thread(&lab, &writer).await;
        let reader = lab.client(&[Scope::OrchestrationRead]).await;
        let mut stream = reader
            .subscribe(SubscribeThread {
                thread_id: thread.clone(),
            })
            .await
            .expect("subscribe");
        let first = within("first item", stream.next())
            .await
            .expect("first item")
            .expect("first item decodes");
        assert!(
            matches!(first, ThreadStreamItem::Snapshot { .. }),
            "the first item is not a snapshot"
        );

        // T3 Code stops a stream after a few unacked chunks (8 on 0.1.17), so twenty messages
        // arrive only if every chunk is acked.
        let mut sent = Vec::new();
        for n in 0..20 {
            let message = deferred(&thread, &format!("streamed {n}"));
            sent.push(message.message_id.clone());
            dispatch(&writer, Command::MessageDispatch(message)).await;
        }
        let mut seen = Vec::new();
        let mut chunks = 0;
        while seen.len() < sent.len() {
            let item = within(
                &format!("stream after {chunks} items, saw {seen:?}"),
                stream.next(),
            )
            .await
            .expect("stream open")
            .expect("item decodes");
            chunks += 1;
            if let ThreadStreamItem::Event {
                event: ThreadEvent::MessageUpdated(message),
                ..
            } = item
                && sent.contains(&message.id)
                && !seen.contains(&message.id)
            {
                seen.push(message.id);
            }
        }
        assert_eq!(seen, sent);
        assert!(chunks > 20, "only {chunks} items");
        lab.finish().await;
    })
    .await;
}

/// The frame the adapter sends when a subscription is dropped, checked without the adapter: T3
/// Code ends the stream with an `Exit` and the connection goes on.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn an_interrupt_ends_a_stream_and_the_connection_goes_on() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let operator = lab.operator().await;
        let (_, thread) = project_and_thread(&lab, &operator).await;
        let mut socket = lab.raw_socket(&[Scope::OrchestrationRead]).await;
        send_frame(
            &mut socket,
            json!({ "_tag": "Request", "id": "1", "tag": "orchestration.subscribeThread",
                    "payload": { "threadId": thread.as_str() }, "headers": [] }),
        )
        .await;
        let first = next_frames(&mut socket).await;
        assert!(
            first
                .iter()
                .any(|f| f["_tag"] == "Chunk" && f["requestId"] == "1"),
            "no chunk for the subscription in {} frames",
            first.len()
        );
        send_frame(&mut socket, json!({ "_tag": "Ack", "requestId": "1" })).await;
        send_frame(
            &mut socket,
            json!({ "_tag": "Interrupt", "requestId": "1" }),
        )
        .await;

        let mut ended = false;
        while !ended {
            for frame in next_frames(&mut socket).await {
                assert!(frame["_tag"] != "Defect", "T3 Code sent a Defect");
                ended |= frame["_tag"] == "Exit" && frame["requestId"] == "1";
            }
        }
        send_frame(
            &mut socket,
            json!({ "_tag": "Request", "id": "2", "tag": "server.getSettings",
                    "payload": {}, "headers": [] }),
        )
        .await;
        let answer = next_frames(&mut socket).await;
        assert!(
            answer.iter().any(|f| f["_tag"] == "Exit"
                && f["requestId"] == "2"
                && f["exit"]["_tag"] == "Success"),
            "no successful Exit for the call in {} frames",
            answer.len()
        );
        drop(socket);
        lab.finish().await;
    })
    .await;
}

/// A unary request interrupted at once still ends with one `Exit` for its id, whether the work
/// finished first or the interrupt stopped it, and the connection goes on. The adapter holds a
/// dropped call's slot until that `Exit` (`transport.rs`).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn an_interrupted_call_still_ends_with_its_exit() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let operator = lab.operator().await;
        let (_, thread) = project_and_thread(&lab, &operator).await;
        let mut socket = lab.raw_socket(&[Scope::OrchestrationRead]).await;
        for id in ["1", "2", "3"] {
            send_frame(
                &mut socket,
                json!({ "_tag": "Request", "id": id, "tag": "orchestration.getThreadProjection",
                        "payload": { "threadId": thread.as_str(), "fields": ["messages"] },
                        "headers": [] }),
            )
            .await;
            send_frame(&mut socket, json!({ "_tag": "Interrupt", "requestId": id })).await;
        }
        let mut exits = Vec::new();
        while exits.len() < 3 {
            for frame in next_frames(&mut socket).await {
                assert!(frame["_tag"] != "Defect", "T3 Code sent a Defect");
                if frame["_tag"] == "Exit" {
                    let id = frame["requestId"].as_str().unwrap_or_default().to_owned();
                    assert!(!exits.contains(&id), "a second Exit for {id}");
                    exits.push(id);
                }
            }
        }
        exits.sort();
        assert_eq!(exits, ["1", "2", "3"]);
        send_frame(
            &mut socket,
            json!({ "_tag": "Request", "id": "4", "tag": "server.getSettings",
                    "payload": {}, "headers": [] }),
        )
        .await;
        let answer = next_frames(&mut socket).await;
        assert!(
            answer.iter().any(|f| f["_tag"] == "Exit"
                && f["requestId"] == "4"
                && f["exit"]["_tag"] == "Success"),
            "no successful Exit for the call in {} frames",
            answer.len()
        );
        drop(socket);
        lab.finish().await;
    })
    .await;
}

/// A consumer that stops reading pauses the stream, and nothing is lost when it reads again. It
/// would pass with eager acks too: `a_chunk_is_acked_only_when_the_consumer_takes_it` in
/// `tests/integration/transport.rs` is the test that guards acking on consume.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_slow_consumer_gets_every_item_after_a_pause() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let writer = lab.operator().await;
        let (_, thread) = project_and_thread(&lab, &writer).await;
        let mut stream = lab
            .client(&[Scope::OrchestrationRead])
            .await
            .subscribe(SubscribeThread {
                thread_id: thread.clone(),
            })
            .await
            .expect("subscribe");
        let mut sent = Vec::new();
        for n in 0..20 {
            let message = deferred(&thread, &format!("while nobody reads {n}"));
            sent.push(message.message_id.clone());
            dispatch(&writer, Command::MessageDispatch(message)).await;
        }
        tokio::time::sleep(Duration::from_secs(3)).await;

        let mut seen = Vec::new();
        let mut items = 0;
        while seen.len() < sent.len() {
            let item = within(&format!("item {items}, saw {}", seen.len()), stream.next())
                .await
                .expect("stream open")
                .expect("item decodes");
            items += 1;
            if let ThreadStreamItem::Event {
                event: ThreadEvent::MessageUpdated(message),
                ..
            } = item
                && sent.contains(&message.id)
                && !seen.contains(&message.id)
            {
                seen.push(message.id);
            }
        }
        assert_eq!(seen, sent);
        lab.finish().await;
    })
    .await;
}

/// Dropping a subscription leaves its client working, and a subscription keeps working after its
/// client is dropped.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn subscriptions_and_clients_outlive_each_other() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let writer = lab.operator().await;
        let (_, thread) = project_and_thread(&lab, &writer).await;
        let reader = lab.client(&[Scope::OrchestrationRead]).await;
        let subscribe = || {
            reader.subscribe(SubscribeThread {
                thread_id: thread.clone(),
            })
        };
        drop(subscribe().await.expect("first subscribe"));
        let mut kept = subscribe().await.expect("second subscribe");
        within(
            "a call after a dropped subscription",
            reader.call(GetSettings {}),
        )
        .await
        .expect("the client still answers");
        drop(reader);

        let message = deferred(&thread, "after the client is gone");
        dispatch(&writer, Command::MessageDispatch(message.clone())).await;
        loop {
            let item = within("the kept stream", kept.next())
                .await
                .expect("stream open")
                .expect("item decodes");
            if let ThreadStreamItem::Event {
                event: ThreadEvent::MessageUpdated(stored),
                ..
            } = item
                && stored.id == message.message_id
            {
                break;
            }
        }
        lab.finish().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn search_finds_settled_threads_and_skips_archived_ones() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let client = lab.operator().await;
        let (_, thread) = project_and_thread(&lab, &client).await;
        let word = marker("quince");
        let message = deferred(&thread, &format!("remember the {word} delivery"));
        dispatch(&client, Command::MessageDispatch(message.clone())).await;
        let search = || {
            client.call(SearchThreads {
                query: word.clone(),
                project_ids: None,
            })
        };

        let found = search().await.expect("search");
        assert!(
            found.matches.iter().any(
                |m| m.thread_id == thread && m.message_id.as_ref() == Some(&message.message_id)
            ),
            "the message not found among {} matches",
            found.matches.len()
        );

        dispatch(
            &client,
            Command::ThreadStop {
                thread_id: thread.clone(),
                reason: None,
            },
        )
        .await;
        dispatch(
            &client,
            Command::ThreadSettle {
                thread_id: thread.clone(),
            },
        )
        .await;
        let after_settle = projection(&client, &thread).await;
        assert!(
            after_settle.thread.settled_at.is_some(),
            "the thread has no settledAt"
        );
        let settled = search().await.expect("search after settle");
        assert!(
            settled.matches.iter().any(|m| m.thread_id == thread),
            "settled thread not found"
        );

        dispatch(
            &client,
            Command::ThreadArchive {
                thread_id: thread.clone(),
            },
        )
        .await;
        let archived = search().await.expect("search after archive");
        assert!(
            !archived.matches.iter().any(|m| m.thread_id == thread),
            "archived thread found"
        );

        let stored = projection(&client, &thread).await;
        assert!(stored.thread.archived_at.is_some());
        assert!(stored.messages.iter().any(|m| m.id == message.message_id));
        lab.finish().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_token_the_server_never_issued_is_refused_as_auth() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let forged = SessionToken::new("foldbots-not-a-session-token");
        let result = within("connect", T3Client::connect(&lab.endpoint(), &forged)).await;
        assert!(
            matches!(result, Err(T3Error::Auth { status: 401 | 403 })),
            "the forged token ended in {}, not Auth with 401 or 403",
            outcome(&result)
        );
        lab.finish().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_read_session_is_refused_a_mutation_and_still_reads() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let operator = lab.operator().await;
        let (_, thread) = project_and_thread(&lab, &operator).await;
        let reader = lab.client(&[Scope::OrchestrationRead]).await;

        let refused = reader
            .call(DispatchCommand {
                command_id: CommandId::random(),
                command: Command::MessageDispatch(deferred(&thread, "not allowed")),
            })
            .await;
        match &refused {
            Err(T3Error::Rejected { tag, cause }) => {
                assert_eq!(*tag, "orchestration.dispatchCommand");
                assert!(
                    cause.to_string().contains("orchestration:operate"),
                    "the refusal does not name the orchestration:operate scope"
                );
            }
            other => panic!("expected Rejected, got {}", outcome(other)),
        }
        let stored = projection(&reader, &thread).await;
        assert!(stored.messages.is_empty());
        lab.finish().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_provider_instance_written_to_settings_reads_back() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let admin = lab
            .client(&[
                Scope::OrchestrationRead,
                Scope::SettingsWrite,
                Scope::ProvidersManage,
            ])
            .await;
        let id = ProviderInstanceId::new("claudeAgent_labbot");
        let instance = ProviderInstance {
            driver: "claudeAgent".into(),
            enabled: true,
            config: Some(ProviderInstanceConfig {
                binary_path: Some(lab.dir().join("no-provider/claude")),
                home_path: Some(lab.dir().join("labbot-home")),
                ..ProviderInstanceConfig::default()
            }),
            extra: serde_json::Map::new(),
        };
        let patch = SettingsPatch {
            provider_instances: Some(BTreeMap::from([(id.clone(), instance.clone())])),
        };
        let written = admin
            .call(UpdateSettings {
                patch,
                ..UpdateSettings::default()
            })
            .await
            .expect("server.updateSettings");
        assert_sent!(
            typed(&written, &id),
            Some(instance.clone()),
            "the written instance"
        );

        let read = admin
            .call(GetSettings {})
            .await
            .expect("server.getSettings");
        assert_sent!(typed(&read, &id), Some(instance), "the instance read back");
        lab.finish().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn messages_and_files_survive_a_restart_and_a_replay_stays_single() {
    each_binary(|bin| async move {
        let mut lab = Lab::start(&bin).await;
        let client = lab.operator().await;
        let (_, thread) = project_and_thread(&lab, &client).await;
        let bytes = b"kept across restarts".to_vec();
        let upload = client
            .upload_attachment("kept.txt", "text/plain", bytes.clone())
            .await
            .expect("upload");
        let mut message = deferred(&thread, "before the restart");
        message.attachments = vec![upload];
        let command = DispatchCommand {
            command_id: CommandId::random(),
            command: Command::MessageDispatch(message.clone()),
        };
        let command_id = command.command_id.clone();
        let receipt = client.call(command).await.expect("dispatch");
        drop(client);

        lab.restart().await;
        let client = lab.operator().await;
        let stored = projection(&client, &thread).await;
        let kept = stored
            .messages
            .iter()
            .find(|m| m.id == message.message_id)
            .expect("message after restart");
        assert_sent!(kept.text, "before the restart", "the kept text");
        let file = kept
            .attachments
            .iter()
            .find(|a| a.name == "kept.txt")
            .expect("file after restart");
        assert_sent!(
            client
                .download_asset(&file.id)
                .await
                .expect("download after restart"),
            bytes,
            "the file after the restart"
        );

        let replay = client
            .call(DispatchCommand {
                command_id,
                command: Command::MessageDispatch(message.clone()),
            })
            .await
            .expect("replay after restart");
        assert_sent!(replay.sequence, receipt.sequence, "the replay's sequence");
        let stored = projection(&client, &thread).await;
        assert_eq!(
            stored
                .messages
                .iter()
                .filter(|m| m.id == message.message_id)
                .count(),
            1
        );
        lab.finish().await;
    })
    .await;
}

/// The runs of a thread, raw: the adapter does not read them yet.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ThreadRuns {
    thread_id: ThreadId,
    fields: [&'static str; 1],
}

impl Rpc for ThreadRuns {
    const TAG: &'static str = "orchestration.getThreadProjection";
    type Response = serde_json::Value;
}

/// T3 Code keeps `freshContext` on the run a message prepares, not on the message.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn fresh_context_reaches_the_run_of_its_message() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let client = lab.operator().await;
        let (_, thread) = project_and_thread(&lab, &client).await;
        let earlier = deferred(&thread, "earlier");
        dispatch(&client, Command::MessageDispatch(earlier.clone())).await;
        let mut message = deferred(&thread, "start over");
        message.fresh_context = Some(true);
        dispatch(&client, Command::MessageDispatch(message.clone())).await;

        let runs = client
            .call(ThreadRuns {
                thread_id: thread.clone(),
                fields: ["runs"],
            })
            .await
            .expect("thread runs");
        let fresh_context_of = |message: &MessageId| {
            runs["runs"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|run| run["userMessageId"] == message.as_str())
                .map(|run| run["freshContext"].clone())
        };
        assert_sent!(
            fresh_context_of(&message.message_id),
            Some(json!(true)),
            "freshContext of the message's run"
        );
        assert!(
            matches!(
                fresh_context_of(&earlier.message_id),
                Some(serde_json::Value::Null | serde_json::Value::Bool(false))
            ),
            "freshContext of the earlier run is set or missing"
        );
        lab.finish().await;
    })
    .await;
}

/// A call no T3 Code version knows.
#[derive(Serialize)]
struct NoSuchCall {}

impl Rpc for NoSuchCall {
    const TAG: &'static str = "foldbots.noSuchCall";
    type Response = serde_json::Value;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn an_unknown_tag_fails_typed_and_the_connection_keeps_working() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let client = lab.operator().await;
        match &client.call(NoSuchCall {}).await {
            Err(T3Error::Rejected { tag, cause }) => {
                assert_eq!(*tag, "foldbots.noSuchCall");
                assert!(
                    cause.to_string().contains("foldbots.noSuchCall"),
                    "the refusal does not name the call"
                );
            }
            other => panic!("expected Rejected, got {}", outcome(other)),
        }
        client
            .call(GetSettings {})
            .await
            .expect("next call on the same connection");
        lab.finish().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn killing_the_server_ends_pending_calls_and_streams_with_disconnected() {
    each_binary(|bin| async move {
        let mut lab = Lab::start(&bin).await;
        let client = lab.operator().await.with_timeout(Duration::from_secs(60));
        let (_, thread) = project_and_thread(&lab, &client).await;
        let mut stream = client
            .subscribe(SubscribeThread {
                thread_id: thread.clone(),
            })
            .await
            .expect("subscribe");
        within("snapshot", stream.next())
            .await
            .expect("snapshot")
            .expect("snapshot decodes");

        lab.freeze();
        let pending = tokio::spawn({
            let client = client.clone();
            async move { client.call(GetSettings {}).await }
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(
            !pending.is_finished(),
            "the call answered while the server was frozen"
        );
        lab.kill();

        let call = within("the pending call", pending).await.expect("task");
        assert!(
            matches!(call, Err(T3Error::Disconnected)),
            "the pending call ended in {}",
            outcome(&call)
        );
        let item = within("the stream's end", async {
            loop {
                match stream.next().await {
                    Some(Ok(_)) => continue,
                    other => return other,
                }
            }
        })
        .await;
        assert!(
            matches!(item, Some(Err(T3Error::Disconnected))),
            "the stream ended without Disconnected: {}",
            item.as_ref().map_or("no item", outcome)
        );
        assert!(
            within("the stream after Disconnected", stream.next())
                .await
                .is_none(),
            "the stream ends after Disconnected"
        );
        assert!(matches!(
            within("a call after Disconnected", client.call(GetSettings {})).await,
            Err(T3Error::Disconnected)
        ));
        lab.finish().await;
    })
    .await;
}

/// The guard's own test: a `codex` stand-in of the lab's making sits in `PATH`, T3 Code starts it,
/// and the lab must notice. Every other test fails when the guard sees anything.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn the_lab_sees_a_provider_process_that_starts() {
    each_binary(|bin| async move {
        let lab = Lab::start_with_provider_stand_in(&bin, WAITING_PROVIDER).await;
        let seen = lab.provider_evidence().await;
        assert!(
            seen.iter().any(|line| line.contains("/usr/bin/tail")),
            "the stand-in ran unseen ({} lines of evidence)",
            seen.len()
        );
        lab.finish().await;
    })
    .await;
}

/// A provider that answers T3 Code's probe and exits can run between two looks of the process
/// watch. T3 Code then reports it installed, and the lab must notice that instead.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn the_lab_sees_a_provider_that_t3_code_reports_installed() {
    each_binary(|bin| async move {
        let lab = Lab::start_with_provider_stand_in(&bin, ANSWERING_PROVIDER).await;
        let seen = lab.provider_evidence().await;
        assert!(
            seen.iter()
                .any(|line| line.starts_with("T3 Code resolved provider")),
            "T3 Code resolved the stand-in unseen ({} lines of evidence)",
            seen.len()
        );
        lab.finish().await;
    })
    .await;
}

/// A scripted provider may run the shell and the lab's tools and nothing else. One that starts
/// another program is seen like any provider.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn the_lab_sees_a_scripted_provider_that_runs_another_program() {
    each_binary(|bin| async move {
        let lab = Lab::start_guard_test(&bin, None, Some(WAITING_PROVIDER)).await;
        let seen = lab.provider_evidence().await;
        assert!(
            seen.iter().any(|line| line.contains("/usr/bin/tail")),
            "the scripted provider ran another program unseen ({} lines of evidence)",
            seen.len()
        );
        lab.finish().await;
    })
    .await;
}

/// Allowing the lab's scripted instance allows no other provider: a `codex` T3 Code finds in
/// `PATH` still fails the lab. The check that shows it is one T3 Code answered with the scripted
/// instance installed, so the guard judged both.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_scripted_lab_still_sees_a_provider_t3_code_finds_on_its_own() {
    each_binary(|bin| async move {
        let lab = Lab::start_guard_test(&bin, Some(ANSWERING_PROVIDER), Some(SCRIPTED_CODEX)).await;
        let checks = lab.status_checks();
        let check = checks
            .iter()
            .find(|check| {
                check
                    .listed
                    .iter()
                    .any(|p| p.instance_id == SCRIPTED_INSTANCE && p.installed)
            })
            .unwrap_or_else(|| {
                panic!(
                    "none of {} checks saw the scripted instance installed",
                    checks.len()
                )
            });
        assert!(
            check.reported.iter().any(|id| id == "codex"),
            "the guard missed the PATH provider"
        );
        assert!(
            !check.reported.iter().any(|id| id == SCRIPTED_INSTANCE),
            "the guard reported the lab's own scripted instance"
        );
        lab.finish().await;
    })
    .await;
}

/// The scripted provider T3 Code starts runs only allowed programs and is the only provider
/// T3 Code resolves, so a lab that uses it passes the guard.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_scripted_provider_answers_t3_code_and_passes_the_guard() {
    each_binary(|bin| async move {
        let lab = Lab::start_with_scripted_provider(&bin, SCRIPTED_CODEX).await;
        let client = lab.operator().await;
        let (_, thread) = scripted_thread(&lab, &client).await;
        start_run(&client, &thread, "nothing to ask").await;
        within("the scripted provider", async {
            while !lab
                .scripted_received()
                .iter()
                .any(|line| line["method"] == "turn/start")
            {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await;
        lab.finish().await;
    })
    .await;
}

/// The scripted provider reads a line's own `method`, `id`, `params`, and `result`, never a key
/// nested in a value or written inside a string.
#[test]
fn the_scripted_provider_reads_only_a_lines_own_fields() {
    let run = run_scripted_codex(&[
        r#"{"params":{"id":99,"method":"thread/start"},"method":"model/list","id":7}"#,
        r#"{"method":"initialized","params":{"id":5,"method":"turn/start"}}"#,
        r#"{"id":8,"method":"turn/start","params":{"input":[{"type":"text","text":"{\"threadId\":\"t-wrong\"} lab-ask:command"}],"threadId":"t-1"}}"#,
        r#"{"result":{"decision":"decline","note":"{\"id\":\"lab-ask-9\",\"method\":\"x\"}"},"id":"lab-ask-1"}"#,
    ]);
    assert_eq!(run.unexpected, Vec::<String>::new());
    assert_eq!(run.sent[0], json!({ "id": 7, "result": { "data": [] } }));
    assert_eq!(run.sent[1]["id"], 8);
    assert_eq!(run.sent[2]["method"], "turn/started");
    assert_eq!(run.sent[2]["params"]["threadId"], "t-1");
    assert_eq!(run.sent[3]["id"], "lab-ask-1");
    assert_eq!(
        run.sent[3]["method"],
        "item/commandExecution/requestApproval"
    );
    assert_eq!(run.sent[3]["params"]["threadId"], "t-1");
    assert_eq!(run.sent[4]["method"], "turn/completed");
    assert_eq!(run.sent[4]["params"]["threadId"], "t-1");
    assert_eq!(run.sent.len(), 5, "{:?}", run.sent);
    assert_eq!(
        run.received,
        [
            json!({ "method": "model/list" }),
            json!({ "method": "initialized" }),
            json!({ "method": "turn/start" }),
            json!({ "id": "lab-ask-1", "result": {
                "decision": "decline", "note": "{\"id\":\"lab-ask-9\",\"method\":\"x\"}"
            } }),
        ]
    );
}

/// What the scripted provider did not expect, it names, and the lab fails the test for it.
#[test]
fn the_scripted_provider_names_what_it_did_not_expect() {
    let run = run_scripted_codex(&[
        r#"{"id":3,"method":"lab/unknown","params":{}}"#,
        r#"{"id":"lab-ask-5","result":{}}"#,
        r#"{"id":4,"method":"turn/start","params":{"input":[]}}"#,
        "not json",
    ]);
    assert_eq!(
        run.unexpected,
        [
            "an unknown method lab/unknown",
            "an answer to lab-ask-5, which the stand-in never asked",
            "turn/start without a threadId",
            "a line with neither a method nor an id",
        ]
    );
    assert_eq!(run.sent[0]["id"], 3);
    assert_eq!(run.sent[0]["error"]["code"], -32601);
    assert_eq!(run.sent[1]["id"], 4);
    assert_eq!(run.sent.len(), 2, "{:?}", run.sent);
}

/// An object key may be empty in JSON. The scripted provider reads such a line on, in the line
/// itself and in its params, and notes it like any other.
#[test]
fn the_scripted_provider_reads_a_line_with_an_empty_key() {
    let run = run_scripted_codex(&[
        r#"{"":1,"id":7,"method":"model/list"}"#,
        r#"{"id":8,"method":"turn/start","params":{"":"x","input":[],"threadId":"t-1"}}"#,
    ]);
    assert_eq!(run.unexpected, Vec::<String>::new());
    assert_eq!(run.sent[0], json!({ "id": 7, "result": { "data": [] } }));
    assert_eq!(run.sent[1]["id"], 8);
    assert_eq!(run.sent[2]["params"]["threadId"], "t-1");
    assert_eq!(
        run.received,
        [
            json!({ "method": "model/list" }),
            json!({ "method": "turn/start" })
        ]
    );
}

/// A `turn/interrupt` that does not name its thread and turn cannot be answered with a valid
/// `turn/completed`. The scripted provider refuses it and names it.
#[test]
fn the_scripted_provider_names_an_interrupt_without_its_thread_or_turn() {
    let run = run_scripted_codex(&[
        r#"{"id":9,"method":"turn/interrupt","params":{"turnId":"lab-turn-1"}}"#,
        r#"{"id":10,"method":"turn/interrupt","params":{"threadId":"t-1"}}"#,
    ]);
    assert_eq!(
        run.unexpected,
        [
            "turn/interrupt without a threadId or a turnId",
            "turn/interrupt without a threadId or a turnId",
        ]
    );
    assert_eq!(run.sent[0]["id"], 9);
    assert_eq!(run.sent[0]["error"]["code"], -32601);
    assert_eq!(run.sent[1]["id"], 10);
    assert_eq!(run.sent.len(), 2, "{:?}", run.sent);
}

/// An answer to an ask the scripted provider never made is named as such, whatever its number:
/// one too long for the shell's integers, or one written with a leading zero.
#[test]
fn the_scripted_provider_names_an_answer_to_an_ask_number_it_never_used() {
    let run = run_scripted_codex(&[
        r#"{"id":8,"method":"turn/start","params":{"input":[],"threadId":"t-1"}}"#,
        r#"{"id":"lab-ask-99999999999999999999","result":{}}"#,
        r#"{"id":"lab-ask-01","result":{}}"#,
    ]);
    assert_eq!(
        run.unexpected,
        [
            "an answer to lab-ask-99999999999999999999, which the stand-in never asked",
            "an answer to lab-ask-01, which the stand-in never asked",
        ]
    );
}

/// A scripted lab fails the test when its provider names something it did not expect.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_scripted_lab_fails_when_its_provider_saw_the_unexpected() {
    use futures_util::FutureExt;
    each_binary(|bin| async move {
        let lab = Lab::start_with_scripted_provider(&bin, SCRIPTED_CODEX).await;
        std::fs::write(
            lab.scripted_dir().join("unexpected.log"),
            "an unknown method lab/planted\n",
        )
        .expect("plant a line");
        let finished = std::panic::AssertUnwindSafe(lab.finish())
            .catch_unwind()
            .await;
        let message = finished
            .err()
            .and_then(|panic| panic.downcast::<String>().ok())
            .expect("the lab fails the test");
        assert!(message.contains("lab/planted"), "{message}");
    })
    .await;
}

/// T3 Code hands the Codex app server a bearer token for its own MCP server in `thread/start`. The
/// scripted provider notes that it came and keeps no copy of it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn the_scripted_provider_keeps_no_credential() {
    each_binary(|bin| async move {
        let lab = Lab::start_with_scripted_provider(&bin, SCRIPTED_CODEX).await;
        let client = lab.operator().await;
        let (_, thread) = scripted_thread(&lab, &client).await;
        start_run(&client, &thread, "nothing to ask").await;
        within("the scripted provider", async {
            while !lab
                .scripted_received()
                .iter()
                .any(|line| line["method"] == "turn/start")
            {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await;
        let holding = lab.scripted_files_holding_a_credential();
        assert!(
            holding.is_empty(),
            "the scripted provider wrote a credential to {holding:?}"
        );
        assert!(
            lab.scripted_received()
                .iter()
                .any(|line| line["method"] == "thread/start" && line["credential"] == true),
            "T3 Code sent no credential in thread/start, so this test proves nothing"
        );
        lab.finish().await;
    })
    .await;
}

/// Waits until `thread` has a pending request and reads them all.
async fn wait_for_pending(client: &T3Client, thread: &ThreadId) -> Vec<PendingRequest> {
    within("a pending request", async {
        loop {
            let read = client
                .call(GetPendingRequests::new(thread.clone()))
                .await
                .expect("pending requests");
            assert_sent!(&read.thread_id, thread, "the projection's thread");
            if !read.requests.is_empty() {
                return read.requests;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
}

/// One run that asks a request of each kind the scripted provider raises, each on its own thread.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn requests_of_each_kind_are_read_while_they_wait() {
    each_binary(|bin| async move {
        let lab = Lab::start_with_scripted_provider(&bin, SCRIPTED_CODEX).await;
        let client = lab.operator().await;
        let (project, quiet) = scripted_thread(&lab, &client).await;
        let reader = lab.client(&[Scope::OrchestrationRead]).await;
        let none = reader
            .call(GetPendingRequests::new(quiet.clone()))
            .await
            .expect("pending requests of a quiet thread");
        assert!(
            none.requests.is_empty(),
            "a quiet thread waits on {} requests",
            none.requests.len()
        );

        let mut asked = Vec::new();
        for kind in ["command", "file-change", "question"] {
            let thread = scripted_thread_in(&client, &project).await;
            start_run(&client, &thread, &format!("please lab-ask:{kind}")).await;
            asked.push(thread);
        }
        let command = wait_for_pending(&reader, &asked[0]).await;
        let file_change = wait_for_pending(&reader, &asked[1]).await;
        let question = wait_for_pending(&reader, &asked[2]).await;
        let default_decisions = [
            ApprovalDecision::Cancel,
            ApprovalDecision::Decline,
            ApprovalDecision::AcceptForSession,
            ApprovalDecision::Accept,
        ];

        let command = only(command);
        assert_sent!(command.kind(), &RequestKind::Command, "the kind");
        assert_sent!(command.thread_id(), &asked[0], "the thread");
        assert!(
            command.created_at().starts_with("20"),
            "the created time does not start with a year"
        );
        assert!(
            matches!(
                command.response_capability(),
                ResponseCapability::Live { .. }
            ),
            "the response capability is not live"
        );
        let Ask::Approval(approval) = command.ask() else {
            panic!("the command request reads as no approval")
        };
        // A prompt is a command line, which can hold a credential: it is never printed.
        assert!(
            approval
                .prompt()
                .is_some_and(|p| p.starts_with("printf lab")),
            "the prompt does not name the lab's command"
        );
        assert_sent!(
            approval.reason(),
            Some("The lab asks to run a command."),
            "the command's reason"
        );
        let offered: Vec<_> = approval
            .options()
            .iter()
            .map(|o| o.decision().clone())
            .collect();
        assert_sent!(offered, default_decisions, "the offered decisions");

        let file_change = only(file_change);
        assert_sent!(file_change.kind(), &RequestKind::FileChange, "the kind");
        let Ask::Approval(approval) = file_change.ask() else {
            panic!("the file change request reads as no approval")
        };
        assert_sent!(
            approval.reason(),
            Some("The lab asks to change a file."),
            "the file change's reason"
        );

        let question = only(question);
        assert_sent!(question.kind(), &RequestKind::UserInput, "the kind");
        let Ask::Questions(questions) = question.ask() else {
            panic!("the question request reads as no questions")
        };
        let [color] = questions.as_slice() else {
            panic!("expected one question, read {}", questions.len())
        };
        assert_sent!(color.id(), &QuestionId::new("color"), "the question id");
        assert_sent!(
            color.question(),
            "Which color does the lab paint?",
            "the question"
        );
        let answers: Vec<&str> = color.options().iter().map(QuestionOption::answer).collect();
        assert_sent!(answers, ["Red", "Blue"], "the options' answers");

        lab.finish().await;
    })
    .await;
}

/// The answers T3 Code has sent the scripted provider, in order, once there are `count`.
async fn answers_received(lab: &Lab, count: usize) -> Vec<serde_json::Value> {
    within(&format!("{count} answers at the provider"), async {
        loop {
            let answers: Vec<_> = lab
                .scripted_received()
                .into_iter()
                .filter(|line| {
                    line["method"].is_null()
                        && line["id"]
                            .as_str()
                            .is_some_and(|id| id.starts_with("lab-ask-"))
                })
                .map(|line| line["result"].clone())
                .collect();
            if answers.len() >= count {
                return answers;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
}

/// The owner answers in another client than the one that read the request, as the bots app and
/// T3 Code do.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn an_approval_and_answers_reach_the_agent() {
    each_binary(|bin| async move {
        let lab = Lab::start_with_scripted_provider(&bin, SCRIPTED_CODEX).await;
        let client = lab.operator().await;
        let answering = lab.operator().await;
        let (project, command) = scripted_thread(&lab, &client).await;

        start_run(&client, &command, "please lab-ask:command").await;
        let request = only(wait_for_pending(&client, &command).await);
        let respond = request
            .decide(ApprovalDecision::Decline)
            .expect("decline is offered");
        answering.call(respond).await.expect("decline");
        assert_sent!(
            answers_received(&lab, 1).await,
            [json!({ "decision": "decline" })],
            "what the provider received"
        );
        assert_nothing_pending(&client, &command).await;

        let question = scripted_thread_in(&client, &project).await;
        start_run(&client, &question, "please lab-ask:question").await;
        let request = only(wait_for_pending(&client, &question).await);
        let respond = request
            .answer(BTreeMap::from([(
                QuestionId::new("color"),
                Answer::Choice("Blue".into()),
            )]))
            .expect("Blue is offered");
        answering.call(respond).await.expect("answer");
        assert_sent!(
            answers_received(&lab, 2).await[1],
            json!({ "answers": { "color": { "answers": ["Blue"] } } }),
            "what the provider received"
        );
        assert_nothing_pending(&client, &question).await;

        // A Codex question says nothing of the owner's own words, which T3 Code then takes.
        let own_words = scripted_thread_in(&client, &project).await;
        start_run(&client, &own_words, "please lab-ask:question").await;
        let request = only(wait_for_pending(&client, &own_words).await);
        let Ask::Questions(questions) = request.ask() else {
            panic!("the question request reads as no questions")
        };
        assert!(questions[0].allow_custom_answer());
        let respond = request
            .answer(BTreeMap::from([(
                QuestionId::new("color"),
                Answer::Text("Green".into()),
            )]))
            .expect("own words are taken");
        answering.call(respond).await.expect("answer in own words");
        assert_sent!(
            answers_received(&lab, 3).await[2],
            json!({ "answers": { "color": { "answers": ["Green"] } } }),
            "what the provider received"
        );
        assert_nothing_pending(&client, &own_words).await;
        lab.finish().await;
    })
    .await;
}

/// Checks that `thread` waits on no request.
async fn assert_nothing_pending(client: &T3Client, thread: &ThreadId) {
    let left = client
        .call(GetPendingRequests::new(thread.clone()))
        .await
        .expect("pending requests");
    assert!(
        left.requests.is_empty(),
        "the thread still waits on {} requests",
        left.requests.len()
    );
}

/// Why the adapter checks a decision against what the request offered: T3 Code does not. It takes
/// a decision outside the four its own client offers and passes it to the agent.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn t3_code_passes_on_an_answer_the_request_did_not_offer() {
    each_binary(|bin| async move {
        let lab = Lab::start_with_scripted_provider(&bin, SCRIPTED_CODEX).await;
        let client = lab.operator().await;
        let (_, command) = scripted_thread(&lab, &client).await;
        start_run(&client, &command, "please lab-ask:command").await;
        let request = only(wait_for_pending(&client, &command).await);
        assert_eq!(
            request.decide(ApprovalDecision::AcceptAlways).err(),
            Some(AnswerError::NotOffered(ApprovalDecision::AcceptAlways))
        );
        client
            .call(RawCommand(json!({
                "type": "runtime-request.respond",
                "commandId": CommandId::random(),
                "threadId": command,
                "requestId": request.id(),
                "decision": "acceptAlways",
            })))
            .await
            .expect("T3 Code takes acceptAlways");
        assert_sent!(
            answers_received(&lab, 1).await,
            [json!({ "decision": "acceptForSession" })],
            "what the provider received"
        );
        lab.finish().await;
    })
    .await;
}

/// Reads `stream` into `watch` until a change matches `wanted`, and returns that change.
async fn watch_until(
    stream: &mut Subscription<RequestStreamItem>,
    watch: &mut RequestWatch,
    what: &str,
    wanted: impl Fn(&RequestChange) -> bool,
) -> RequestChange {
    within(what, async {
        loop {
            let item = stream
                .next()
                .await
                .expect("stream open")
                .expect("item decodes");
            let Ok(changes) = watch.apply(&item) else {
                panic!("the watch refused an item of its own thread's stream")
            };
            if let Some(change) = changes.into_iter().find(|c| wanted(c)) {
                return change;
            }
        }
    })
    .await
}

/// A reader sees a request arrive on the thread stream, with what it asks, and go away when
/// another client answers it. A reader that subscribes later finds it in the snapshot.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn the_stream_shows_a_request_arrive_and_go_away() {
    each_binary(|bin| async move {
        let lab = Lab::start_with_scripted_provider(&bin, SCRIPTED_CODEX).await;
        let client = lab.operator().await;
        let answering = lab.operator().await;
        let (project, thread) = scripted_thread(&lab, &client).await;
        let reader = lab.client(&[Scope::OrchestrationRead]).await;
        let mut stream = reader
            .subscribe(SubscribeRequests {
                thread_id: thread.clone(),
            })
            .await
            .expect("subscribe");
        let mut watch = RequestWatch::new(thread.clone());

        start_run(&client, &thread, "please lab-ask:command").await;
        let raised = watch_until(
            &mut stream,
            &mut watch,
            "the request to arrive",
            |c| matches!(c, RequestChange::Raised(r) if matches!(r.ask(), Ask::Approval(_))),
        )
        .await;
        let RequestChange::Raised(request) = raised else {
            unreachable!("matched Raised")
        };
        assert_sent!(request.kind(), &RequestKind::Command, "the kind");
        assert_sent!(request.thread_id(), &thread, "the thread");
        assert_sent!(
            watch.pending(),
            std::slice::from_ref(&request),
            "what the watch holds"
        );

        let late = lab.client(&[Scope::OrchestrationRead]).await;
        let mut late_stream = late
            .subscribe(SubscribeRequests {
                thread_id: thread.clone(),
            })
            .await
            .expect("subscribe late");
        let first = within("the late snapshot", late_stream.next())
            .await
            .expect("stream open")
            .expect("item decodes");
        let mut late_watch = RequestWatch::new(thread.clone());
        assert_sent!(
            late_watch.apply(&first),
            Ok(vec![RequestChange::Raised(request.clone())]),
            "what the late snapshot raises"
        );
        // The same snapshot again raises nothing: the request did not change.
        assert_sent!(
            watch.apply(&first),
            Ok(vec![]),
            "what the same snapshot raises again"
        );
        assert_sent!(
            watch.pending(),
            std::slice::from_ref(&request),
            "what the watch holds"
        );

        // Another thread's stream names its own thread, and the watch refuses it.
        let other = scripted_thread_in(&client, &project).await;
        let mut other_stream = late
            .subscribe(SubscribeRequests {
                thread_id: other.clone(),
            })
            .await
            .expect("subscribe to another thread");
        let other_first = within("the other thread's snapshot", other_stream.next())
            .await
            .expect("stream open")
            .expect("item decodes");
        assert_sent!(
            watch.apply(&other_first),
            Err(RequestWatchError::OtherThread {
                watched: thread.clone(),
                sent: other.clone(),
            }),
            "what the watch makes of another thread's snapshot"
        );
        assert_sent!(
            watch.pending(),
            std::slice::from_ref(&request),
            "what the watch holds"
        );
        drop(other_stream);

        answering
            .call(request.decide(ApprovalDecision::Decline).expect("offered"))
            .await
            .expect("decline");
        let ended = watch_until(&mut stream, &mut watch, "the request to go away", |c| {
            matches!(c, RequestChange::Ended { .. })
        })
        .await;
        assert_sent!(
            ended,
            RequestChange::Ended {
                id: request.id().clone(),
                status: Some(RequestStatus::Resolved),
                answer: Some(GivenAnswer::Decision {
                    decision: ApprovalDecision::Decline,
                    feedback: None,
                }),
            },
            "the end of the request"
        );
        assert!(
            watch.pending().is_empty(),
            "the watch still holds {} requests",
            watch.pending().len()
        );
        drop(late_stream);
        drop(stream);
        lab.finish().await;
    })
    .await;
}

/// What T3 Code refused, read as a [`RequestRefusal`].
async fn refused<R: Rpc>(client: &T3Client, call: R) -> RequestRefusal {
    let result = client.call(call).await;
    let Err(error) = &result else {
        panic!("T3 Code took the call")
    };
    RequestRefusal::read(error)
        .unwrap_or_else(|| panic!("a refusal the adapter does not read: {}", outcome(&result)))
}

/// Each refusal T3 Code can tell apart reads as its own case. An id from another thread reads as
/// one T3 Code never made, because T3 Code looks a request up by thread and id together.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn a_refused_answer_says_why_as_far_as_t3_code_tells() {
    each_binary(|bin| async move {
        let lab = Lab::start_with_scripted_provider(&bin, SCRIPTED_CODEX).await;
        let client = lab.operator().await;
        let answering = lab.operator().await;
        let (project, command) = scripted_thread(&lab, &client).await;
        let quiet = scripted_thread_in(&client, &project).await;
        start_run(&client, &command, "please lab-ask:command").await;
        let request = only(wait_for_pending(&client, &command).await);

        // The adapter makes an answer only from a request T3 Code sent, so the commands that name
        // another request or thread are built by hand.
        let command_for = |kind: &str, thread: &ThreadId, request: &RuntimeRequestId| {
            let mut command = json!({
                "type": kind,
                "commandId": CommandId::random(),
                "threadId": thread,
                "requestId": request,
            });
            if kind == "runtime-request.respond" {
                command["decision"] = json!("accept");
            }
            RawCommand(command)
        };
        let accept = |thread: &ThreadId, request: &RuntimeRequestId| {
            command_for("runtime-request.respond", thread, request)
        };
        let no_thread = ThreadId::random();
        assert_eq!(
            refused(
                &client,
                accept(&command, &RuntimeRequestId::new("lab-no-such-request"))
            )
            .await,
            RequestRefusal::NotFound
        );
        assert_eq!(
            refused(&client, accept(&quiet, request.id())).await,
            RequestRefusal::NotFound
        );
        assert_eq!(
            refused(&client, accept(&no_thread, request.id())).await,
            RequestRefusal::ThreadNotFound
        );
        assert_eq!(
            refused(
                &client,
                command_for("thread.user-input.dismiss", &no_thread, request.id())
            )
            .await,
            RequestRefusal::ThreadNotFound
        );
        let feedback = request
            .decline_with_feedback("not now")
            .expect("decline is offered");
        assert_eq!(
            refused(&client, feedback).await,
            RequestRefusal::FeedbackNotTaken
        );

        answering
            .call(request.decide(ApprovalDecision::Decline).expect("offered"))
            .await
            .expect("decline");
        assert_eq!(
            refused(
                &client,
                request.decide(ApprovalDecision::Accept).expect("offered")
            )
            .await,
            RequestRefusal::Ended(RequestStatus::Resolved)
        );

        let question = scripted_thread_in(&client, &project).await;
        start_run(&client, &question, "please lab-ask:question").await;
        let asked = only(wait_for_pending(&client, &question).await);
        // The run waits on the question, so the adapter refuses to put it aside, and T3 Code
        // refuses a dismiss built by hand.
        assert_eq!(asked.dismiss().err(), Some(AnswerError::NotDismissible));
        let dismiss = || command_for("thread.user-input.dismiss", &question, asked.id());
        assert_eq!(
            refused(&client, dismiss()).await,
            RequestRefusal::NeedsAnswer
        );
        let red = BTreeMap::from([(QuestionId::new("color"), Answer::Choice("Red".into()))]);
        answering
            .call(asked.answer(red).expect("Red is offered"))
            .await
            .expect("answer");
        assert_eq!(
            refused(&client, dismiss()).await,
            RequestRefusal::NotWaiting
        );
        lab.finish().await;
    })
    .await;
}

/// A command the adapter has no type for, as T3 Code reads it.
#[derive(Serialize)]
#[serde(transparent)]
struct RawCommand(serde_json::Value);

impl Rpc for RawCommand {
    const TAG: &'static str = "orchestration.dispatchCommand";
    type Response = serde_json::Value;
}

/// A server binary in a shared directory such as `/usr/local/bin` must not allow its neighbors,
/// a provider CLI among them. What the stable package ships under its own tree stays allowed.
#[test]
fn the_guard_allows_the_server_and_its_package_and_not_its_neighbors() {
    let dir = tempfile::tempdir().expect("temp dir");
    let bin = std::fs::canonicalize(dir.path()).expect("temp dir path");
    let executable = |path: &std::path::Path, bytes: &[u8]| {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(path, bytes).expect("write");
        std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .expect("mode");
    };
    let server = bin.join("t3");
    let monitor = bin.join("resource-monitor/linux-x64/t3-resource-monitor");
    executable(&server, b"\x7fELF stand-in");
    executable(&monitor, b"\x7fELF stand-in");
    for neighbor in ["codex", "claude"] {
        executable(&bin.join(neighbor), b"#!/bin/sh\n");
    }
    let lab = tempfile::tempdir().expect("lab dir");
    let allowed = Allowed::new(lab.path(), &server);
    assert!(allowed.allows(&server, &[]), "the server");
    assert!(
        allowed.allows(&monitor, &[]),
        "the package's resource monitor"
    );
    for neighbor in ["codex", "claude"] {
        assert!(
            !allowed.allows(&bin.join(neighbor), &[]),
            "{neighbor} next to the server was allowed"
        );
    }
}

/// A status with no provider in it has settled nothing. The guard waits, and fails closed.
#[test]
fn an_empty_provider_status_is_not_settled() {
    let status = |installed: bool, status: &str| -> ProviderStatus {
        serde_json::from_value(json!({
            "instanceId": "codex",
            "installed": installed,
            "status": status,
        }))
        .expect("provider status")
    };
    assert!(!providers_settled(&[]), "an empty list settled");
    assert!(providers_settled(&[status(false, "error")]));
    assert!(!providers_settled(&[status(true, "ready")]));
}

/// T3 Code runs the login shell with `-ilc <command>` today. Any other argv shape must still run
/// the command and nothing else, or T3 Code falls back to the user's real login shell.
#[test]
fn the_shell_stand_in_runs_its_last_argument_for_any_argv_shape() {
    let dir = tempfile::tempdir().expect("temp dir");
    let argvs = [
        &["-ilc", "echo ran"][..],
        &["-i", "-l", "-c", "echo ran"],
        &["-lc", "echo ran"],
        &["-c", "echo ran"],
    ];
    let outputs = with_written_program(&dir.path().join("sh"), SHELL_SHIM, |shim| {
        argvs.map(|argv| {
            std::process::Command::new(shim)
                .args(argv)
                .env_clear()
                .env("HOME", dir.path())
                .output()
                .expect("run shim")
        })
    });
    for (argv, output) in argvs.iter().zip(outputs) {
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "ran\n",
            "argv {argv:?}: {output:?}"
        );
    }
}

#[path = "contract/engine.rs"]
mod engine_contract;

#[path = "contract/confined.rs"]
mod confined;

#[path = "contract/login.rs"]
mod login;

#[path = "contract/turn.rs"]
mod turn;

#[path = "contract/talk.rs"]
mod talk;
