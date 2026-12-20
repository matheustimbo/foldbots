//! Contract tests: what real T3 Code servers answer, once per binary in `T3_BINS`.
//! Run them with `mise run contract`.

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
    Answer, AnswerError, ApprovalDecision, Ask, PendingRequest, QuestionOption, RequestChange,
    RequestKind, RequestRefusal, RequestStatus, RequestStreamItem, RequestWatch, RequestWatchError,
    ResponseCapability,
};
use t3_adapter::rpc::{
    DispatchCommand, GetPendingRequests, GetSettings, Rpc, SearchThreads, SettingsPatch,
    SubscribeRequests, SubscribeThread, UpdateSettings,
};
use t3_adapter::secret::SessionToken;
use t3_adapter::{Subscription, T3Client, T3Error, environment};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn environment_descriptor_needs_no_session() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let descriptor = environment(&lab.endpoint()).await.expect("environment");
        assert!(!descriptor.environment_id.as_str().is_empty());
        assert_eq!(descriptor.orchestration_protocol_version, 2);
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
        assert!(settings.provider_instances.is_empty(), "{settings:?}");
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
        assert_eq!(stored.thread.id, thread);
        let found = stored
            .messages
            .iter()
            .find(|m| m.id == message.message_id)
            .expect("message in projection");
        assert_eq!(found.text, "a deferred hello");
        assert_eq!(found.role, Role::User);
        assert_eq!(found.created_by, Actor::User);
        assert_eq!(found.creation_source, CreationSource::Web);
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
        assert_eq!(first.sequence, second.sequence);
        let replay = client.call(send()).await.expect("replay");
        assert_eq!(replay.sequence, first.sequence);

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
        assert_eq!(upload.size_bytes, bytes.len() as u64);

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
        assert_ne!(
            file.id, upload.id,
            "T3 Code gives the stored file its own id"
        );
        let downloaded = client.download_asset(&file.id).await.expect("download");
        assert_eq!(downloaded, bytes);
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
        assert_eq!(found.created_by, Actor::Agent);
        assert_eq!(found.creation_source, CreationSource::Mcp);
        assert_eq!(found.role, Role::User);
        dispatch(
            &client,
            Command::ThreadStop {
                thread_id: thread.clone(),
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
            "{first:?}"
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
            "{first:?}"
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
                assert_ne!(frame["_tag"], "Defect", "{frame}");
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
            "{answer:?}"
        );
        drop(socket);
        lab.finish().await;
    })
    .await;
}

/// A consumer that stops reading pauses the stream, and nothing is lost when it reads again. It
/// would pass with eager acks too: `a_chunk_is_acked_only_when_the_consumer_takes_it` in
/// `tests/transport.rs` is the test that guards acking on consume.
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
            "{found:?}"
        );

        dispatch(
            &client,
            Command::ThreadStop {
                thread_id: thread.clone(),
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
            "{:?}",
            after_settle.thread
        );
        let settled = search().await.expect("search after settle");
        assert!(
            settled.matches.iter().any(|m| m.thread_id == thread),
            "settled thread not found: {settled:?}"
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
            "archived thread found: {archived:?}"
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
        let forged = SessionToken::new("t3-bots-not-a-session-token");
        let result = within("connect", T3Client::connect(&lab.endpoint(), &forged)).await;
        assert!(
            matches!(result, Err(T3Error::Auth { status: 401 | 403 })),
            "{result:?}"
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
        match refused {
            Err(T3Error::Rejected { tag, cause }) => {
                assert_eq!(tag, "orchestration.dispatchCommand");
                assert!(
                    cause.to_string().contains("orchestration:operate"),
                    "{cause}"
                );
            }
            other => panic!("expected Rejected, got {other:?}"),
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
            config: ProviderInstanceConfig {
                binary_path: Some(lab.dir().join("no-provider/claude")),
                home_path: Some(lab.dir().join("labbot-home")),
            },
        };
        let patch = SettingsPatch {
            provider_instances: Some(BTreeMap::from([(id.clone(), instance.clone())])),
        };
        let written = admin
            .call(UpdateSettings { patch })
            .await
            .expect("server.updateSettings");
        assert_eq!(written.provider_instances.get(&id), Some(&instance));

        let read = admin
            .call(GetSettings {})
            .await
            .expect("server.getSettings");
        assert_eq!(read.provider_instances.get(&id), Some(&instance));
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
        assert_eq!(kept.text, "before the restart");
        let file = kept
            .attachments
            .iter()
            .find(|a| a.name == "kept.txt")
            .expect("file after restart");
        assert_eq!(
            client
                .download_asset(&file.id)
                .await
                .expect("download after restart"),
            bytes
        );

        let replay = client
            .call(DispatchCommand {
                command_id,
                command: Command::MessageDispatch(message.clone()),
            })
            .await
            .expect("replay after restart");
        assert_eq!(replay.sequence, receipt.sequence);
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
        assert_eq!(
            fresh_context_of(&message.message_id),
            Some(json!(true)),
            "{runs}"
        );
        assert!(
            matches!(
                fresh_context_of(&earlier.message_id),
                Some(serde_json::Value::Null | serde_json::Value::Bool(false))
            ),
            "{runs}"
        );
        lab.finish().await;
    })
    .await;
}

/// A call no T3 Code version knows.
#[derive(Serialize)]
struct NoSuchCall {}

impl Rpc for NoSuchCall {
    const TAG: &'static str = "t3bots.noSuchCall";
    type Response = serde_json::Value;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs real T3 Code binaries, run: mise run contract"]
async fn an_unknown_tag_fails_typed_and_the_connection_keeps_working() {
    each_binary(|bin| async move {
        let lab = Lab::start(&bin).await;
        let client = lab.operator().await;
        match client.call(NoSuchCall {}).await {
            Err(T3Error::Rejected { tag, cause }) => {
                assert_eq!(tag, "t3bots.noSuchCall");
                assert!(cause.to_string().contains("t3bots.noSuchCall"), "{cause}");
            }
            other => panic!("expected Rejected, got {other:?}"),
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
        assert!(matches!(call, Err(T3Error::Disconnected)), "{call:?}");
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
            "the stream ended without Disconnected: {item:?}"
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
            "the stand-in ran unseen: {seen:?}"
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
            "T3 Code resolved the stand-in unseen: {seen:?}"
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
            "the scripted provider ran another program unseen: {seen:?}"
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
            .unwrap_or_else(|| panic!("no check saw the scripted instance installed: {checks:?}"));
        assert!(
            check.reported.iter().any(|id| id == "codex"),
            "the guard missed the PATH provider: {check:?}"
        );
        assert!(
            !check.reported.iter().any(|id| id == SCRIPTED_INSTANCE),
            "the guard reported the lab's own scripted instance: {check:?}"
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
            assert_eq!(&read.thread_id, thread);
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
        assert!(none.requests.is_empty(), "{:?}", none.requests);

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

        let [command] = command.as_slice() else {
            panic!("{command:?}")
        };
        assert_eq!(command.kind(), &RequestKind::Command);
        assert_eq!(command.thread_id(), &asked[0]);
        assert!(
            command.created_at().starts_with("20"),
            "{}",
            command.created_at()
        );
        assert!(
            matches!(
                command.response_capability(),
                ResponseCapability::Live { .. }
            ),
            "{:?}",
            command.response_capability()
        );
        let Ask::Approval(approval) = command.ask() else {
            panic!("{command:?}")
        };
        // A prompt is a command line, which can hold a credential: it is never printed.
        assert!(
            approval
                .prompt()
                .is_some_and(|p| p.starts_with("printf lab")),
            "the prompt does not name the lab's command"
        );
        assert_eq!(approval.reason(), Some("The lab asks to run a command."));
        let offered: Vec<_> = approval
            .options()
            .iter()
            .map(|o| o.decision().clone())
            .collect();
        assert_eq!(offered, default_decisions);

        let [file_change] = file_change.as_slice() else {
            panic!("{file_change:?}")
        };
        assert_eq!(file_change.kind(), &RequestKind::FileChange);
        let Ask::Approval(approval) = file_change.ask() else {
            panic!("{file_change:?}")
        };
        assert_eq!(approval.reason(), Some("The lab asks to change a file."));

        let [question] = question.as_slice() else {
            panic!("{question:?}")
        };
        assert_eq!(question.kind(), &RequestKind::UserInput);
        let Ask::Questions(questions) = question.ask() else {
            panic!("{question:?}")
        };
        let [color] = questions.as_slice() else {
            panic!("{questions:?}")
        };
        assert_eq!(color.id(), &QuestionId::new("color"));
        assert_eq!(color.question(), "Which color does the lab paint?");
        let answers: Vec<&str> = color.options().iter().map(QuestionOption::answer).collect();
        assert_eq!(answers, ["Red", "Blue"]);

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
        let [request] = wait_for_pending(&client, &command)
            .await
            .try_into()
            .expect("one");
        let respond = request
            .decide(ApprovalDecision::Decline)
            .expect("decline is offered");
        answering.call(respond).await.expect("decline");
        assert_eq!(
            answers_received(&lab, 1).await,
            [json!({ "decision": "decline" })]
        );
        assert_nothing_pending(&client, &command).await;

        let question = scripted_thread_in(&client, &project).await;
        start_run(&client, &question, "please lab-ask:question").await;
        let [request] = wait_for_pending(&client, &question)
            .await
            .try_into()
            .expect("one");
        let respond = request
            .answer(BTreeMap::from([(
                QuestionId::new("color"),
                Answer::Choice("Blue".into()),
            )]))
            .expect("Blue is offered");
        answering.call(respond).await.expect("answer");
        assert_eq!(
            answers_received(&lab, 2).await[1],
            json!({ "answers": { "color": { "answers": ["Blue"] } } })
        );
        assert_nothing_pending(&client, &question).await;

        // A Codex question says nothing of the owner's own words, which T3 Code then takes.
        let own_words = scripted_thread_in(&client, &project).await;
        start_run(&client, &own_words, "please lab-ask:question").await;
        let [request] = wait_for_pending(&client, &own_words)
            .await
            .try_into()
            .expect("one");
        let Ask::Questions(questions) = request.ask() else {
            panic!("{request:?}")
        };
        assert!(questions[0].allow_custom_answer());
        let respond = request
            .answer(BTreeMap::from([(
                QuestionId::new("color"),
                Answer::Text("Green".into()),
            )]))
            .expect("own words are taken");
        answering.call(respond).await.expect("answer in own words");
        assert_eq!(
            answers_received(&lab, 3).await[2],
            json!({ "answers": { "color": { "answers": ["Green"] } } })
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
    assert!(left.requests.is_empty(), "{:?}", left.requests);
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
        let [request] = wait_for_pending(&client, &command)
            .await
            .try_into()
            .expect("one");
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
        assert_eq!(
            answers_received(&lab, 1).await,
            [json!({ "decision": "acceptForSession" })]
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
            let changes = watch
                .apply(&item)
                .expect("an item about the watched thread");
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
        assert_eq!(request.kind(), &RequestKind::Command);
        assert_eq!(request.thread_id(), &thread);
        assert_eq!(watch.pending(), std::slice::from_ref(&request));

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
        assert_eq!(
            late_watch.apply(&first),
            Ok(vec![RequestChange::Raised(request.clone())])
        );
        // The same snapshot again raises nothing: the request did not change.
        assert_eq!(watch.apply(&first), Ok(vec![]));
        assert_eq!(watch.pending(), std::slice::from_ref(&request));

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
        assert_eq!(
            watch.apply(&other_first),
            Err(RequestWatchError::OtherThread {
                watched: thread.clone(),
                sent: other.clone(),
            })
        );
        assert_eq!(watch.pending(), std::slice::from_ref(&request));
        drop(other_stream);

        answering
            .call(request.decide(ApprovalDecision::Decline).expect("offered"))
            .await
            .expect("decline");
        let ended = watch_until(&mut stream, &mut watch, "the request to go away", |c| {
            matches!(c, RequestChange::Ended { .. })
        })
        .await;
        assert_eq!(
            ended,
            RequestChange::Ended {
                id: request.id().clone(),
                status: Some(RequestStatus::Resolved),
            }
        );
        assert_eq!(watch.pending(), []);
        drop(late_stream);
        drop(stream);
        lab.finish().await;
    })
    .await;
}

/// What T3 Code refused, read as a [`RequestRefusal`].
async fn refused<R: Rpc>(client: &T3Client, call: R) -> RequestRefusal
where
    R::Response: std::fmt::Debug,
{
    let error = client.call(call).await.expect_err("T3 Code refuses it");
    RequestRefusal::read(&error).unwrap_or_else(|| panic!("an unread refusal: {error:?}"))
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
        let [request] = wait_for_pending(&client, &command)
            .await
            .try_into()
            .expect("one");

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
        let [asked] = wait_for_pending(&client, &question)
            .await
            .try_into()
            .expect("one");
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
