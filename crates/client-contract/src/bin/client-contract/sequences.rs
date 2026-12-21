//! Recorded runs of a client against the stream, with the state the client must end in.
//! `write` records each under `sequences/<name>.json`, and TypeScript and Dart replay them
//! (`packages/client-contract-ts/check/replay.ts`, `packages/client-contract-dart/tool/replay.dart`).
//!
//! A run is a list of steps: `connect`, `disconnect`, `send` (a command envelope) and `receive`
//! (an event envelope). The expected state is written out by hand, not computed, so the two
//! replays are checked against what the contract's rules say, not against each other.
//!
//! The replayed state holds what the rules decide: the last `seq` applied, how many events were
//! ignored as already applied, each bot's activity, each channel's unread count, read marker,
//! newest message, and the history page the client holds (or null), and the open requests.

use crate::fixtures::{list, text};
use client_contract::*;
use serde_json::{Value, json};

pub struct Sequence {
    pub name: &'static str,
    pub json: Value,
}

pub fn all() -> Vec<Sequence> {
    vec![reconnect_mid_stream()]
}

/// Connect, read the state, follow; lose the connection while a bot writes a message; connect
/// again, read the state again, follow. The message streams across the cut, a late copy of an
/// event from before the cut arrives after the new state read, and a delta arrives between the
/// state read and the history page.
fn reconnect_mid_stream() -> Sequence {
    let bento = || BotId("bot_bento".into());
    let ch = || ChannelId("ch_bento".into());
    let owner = Author::Person(PersonAuthor {
        person_id: PersonId("p_owner".into()),
    });
    let bot = Author::Bot(BotAuthor { bot_id: bento() });
    let asked = Message {
        command_id: Some(CommandId("cmd_post_1".into())),
        ..message(
            "m_1",
            owner,
            "Can you fix the HEIC test?",
            MessageState::Complete,
        )
    };
    let writing = |body: &str| message("m_2", bot.clone(), body, MessageState::Writing);
    let state = |seq: u64, unread: u32, last: &Message, activity: BotActivity, requests| {
        receive(
            seq,
            Event::StateRead(StateRead {
                space: SpaceProfile { name: text("Lume") },
                owner: PersonId("p_owner".into()),
                bots: list(vec![Bot {
                    bot_id: bento(),
                    name: text("Bento"),
                    role: text("Keeps the release green"),
                    look: Look {
                        shape: Shape::Cat,
                        color: BotColor::Peach,
                        eyes: Eyes::Sparkle,
                        mouth: Mouth::Double,
                        cheek: Cheek::Freckles,
                        temperament: Temperament::Calm,
                    },
                    pinned: false,
                    activity,
                }]),
                channels: list(vec![Channel {
                    channel_id: ch(),
                    name: None,
                    bot_ids: list(vec![bento()]),
                    unread,
                    read_up_to: Some(MessageId("m_1".into())),
                    last_message: Some(MessagePreview {
                        message_id: last.message_id.clone(),
                        author: last.author.clone(),
                        sent_at: last.sent_at.clone(),
                        text: text(last.text.as_str()),
                    }),
                }]),
                requests: list(requests),
                away: None,
            }),
        )
    };
    let read = |command: &str| {
        send(
            command,
            Command::ReadMessages(ReadMessages {
                channel_id: ch(),
                before: None,
            }),
        )
    };
    let page = |seq: u64, command: &str, messages: Vec<Message>| {
        receive(
            seq,
            Event::MessagesRead(MessagesRead {
                command_id: CommandId(command.into()),
                channel_id: ch(),
                messages: list(messages),
                has_older: false,
            }),
        )
    };
    let delta = |seq: u64, piece: &str| {
        receive(
            seq,
            Event::MessageDelta(MessageDelta {
                message_id: MessageId("m_2".into()),
                delta: text(piece),
            }),
        )
    };
    let activity = |seq: u64, activity: BotActivity| {
        receive(
            seq,
            Event::BotActivityChanged(BotActivityChanged {
                bot_id: bento(),
                activity,
            }),
        )
    };
    let request = BotRequest {
        request_id: BotRequestId("req_run".into()),
        bot_id: bento(),
        channel_id: ch(),
        opened_at: Timestamp("2026-12-21T07:44:00Z".into()),
        machine: text("torre"),
        title: text("May I run this command?"),
        summary: text("May I push the HEIC fix?"),
        reason: None,
        detail: RequestDetail::RunCommand(RunCommand {
            command: text("git push origin fix/heic-tile-stack"),
            directory: None,
            destination: list(vec![]),
        }),
        answers: list(vec![RequestAnswer::ApproveOnce, RequestAnswer::Deny]),
    };

    let steps = vec![
        step("connect"),
        state(100, 0, &asked, BotActivity::Working, vec![]),
        read("cmd_read_1"),
        page(101, "cmd_read_1", vec![asked.clone()]),
        receive(
            102,
            Event::MessageCreated(MessageCreated {
                message: writing("Running"),
            }),
        ),
        activity(103, BotActivity::Writing),
        delta(104, " the tests"),
        // The service goes on without this client: 105 appends " on ARM", 106 opens req_run,
        // and 107 counts the message as unread.
        step("disconnect"),
        step("connect"),
        state(
            107,
            1,
            &writing("Running the tests on ARM"),
            BotActivity::AwaitingApproval,
            vec![request.clone()],
        ),
        // A copy of 105 that the old connection delivered late. Already in the state: ignored.
        delta(105, " on ARM"),
        read("cmd_read_2"),
        // The page is not here yet, so the client holds no m_2 to append to: the page will hold it.
        delta(108, " 64-bit"),
        page(
            109,
            "cmd_read_2",
            vec![asked, writing("Running the tests on ARM 64-bit")],
        ),
        delta(110, " processors."),
        receive(
            111,
            Event::MessageFinished(MessageFinished {
                message_id: MessageId("m_2".into()),
                channel_id: ch(),
            }),
        ),
        // Another client answered the request.
        receive(
            112,
            Event::BotRequestResolved(BotRequestResolved {
                request_id: request.request_id.clone(),
                channel_id: ch(),
                resolution: Resolution::Client(ClientAnswer {
                    command_id: CommandId("cmd_on_the_phone".into()),
                    answer: RequestAnswer::ApproveOnce,
                }),
            }),
        ),
        send(
            "cmd_mark_1",
            Command::MarkRead(MarkRead {
                channel_id: ch(),
                up_to: MessageId("m_2".into()),
            }),
        ),
        receive(
            113,
            Event::UnreadChanged(UnreadChanged {
                channel_id: ch(),
                unread: 0,
                read_up_to: Some(MessageId("m_2".into())),
            }),
        ),
        activity(114, BotActivity::Idle),
    ];
    let expected = json!({
        "position": "114",
        "ignored": 1,
        "bots": { "bot_bento": "idle" },
        "channels": {
            "ch_bento": {
                "unread": 0,
                "readUpTo": "m_2",
                "lastMessageId": "m_2",
                "page": [
                    { "messageId": "m_1", "text": "Can you fix the HEIC test?", "state": "complete" },
                    { "messageId": "m_2", "text": "Running the tests on ARM 64-bit processors.", "state": "complete" },
                ],
            },
        },
        "requests": [],
    });
    Sequence {
        name: "reconnect_mid_stream",
        json: json!({
            "contractVersion": CONTRACT_VERSION,
            "about": "Connect, read the state, follow; lose the connection while a bot writes; connect again, read again, follow. No hole and no repeat.",
            "steps": steps,
            "expected": expected,
        }),
    }
}

fn message(id: &str, author: Author, body: &str, state: MessageState) -> Message {
    Message {
        message_id: MessageId(id.into()),
        channel_id: ChannelId("ch_bento".into()),
        author,
        sent_at: Timestamp("2026-12-21T07:40:00Z".into()),
        text: text(body),
        attachments: list(vec![]),
        reply_to: None,
        edited_at: None,
        reactions: TextMap::default(),
        command_id: None,
        state,
    }
}

fn step(kind: &str) -> Value {
    json!({ "step": kind })
}

fn send(id: &str, command: Command) -> Value {
    let envelope = CommandEnvelope {
        command_id: CommandId(id.into()),
        command,
    };
    json!({ "step": "send", "envelope": envelope })
}

fn receive(seq: u64, event: Event) -> Value {
    let envelope = EventEnvelope {
        seq: Uint64(seq),
        at: Timestamp("2026-12-21T07:45:00Z".into()),
        event,
    };
    json!({ "step": "receive", "envelope": envelope })
}
