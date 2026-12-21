//! Fixtures for what the first screens show: the state read, history pages, streamed messages,
//! unread counts, bots and their activity, requests and their answers, and refused commands.

use super::{Case, Fixture, command, event, list, raw, text};
use client_contract::*;
use serde_json::json;

const MAX: u32 = u32::MAX;

pub fn all() -> Vec<Fixture> {
    use Case::*;
    let mut fixtures = vec![
        event(
            "evt_state_read",
            &[Null, Map, IntegerBounds, NestedUnion, Enum],
            100,
            Event::StateRead(StateRead {
                space: SpaceProfile { name: text("Lume") },
                owner: owner(),
                bots: list(bots()),
                channels: list(vec![
                    channel(
                        "ch_bento",
                        None,
                        "bot_bento",
                        0,
                        Some(preview("m_1", bot_author("bot_bento"))),
                    ),
                    channel(
                        "ch_pipa",
                        None,
                        "bot_pipa",
                        MAX,
                        Some(preview("m_2", person())),
                    ),
                    channel("ch_deps", Some("deps"), "bot_musgo", 1, None),
                ]),
                requests: list(vec![
                    run_command(),
                    request(
                        "req_read",
                        "bot_musgo",
                        read_files(),
                        &[RequestAnswer::ApproveOnce, RequestAnswer::Deny],
                    ),
                    request(
                        "req_change",
                        "bot_musgo",
                        change_files(0, 0),
                        all_approvals(),
                    ),
                    request(
                        "req_permission",
                        "bot_vega",
                        RequestDetail::AppPermission(AppPermission {
                            app: Some(text("Monitor")),
                            action: text("Read the state of the services"),
                        }),
                        &[RequestAnswer::ApproveOnce, RequestAnswer::Deny],
                    ),
                    request(
                        "req_access",
                        "bot_vega",
                        RequestDetail::AppAccess(AppAccess {
                            app: None,
                            action: text("Read the availability alerts"),
                        }),
                        &[RequestAnswer::ApproveOnce, RequestAnswer::CancelTask],
                    ),
                    request(
                        "req_question",
                        "bot_coral",
                        questions(),
                        &[RequestAnswer::Reply, RequestAnswer::Dismiss],
                    ),
                ]),
                away: Some(AwayNotice {
                    since: Timestamp("2026-12-20T23:10:00Z".into()),
                    counts: list(vec![
                        AwayCount {
                            kind: AwayKind::Messages,
                            count: 5,
                        },
                        AwayCount {
                            kind: AwayKind::Requests,
                            count: 0,
                        },
                        AwayCount {
                            kind: AwayKind::TasksFinished,
                            count: MAX,
                        },
                        AwayCount {
                            kind: AwayKind::Failures,
                            count: 1,
                        },
                    ]),
                }),
            }),
        ),
        event(
            "evt_state_read_new_space",
            &[Null],
            1,
            Event::StateRead(StateRead {
                space: SpaceProfile { name: text("") },
                owner: owner(),
                bots: list(vec![]),
                channels: list(vec![]),
                requests: list(vec![]),
                away: None,
            }),
        ),
        event(
            "evt_messages_read",
            &[Absent, NestedUnion, Enum],
            101,
            Event::MessagesRead(MessagesRead {
                command_id: CommandId("cmd_read_1".into()),
                channel_id: ChannelId("ch_bento".into()),
                messages: list(vec![
                    message(
                        "m_0",
                        person(),
                        "Can you fix the HEIC test?",
                        MessageState::Complete,
                        Some("cmd_post_1"),
                    ),
                    message(
                        "m_1",
                        bot_author("bot_bento"),
                        "The test failed on Linux",
                        MessageState::Failed,
                        None,
                    ),
                    message(
                        "m_2",
                        bot_author("bot_bento"),
                        "Running",
                        MessageState::Writing,
                        None,
                    ),
                ]),
                has_older: true,
            }),
        ),
        event(
            "evt_messages_read_first_page",
            &[],
            102,
            Event::MessagesRead(MessagesRead {
                command_id: CommandId("cmd_read_2".into()),
                channel_id: ChannelId("ch_deps".into()),
                messages: list(vec![]),
                has_older: false,
            }),
        ),
        event(
            "evt_message_created_by_bot",
            &[Enum],
            103,
            Event::MessageCreated(MessageCreated {
                message: message(
                    "m_3",
                    bot_author("bot_bento"),
                    "",
                    MessageState::Writing,
                    None,
                ),
            }),
        ),
        event(
            "evt_message_created_by_owner",
            &[Enum],
            104,
            Event::MessageCreated(MessageCreated {
                message: message(
                    "m_4",
                    person(),
                    "thanks",
                    MessageState::Complete,
                    Some("cmd_post_2"),
                ),
            }),
        ),
        event(
            "evt_unknown_message_state",
            &[UnknownEnumValue],
            105,
            Event::MessageCreated(MessageCreated {
                message: message(
                    "m_5",
                    bot_author("bot_bento"),
                    "draft",
                    MessageState::Unknown(text("x-unknown-message-state")),
                    None,
                ),
            }),
        ),
        event(
            "evt_message_finished",
            &[],
            106,
            Event::MessageFinished(MessageFinished {
                message_id: MessageId("m_3".into()),
                channel_id: ChannelId("ch_bento".into()),
            }),
        ),
        event(
            "evt_message_failed",
            &[],
            107,
            Event::MessageFailed(MessageFailed {
                message_id: MessageId("m_3".into()),
                channel_id: ChannelId("ch_bento".into()),
            }),
        ),
        event(
            "evt_unread_changed",
            &[IntegerBounds],
            108,
            unread("ch_bento", 0, Some("m_4")),
        ),
        event(
            "evt_unread_changed_nothing_read",
            &[Null, IntegerBounds],
            109,
            unread("ch_pipa", MAX, None),
        ),
        event(
            "evt_bot_changed",
            &[LengthBounds, Enum],
            110,
            Event::BotChanged(BotChanged {
                // 40 astral characters: 40 code points, 80 UTF-16 units, 160 UTF-8 bytes.
                bot: Bot {
                    name: text(&"😀".repeat(40)),
                    ..bots()[0].clone()
                },
            }),
        ),
        event(
            "evt_unknown_bot_look",
            &[UnknownEnumValue],
            111,
            Event::BotChanged(BotChanged {
                bot: Bot {
                    look: Look {
                        shape: Shape::Unknown(text("x-unknown-shape")),
                        color: BotColor::Unknown(text("x-unknown-color")),
                        eyes: Eyes::Unknown(text("x-unknown-eyes")),
                        mouth: Mouth::Unknown(text("x-unknown-mouth")),
                        cheek: Cheek::Unknown(text("x-unknown-cheek")),
                        temperament: Temperament::Unknown(text("x-unknown-temperament")),
                    },
                    ..bots()[0].clone()
                },
            }),
        ),
        event(
            "evt_bot_activity_changed",
            &[Enum],
            112,
            activity("bot_bento", BotActivity::RateLimited),
        ),
        event(
            "evt_unknown_bot_activity",
            &[UnknownEnumValue],
            113,
            activity(
                "bot_bento",
                BotActivity::Unknown(text("x-unknown-activity")),
            ),
        ),
        event(
            "evt_bot_request_opened",
            &[LengthBounds, NestedUnion, Enum],
            114,
            Event::BotRequestOpened(BotRequestOpened {
                request: run_command(),
            }),
        ),
        event(
            "evt_bot_request_opened_change_bounds",
            &[IntegerBounds],
            115,
            Event::BotRequestOpened(BotRequestOpened {
                request: request(
                    "req_change_2",
                    "bot_musgo",
                    change_files(MAX, MAX),
                    all_approvals(),
                ),
            }),
        ),
        event(
            "evt_unknown_request_kind",
            &[UnknownUnionMember, UnknownEnumValue],
            116,
            Event::BotRequestOpened(BotRequestOpened {
                request: request(
                    "req_unknown",
                    "bot_vega",
                    RequestDetail::Unknown(raw(json!({
                        "kind": "x-unknown-request-kind", "url": "https://example.com", "scopes": ["a"]
                    }))),
                    &[
                        RequestAnswer::ApproveOnce,
                        RequestAnswer::Unknown(text("x-unknown-answer")),
                    ],
                ),
            }),
        ),
        event(
            "evt_unknown_resolution",
            &[UnknownUnionMember],
            117,
            resolved(Resolution::Unknown(raw(
                json!({ "by": "x-unknown-resolver", "rule": "r_1" }),
            ))),
        ),
        event(
            "evt_unknown_rejection",
            &[UnknownEnumValue],
            118,
            rejected(CommandRejection::Unknown(text("x-unknown-rejection"))),
        ),
        command(
            "cmd_read_messages_newest",
            &[Absent],
            Command::ReadMessages(ReadMessages {
                channel_id: ChannelId("ch_bento".into()),
                before: None,
            }),
        ),
        command(
            "cmd_read_messages_older",
            &[],
            Command::ReadMessages(ReadMessages {
                channel_id: ChannelId("ch_bento".into()),
                before: Some(MessageId("m_0".into())),
            }),
        ),
        command(
            "cmd_mark_read",
            &[],
            Command::MarkRead(MarkRead {
                channel_id: ChannelId("ch_bento".into()),
                up_to: MessageId("m_4".into()),
            }),
        ),
        command(
            "cmd_unknown_reply",
            &[UnknownUnionMember],
            answer(RequestReply::Unknown(raw(
                json!({ "answer": "x-unknown-reply", "minutes": 30 }),
            ))),
        ),
        command_with_unknown_fields(),
    ];
    let replies = [
        ("approve_once", RequestReply::ApproveOnce),
        ("approve_for_session", RequestReply::ApproveForSession),
        ("deny", RequestReply::Deny),
        (
            "deny_with_note",
            RequestReply::DenyWithNote(DenialNote {
                note: text("Not before the release, please"),
            }),
        ),
        ("cancel_task", RequestReply::CancelTask),
        ("reply", RequestReply::Reply(replies())),
        ("dismiss", RequestReply::Dismiss),
    ];
    fixtures.extend(replies.into_iter().map(|(name, reply)| {
        let name = format!("cmd_answer_bot_request_{name}").leak();
        command(name, &[NestedUnion], answer(reply))
    }));
    let resolutions = [
        (
            "client",
            Resolution::Client(ClientAnswer {
                command_id: CommandId("cmd_answer_1".into()),
                answer: RequestAnswer::DenyWithNote,
            }),
        ),
        (
            "engine",
            Resolution::Engine(EngineAnswer {
                answer: RequestAnswer::ApproveForSession,
            }),
        ),
        ("expired", Resolution::Expired),
        ("withdrawn", Resolution::Withdrawn),
    ];
    fixtures.extend(
        resolutions
            .into_iter()
            .zip(120..)
            .map(|((name, resolution), seq)| {
                let name = format!("evt_bot_request_resolved_{name}").leak();
                event(name, &[NestedUnion, Enum], seq, resolved(resolution))
            }),
    );
    let rejections = [
        ("unknown_command", CommandRejection::UnknownCommand),
        ("not_found", CommandRejection::NotFound),
        ("not_offered", CommandRejection::NotOffered),
        ("invalid", CommandRejection::Invalid),
        ("busy", CommandRejection::Busy),
    ];
    fixtures.extend(
        rejections
            .into_iter()
            .zip(130..)
            .map(|((name, reason), seq)| {
                let name = format!("evt_command_rejected_{name}").leak();
                event(name, &[Enum], seq, rejected(reason))
            }),
    );
    fixtures
}

/// A newer client added a field to a known command and to its reply. The service ignores both.
fn command_with_unknown_fields() -> Fixture {
    let mut fixture = command(
        "cmd_unknown_fields",
        &[Case::UnknownField],
        answer(RequestReply::ApproveOnce),
    );
    fixture.json["command"]["x-unknown-command-field"] = json!(true);
    fixture.json["command"]["reply"]["x-unknown-reply-field"] = json!({ "minutes": 30 });
    fixture
}

/// One bot per activity, and every part of a look in some bot.
pub fn bots() -> Vec<Bot> {
    use BotActivity::*;
    use BotColor::*;
    use Cheek::*;
    use Eyes::*;
    use Temperament::*;
    [
        (
            "bot_iris",
            "Íris",
            Shape::Sprout,
            Iris,
            Sparkle,
            Mouth::Smile,
            Dashes,
            Calm,
            Idle,
        ),
        (
            "bot_bento",
            "Bento",
            Shape::Cat,
            Peach,
            Sparkle,
            Mouth::Double,
            Freckles,
            Calm,
            Working,
        ),
        (
            "bot_coral",
            "Coral",
            Shape::Wave,
            Mint,
            Moon,
            Mouth::Dot,
            Spot,
            Shy,
            Asking,
        ),
        (
            "bot_pipa",
            "Pipa",
            Shape::Flame,
            Sky,
            Star,
            Mouth::Smile,
            Heart,
            Lively,
            Error,
        ),
        (
            "bot_musgo",
            "Musgo",
            Shape::Clover,
            Leaf,
            Seed,
            Mouth::None,
            Plain,
            Curious,
            Paused,
        ),
        (
            "bot_vega",
            "Vega",
            Shape::Bolt,
            Sun,
            Moon,
            Mouth::Smile,
            Freckles,
            Lively,
            AwaitingApproval,
        ),
        (
            "bot_tome",
            "Tomé",
            Shape::Curl,
            Pitanga,
            Sparkle,
            Mouth::Dot,
            Dashes,
            Shy,
            Done,
        ),
        (
            "bot_lola",
            "Lola",
            Shape::Sprout,
            Sand,
            Star,
            Mouth::Double,
            Heart,
            Curious,
            Thinking,
        ),
        (
            "bot_nilo",
            "Nilo",
            Shape::Cat,
            Grape,
            Seed,
            Mouth::Smile,
            Spot,
            Calm,
            Writing,
        ),
        (
            "bot_trevo",
            "Trevo",
            Shape::Clover,
            Ice,
            Moon,
            Mouth::None,
            Plain,
            Lively,
            RateLimited,
        ),
    ]
    .into_iter()
    .enumerate()
    .map(
        |(i, (id, name, shape, color, eyes, mouth, cheek, temperament, activity))| Bot {
            bot_id: BotId(id.into()),
            name: text(name),
            role: text("Keeps the release green"),
            look: Look {
                shape,
                color,
                eyes,
                mouth,
                cheek,
                temperament,
            },
            pinned: i < 3,
            activity,
        },
    )
    .collect()
}

fn owner() -> PersonId {
    PersonId("p_owner".into())
}

fn person() -> Author {
    Author::Person(PersonAuthor { person_id: owner() })
}

fn bot_author(id: &str) -> Author {
    Author::Bot(BotAuthor {
        bot_id: BotId(id.into()),
    })
}

fn at(minute: u32) -> Timestamp {
    Timestamp(format!("2026-12-21T07:{minute:02}:00Z"))
}

fn channel(
    id: &str,
    name: Option<&str>,
    bot: &str,
    unread: u32,
    last: Option<MessagePreview>,
) -> Channel {
    Channel {
        channel_id: ChannelId(id.into()),
        name: name.map(text),
        bot_ids: list(vec![BotId(bot.into())]),
        unread,
        read_up_to: last.as_ref().map(|l| l.message_id.clone()),
        last_message: last,
    }
}

fn preview(id: &str, author: Author) -> MessagePreview {
    MessagePreview {
        message_id: MessageId(id.into()),
        author,
        sent_at: at(44),
        text: text("The HEIC test failed on Linux with a 64-bit ARM processor."),
    }
}

pub fn message(
    id: &str,
    author: Author,
    body: &str,
    state: MessageState,
    command: Option<&str>,
) -> Message {
    Message {
        message_id: MessageId(id.into()),
        channel_id: ChannelId("ch_bento".into()),
        author,
        sent_at: at(2),
        text: text(body),
        attachments: list(vec![]),
        reply_to: None,
        edited_at: None,
        reactions: TextMap::default(),
        command_id: command.map(|c| CommandId(c.into())),
        state,
    }
}

fn all_approvals() -> &'static [RequestAnswer] {
    &[
        RequestAnswer::ApproveOnce,
        RequestAnswer::ApproveForSession,
        RequestAnswer::Deny,
        RequestAnswer::DenyWithNote,
        RequestAnswer::CancelTask,
    ]
}

pub fn request(
    id: &str,
    bot: &str,
    detail: RequestDetail,
    answers: &[RequestAnswer],
) -> BotRequest {
    BotRequest {
        request_id: BotRequestId(id.into()),
        bot_id: BotId(bot.into()),
        channel_id: ChannelId("ch_bento".into()),
        opened_at: at(44),
        machine: text("torre"),
        title: text("May I run this command?"),
        summary: text("May I push the HEIC fix?"),
        reason: None,
        detail,
        answers: list(answers.to_vec()),
    }
}

/// The request card A of the approved boards, with a destination of the most parts.
pub fn run_command() -> BotRequest {
    BotRequest {
        reason: Some(text(
            "Bento needs to push the HEIC fix to open the 2.4 pull request.",
        )),
        ..request(
            "req_run",
            "bot_bento",
            RequestDetail::RunCommand(RunCommand {
                command: text("git push origin fix/heic-tile-stack"),
                directory: Some(text("lume/lume")),
                destination: list(
                    ["torre", "lume/lume", "origin", "a", "b", "c", "d", "e"]
                        .map(text)
                        .to_vec(),
                ),
            }),
            all_approvals(),
        )
    }
}

fn read_files() -> RequestDetail {
    RequestDetail::ReadFiles(ReadFiles {
        paths: list(vec![text("lume/Cargo.toml")]),
    })
}

fn change_files(added: u32, removed: u32) -> RequestDetail {
    RequestDetail::ChangeFiles(ChangeFiles {
        files: list(vec![
            FileChange {
                path: text("Cargo.toml"),
                added,
                removed,
            },
            FileChange {
                path: text("Cargo.lock"),
                added: 41,
                removed: 38,
            },
        ]),
    })
}

fn questions() -> RequestDetail {
    RequestDetail::Questions(Questions {
        questions: list(vec![
            Question {
                header: text("Labels"),
                prompt: text("Which labels do I use for the 3 issues?"),
                options: list(vec![
                    QuestionOption {
                        label: text("Bug"),
                        description: text(""),
                    },
                    QuestionOption {
                        label: text("Enhancement"),
                        description: text(""),
                    },
                    QuestionOption {
                        label: text("Needs info"),
                        description: text("Ask the reporter first"),
                    },
                ]),
                multiple: true,
                own_words: true,
                required: true,
            },
            Question {
                header: text("Owner"),
                prompt: text("Who reviews them?"),
                options: list(vec![]),
                multiple: false,
                own_words: true,
                required: false,
            },
        ]),
    })
}

fn replies() -> Replies {
    Replies {
        replies: list(vec![
            QuestionReply {
                chosen: list(vec![text("Bug"), text("Needs info")]),
                own_words: None,
            },
            QuestionReply {
                chosen: list(vec![]),
                own_words: Some(text("Ana")),
            },
        ]),
    }
}

fn answer(reply: RequestReply) -> Command {
    Command::AnswerBotRequest(AnswerBotRequest {
        request_id: BotRequestId("req_run".into()),
        reply,
    })
}

pub fn unread(channel: &str, unread: u32, up_to: Option<&str>) -> Event {
    Event::UnreadChanged(UnreadChanged {
        channel_id: ChannelId(channel.into()),
        unread,
        read_up_to: up_to.map(|m| MessageId(m.into())),
    })
}

pub fn activity(bot: &str, activity: BotActivity) -> Event {
    Event::BotActivityChanged(BotActivityChanged {
        bot_id: BotId(bot.into()),
        activity,
    })
}

pub fn resolved(resolution: Resolution) -> Event {
    Event::BotRequestResolved(BotRequestResolved {
        request_id: BotRequestId("req_run".into()),
        channel_id: ChannelId("ch_bento".into()),
        resolution,
    })
}

fn rejected(reason: CommandRejection) -> Event {
    Event::CommandRejected(CommandRejected {
        command_id: CommandId("cmd_answer_1".into()),
        reason,
    })
}
