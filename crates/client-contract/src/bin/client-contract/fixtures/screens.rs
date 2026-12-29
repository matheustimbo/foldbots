//! Fixtures for what the first screens show: the hello, the state read, history pages, streamed
//! messages, previews, unread counts, bots and their activity, requests and their answers, and
//! the reply to every command.

use super::{Case, Fixture, command, event, list, raw, reply, text};
use client_contract::*;
use serde_json::json;

const MAX: u32 = u32::MAX;

pub fn all() -> Vec<Fixture> {
    use Case::*;
    let mut fixtures = vec![
        command(
            "cmd_hello",
            &[IntegerBounds],
            Command::Hello(Hello {
                contract_version: CONTRACT_VERSION,
            }),
        ),
        command(
            "cmd_hello_bounds",
            &[IntegerBounds],
            Command::Hello(Hello {
                contract_version: 0,
            }),
        ),
        command(
            "cmd_hello_newest",
            &[IntegerBounds],
            Command::Hello(Hello {
                contract_version: MAX,
            }),
        ),
        reply(
            "rpl_welcome",
            &[IntegerBounds],
            "cmd_hello",
            Reply::Welcome(Welcome {
                contract_version: MAX,
                oldest_contract_version: 0,
                client_id: client(),
            }),
        ),
        reply(
            "rpl_welcome_bounds",
            &[IntegerBounds],
            "cmd_hello",
            Reply::Welcome(Welcome {
                contract_version: 0,
                oldest_contract_version: MAX,
                client_id: client(),
            }),
        ),
        command("cmd_read_state", &[], Command::ReadState),
        reply(
            "rpl_state_read",
            &[Null, IntegerBounds, NestedUnion, Enum],
            "cmd_read_state",
            Reply::StateRead(StateRead {
                position: Uint64(100),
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
                requests: list(
                    [
                        run_command(),
                        read_files(),
                        change_files("req_change", 0, 0),
                        permission(),
                        access(),
                        questions(),
                    ]
                    .iter()
                    .map(summary)
                    .collect(),
                ),
                away: Some(AwayNotice {
                    since: since(),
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
                    dismissed: false,
                }),
                space_full: Some(true),
                devices: None,
                open_link_id: None,
                spaces: None,
                removed_bots: None,
                older_removed_bots: None,
                removed_bot_notices: None,
                older_removed_bot_notices: None,
                had_bots: None,
                computer: None,
                abilities: None,
                update: None,
            }),
        ),
        reply(
            "rpl_state_read_new_space",
            &[Null],
            "cmd_read_state",
            Reply::StateRead(StateRead {
                position: Uint64(0),
                space: SpaceProfile { name: text("") },
                owner: owner(),
                bots: list(vec![]),
                channels: list(vec![]),
                requests: list(vec![]),
                away: None,
                space_full: Some(false),
                devices: None,
                open_link_id: None,
                spaces: None,
                removed_bots: None,
                older_removed_bots: None,
                removed_bot_notices: None,
                older_removed_bot_notices: None,
                had_bots: None,
                computer: None,
                abilities: None,
                update: None,
            }),
        ),
        reply(
            "rpl_state_read_away_dismissed",
            &[Absent],
            "cmd_read_state",
            Reply::StateRead(StateRead {
                position: Uint64(u64::MAX),
                space: SpaceProfile { name: text("Lume") },
                owner: owner(),
                bots: list(vec![]),
                channels: list(vec![]),
                requests: list(vec![]),
                away: Some(AwayNotice {
                    since: since(),
                    counts: list(vec![]),
                    dismissed: true,
                }),
                // As a service of version 2 sends it. Version 3 sends the first of the three.
                space_full: None,
                devices: None,
                open_link_id: None,
                spaces: None,
                removed_bots: None,
                older_removed_bots: None,
                removed_bot_notices: None,
                older_removed_bot_notices: None,
                had_bots: None,
                computer: None,
                abilities: None,
                update: None,
            }),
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
        reply(
            "rpl_messages_read",
            &[Absent, NestedUnion, Enum],
            "cmd_read_messages_newest",
            Reply::MessagesRead(MessagesRead {
                position: Uint64(101),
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
                removed_bots: None,
            }),
        ),
        reply(
            "rpl_messages_read_first_page",
            &[],
            "cmd_read_messages_older",
            Reply::MessagesRead(MessagesRead {
                position: Uint64(102),
                channel_id: ChannelId("ch_deps".into()),
                messages: list(vec![]),
                has_older: false,
                removed_bots: None,
            }),
        ),
        command(
            "cmd_read_request",
            &[],
            Command::ReadRequest(ReadRequest {
                request_id: BotRequestId("req_run".into()),
            }),
        ),
        request_read(
            "rpl_request_read_run_command",
            &[LengthBounds, NestedUnion, Enum],
            run_command(),
        ),
        request_read(
            "rpl_request_read_command_at_its_bounds",
            &[LengthBounds],
            command_at_its_bounds(),
        ),
        request_read(
            "rpl_request_read_paths_at_their_bounds",
            &[LengthBounds],
            paths_at_their_bounds(),
        ),
        request_read("rpl_request_read_files", &[NestedUnion, Enum], read_files()),
        request_read(
            "rpl_request_read_change_files",
            &[NestedUnion, Enum],
            change_files("req_change", 0, 0),
        ),
        request_read(
            "rpl_request_read_change_bounds",
            &[IntegerBounds],
            change_files("req_change_2", MAX, MAX),
        ),
        request_read(
            "rpl_request_read_permission",
            &[NestedUnion, Null],
            permission(),
        ),
        request_read("rpl_request_read_access", &[NestedUnion, Null], access()),
        request_read(
            "rpl_request_read_questions",
            &[NestedUnion, Enum],
            questions(),
        ),
        // It names no option there is: a client shows no mark.
        request_read(
            "rpl_request_read_recommendation_bounds",
            &[IntegerBounds, LengthBounds],
            BotRequest {
                recommended: Some(Recommendation {
                    question: MAX,
                    option: text(&"😀".repeat(bounds::OPTION_LABEL_MAX)),
                }),
                ..questions()
            },
        ),
        request_read(
            "rpl_unknown_request_kind",
            &[UnknownUnionMember, UnknownEnumValue],
            BotRequest {
                approvals: list(vec![
                    Approval::ApproveOnce,
                    Approval::Unknown(text("x-unknown-approval")),
                ]),
                refusals: list(vec![
                    Refusal::Deny,
                    Refusal::Unknown(text("x-unknown-refusal")),
                ]),
                ..request(
                    "req_unknown",
                    "bot_vega",
                    "This kind is new",
                    RequestDetail::Unknown(raw(json!({
                        "kind": "x-unknown-request-kind", "url": "https://example.com", "scopes": ["a"]
                    }))),
                )
            },
        ),
        reply(
            "rpl_command_accepted",
            &[],
            "cmd_mark_read",
            Reply::CommandAccepted(CommandAccepted {
                already_applied: false,
            }),
        ),
        reply(
            "rpl_command_accepted_already_applied",
            &[],
            "cmd_mark_read",
            Reply::CommandAccepted(CommandAccepted {
                already_applied: true,
            }),
        ),
        reply(
            "rpl_unknown_rejection",
            &[UnknownEnumValue],
            "cmd_answer_bot_request_approve_once",
            Reply::CommandRejected(CommandRejected {
                reason: CommandRejection::Unknown(text("x-unknown-rejection")),
                folder_problem: None,
                bot_id: None,
            }),
        ),
        reply(
            "rpl_unknown_kind",
            &[UnknownReplyKind],
            "cmd_read_state",
            Reply::Unknown(raw(json!({
                "type": "x-unknown-reply", "position": "7", "extra": { "a": [true, null] }
            }))),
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
            "evt_message_appended",
            &[IntegerBounds],
            106,
            appended("m_3", 0, "Run"),
        ),
        event(
            "evt_message_appended_bounds",
            &[IntegerBounds],
            107,
            appended("m_3", MAX, ""),
        ),
        event(
            "evt_message_finished",
            &[IntegerBounds],
            108,
            finished("m_3", 0),
        ),
        event(
            "evt_message_finished_bounds",
            &[IntegerBounds],
            109,
            finished("m_3", MAX),
        ),
        event(
            "evt_message_failed",
            &[IntegerBounds, Enum],
            110,
            failed("m_3", 0, Some(FailureReason::Stopped)),
        ),
        event(
            "evt_message_failed_bounds",
            &[IntegerBounds, Enum],
            111,
            failed("m_3", MAX, Some(FailureReason::SpaceFull)),
        ),
        // As a service of version 2 sends it. Version 3 sends the first of the three.
        event(
            "evt_message_failed_without_reason",
            &[Absent],
            123,
            failed("m_3", 3, None),
        ),
        event(
            "evt_unknown_failure_reason",
            &[UnknownEnumValue],
            124,
            failed(
                "m_3",
                3,
                Some(FailureReason::Unknown(text("x-unknown-failure"))),
            ),
        ),
        event("evt_space_full", &[], 125, space_full(true)),
        event("evt_space_has_room", &[], 126, space_full(false)),
        event(
            "evt_channel_preview_changed",
            &[NestedUnion],
            112,
            preview_changed("ch_bento", preview("m_3", bot_author("bot_bento"))),
        ),
        event(
            "evt_unread_changed",
            &[IntegerBounds],
            113,
            unread("ch_bento", 0, Some("m_4")),
        ),
        event(
            "evt_unread_changed_nothing_read",
            &[Null, IntegerBounds],
            114,
            unread("ch_pipa", MAX, None),
        ),
        event(
            "evt_bot_changed",
            &[LengthBounds, Enum],
            115,
            Event::BotChanged(BotChanged {
                // 40 astral characters: 40 code points, 80 UTF-16 units, 160 UTF-8 bytes.
                bot: Bot {
                    name: text(&"😀".repeat(40)),
                    job: Some(text(&"😀".repeat(24))),
                    ..bots()[0].clone()
                },
            }),
        ),
        event(
            "evt_unknown_bot_look",
            &[UnknownEnumValue],
            116,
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
            117,
            activity("bot_bento", BotActivity::RateLimited),
        ),
        event(
            "evt_unknown_bot_activity",
            &[UnknownEnumValue],
            118,
            activity(
                "bot_bento",
                BotActivity::Unknown(text("x-unknown-activity")),
            ),
        ),
        event(
            "evt_bot_request_opened",
            &[LengthBounds],
            119,
            opened(summary(&run_command())),
        ),
        event(
            "evt_bot_request_opened_in_empty_channel",
            &[Null],
            127,
            opened(RequestSummary {
                place: Some(RequestPlace { after: None }),
                ..summary(&read_files())
            }),
        ),
        // As a service of version 2 sends it. Version 3 sends the first of the three.
        event(
            "evt_bot_request_opened_without_kind",
            &[Absent],
            128,
            opened(RequestSummary {
                kind: None,
                place: None,
                ..summary(&questions())
            }),
        ),
        event(
            "evt_unknown_request_summary_kind",
            &[UnknownEnumValue],
            129,
            opened(RequestSummary {
                kind: Some(RequestKind::Unknown(text("x-unknown-request-kind"))),
                ..summary(&run_command())
            }),
        ),
        event(
            "evt_unknown_resolution",
            &[UnknownUnionMember],
            120,
            resolved(Resolution::Unknown(raw(
                json!({ "by": "x-unknown-resolver", "rule": "r_1" }),
            ))),
        ),
        event(
            "evt_unknown_answer",
            &[UnknownEnumValue],
            121,
            resolved(Resolution::Engine(EngineAnswer {
                answer: RequestAnswer::Unknown(text("x-unknown-answer")),
            })),
        ),
        event(
            "evt_away_dismissed",
            &[],
            122,
            Event::AwayDismissed(AwayDismissed { since: since() }),
        ),
        command(
            "cmd_dismiss_away",
            &[],
            Command::DismissAway(DismissAway { since: since() }),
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
        command("cmd_ping", &[], Command::Ping),
        command(
            "cmd_read_ended_requests_newest",
            &[Absent],
            Command::ReadEndedRequests(ReadEndedRequests {
                channel_id: ChannelId("ch_bento".into()),
                before: None,
            }),
        ),
        command(
            "cmd_read_ended_requests_older",
            &[],
            Command::ReadEndedRequests(ReadEndedRequests {
                channel_id: ChannelId("ch_bento".into()),
                before: Some(BotRequestId("req_run".into())),
            }),
        ),
        reply(
            "rpl_ended_requests_read",
            &[Absent, Null, NestedUnion, Enum],
            "cmd_read_ended_requests_newest",
            Reply::EndedRequestsRead(EndedRequestsRead {
                position: Uint64(101),
                channel_id: ChannelId("ch_bento".into()),
                requests: list(vec![
                    // Opened under version 2: the service knows neither its kind nor its place.
                    ended(
                        RequestSummary {
                            kind: None,
                            place: None,
                            ..summary(&permission())
                        },
                        Resolution::TaskCancelled,
                    ),
                    ended(
                        RequestSummary {
                            place: Some(RequestPlace { after: None }),
                            ..summary(&read_files())
                        },
                        Resolution::Expired,
                    ),
                    ended(
                        summary(&run_command()),
                        Resolution::Client(ClientAnswer {
                            client_id: client(),
                            answer: RequestAnswer::ApproveOnce,
                        }),
                    ),
                ]),
                has_older: true,
                removed_bots: None,
            }),
        ),
        reply(
            "rpl_ended_requests_read_none",
            &[],
            "cmd_read_ended_requests_older",
            Reply::EndedRequestsRead(EndedRequestsRead {
                position: Uint64(102),
                channel_id: ChannelId("ch_deps".into()),
                requests: list(vec![]),
                has_older: false,
                removed_bots: None,
            }),
        ),
    ];
    let reasons = [
        ("too_long", FailureReason::TooLong),
        ("unreadable", FailureReason::Unreadable),
        ("silent", FailureReason::Silent),
        ("service_restarted", FailureReason::ServiceRestarted),
    ];
    fixtures.extend(reasons.into_iter().zip(150..).map(|((name, reason), seq)| {
        let name = format!("evt_message_failed_{name}").leak();
        event(name, &[Enum], seq, failed("m_3", 3, Some(reason)))
    }));
    let replies = [
        ("approve_once", approve_once()),
        (
            "approve_for_session",
            RequestReply::ApproveForSession(SessionApproval {
                approval_token: token(),
            }),
        ),
        (
            "approve_once_longest_token",
            RequestReply::ApproveOnce(OnceApproval {
                approval_token: ApprovalToken("Tk".repeat(64)),
            }),
        ),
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
    let answers = [
        ("approve_once", RequestAnswer::ApproveOnce),
        ("approve_for_session", RequestAnswer::ApproveForSession),
        ("reply", RequestAnswer::Reply),
        ("deny", RequestAnswer::Deny),
        ("deny_with_note", RequestAnswer::DenyWithNote),
        ("cancel_task", RequestAnswer::CancelTask),
        ("dismiss", RequestAnswer::Dismiss),
    ];
    let resolutions = answers
        .into_iter()
        .map(|(name, answer)| {
            (
                format!("client_{name}"),
                Resolution::Client(ClientAnswer {
                    client_id: client(),
                    answer,
                }),
            )
        })
        .chain([
            (
                "engine".into(),
                Resolution::Engine(EngineAnswer {
                    answer: RequestAnswer::ApproveForSession,
                }),
            ),
            ("expired".into(), Resolution::Expired),
            ("withdrawn".into(), Resolution::Withdrawn),
            ("task_cancelled".into(), Resolution::TaskCancelled),
        ]);
    fixtures.extend(resolutions.zip(130..).map(|((name, resolution), seq)| {
        let name = format!("evt_bot_request_resolved_{name}").leak();
        event(name, &[NestedUnion, Enum], seq, resolved(resolution))
    }));
    let rejections = [
        ("unknown_command", CommandRejection::UnknownCommand),
        ("unsupported_version", CommandRejection::UnsupportedVersion),
        ("hello_first", CommandRejection::HelloFirst),
        ("not_found", CommandRejection::NotFound),
        ("not_offered", CommandRejection::NotOffered),
        ("request_ended", CommandRejection::RequestEnded),
        ("not_shown", CommandRejection::NotShown),
        ("id_reused", CommandRejection::IdReused),
        ("invalid", CommandRejection::Invalid),
        ("space_full", CommandRejection::SpaceFull),
        ("busy", CommandRejection::Busy),
    ];
    fixtures.extend(rejections.into_iter().map(|(name, reason)| {
        let name = format!("rpl_command_rejected_{name}").leak();
        reply(
            name,
            &[Enum],
            "cmd_answer_bot_request_approve_once",
            Reply::CommandRejected(CommandRejected {
                reason,
                folder_problem: None,
                bot_id: None,
            }),
        )
    }));
    fixtures
}

fn request_read(name: &'static str, cases: &[Case], request: BotRequest) -> Fixture {
    reply(
        name,
        cases,
        "cmd_read_request",
        Reply::RequestRead(RequestRead {
            request,
            approval_token: token(),
        }),
    )
}

/// A newer client added a field to a known command and to its reply. The service ignores both.
fn command_with_unknown_fields() -> Fixture {
    let mut fixture = command(
        "cmd_unknown_fields",
        &[Case::UnknownField],
        answer(approve_once()),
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
        (
            "bot_folha",
            "Folha",
            Shape::Sheet,
            Iris,
            Round,
            Mouth::Straight,
            Glasses,
            Calm,
            Idle,
        ),
        (
            "bot_seixo",
            "Seixo",
            Shape::Pebble,
            Peach,
            Oval,
            Mouth::Smirk,
            Brows,
            Shy,
            Thinking,
        ),
        (
            "bot_arco",
            "Arco",
            Shape::Arch,
            Mint,
            Line,
            Mouth::Frown,
            Crease,
            Lively,
            Working,
        ),
        (
            "bot_tenda",
            "Tenda",
            Shape::Tent,
            Sky,
            Block,
            Mouth::Smile,
            Band,
            Curious,
            Writing,
        ),
        (
            "bot_gina",
            "Gina",
            Shape::Kite,
            Leaf,
            Wide,
            Mouth::None,
            Plain,
            Calm,
            Done,
        ),
        (
            "bot_bola",
            "Bola",
            Shape::Ears,
            Sun,
            Round,
            Mouth::Dot,
            Spot,
            Shy,
            Paused,
        ),
        (
            "bot_gota",
            "Gota",
            Shape::Drop,
            Pitanga,
            Oval,
            Mouth::Straight,
            Glasses,
            Lively,
            Asking,
        ),
        (
            "bot_fofa",
            "Fofa",
            Shape::Loaf,
            Sand,
            Line,
            Mouth::Smirk,
            Brows,
            Curious,
            Error,
        ),
    ]
    .into_iter()
    .enumerate()
    .map(
        |(i, (id, name, shape, color, eyes, mouth, cheek, temperament, activity))| Bot {
            bot_id: BotId(id.into()),
            name: text(name),
            role: text("Keeps the release green"),
            // Two bots may do the same, and some have no word for it.
            job: match i {
                0 | 2 => Some(text("Invitations")),
                1 => Some(text("Release")),
                _ => None,
            },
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
            space_id: None,
            paused: None,
            made_in_file: None,
            trouble: None,
            folder_notice: None,
        },
    )
    .collect()
}

pub fn owner() -> PersonId {
    PersonId("p_owner".into())
}

pub fn person() -> Author {
    Author::Person(PersonAuthor { person_id: owner() })
}

pub fn bot_author(id: &str) -> Author {
    Author::Bot(BotAuthor {
        bot_id: BotId(id.into()),
    })
}

fn at(minute: u32) -> Timestamp {
    Timestamp(format!("2026-12-21T07:{minute:02}:00Z"))
}

pub fn channel(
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
        space_id: None,
    }
}

pub fn preview(id: &str, author: Author) -> MessagePreview {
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
        command_id: command.map(super::command_id),
        failure: (state == MessageState::Failed).then_some(FailureReason::Stopped),
        routine: None,
        file_count: None,
        state,
    }
}

pub fn client() -> ClientId {
    ClientId("client_web_1".into())
}

fn since() -> Timestamp {
    Timestamp("2026-12-20T23:10:00Z".into())
}

fn all_approvals() -> List<Approval, { bounds::APPROVALS_MAX }> {
    list(vec![Approval::ApproveOnce, Approval::ApproveForSession])
}

fn all_refusals() -> List<Refusal, { bounds::REFUSALS_MAX }> {
    list(vec![
        Refusal::Deny,
        Refusal::DenyWithNote,
        Refusal::CancelTask,
    ])
}

pub fn request(id: &str, bot: &str, title: &str, detail: RequestDetail) -> BotRequest {
    BotRequest {
        request_id: BotRequestId(id.into()),
        bot_id: BotId(bot.into()),
        channel_id: ChannelId("ch_bento".into()),
        opened_at: at(44),
        machine: text("torre"),
        title: text(title),
        summary: ClaimedSummary("May I push the HEIC fix?".into()),
        reason: None,
        detail,
        approvals: all_approvals(),
        refusals: all_refusals(),
        recommended: None,
    }
}

pub fn summary(request: &BotRequest) -> RequestSummary {
    RequestSummary {
        request_id: request.request_id.clone(),
        bot_id: request.bot_id.clone(),
        channel_id: request.channel_id.clone(),
        opened_at: request.opened_at.clone(),
        title: request.title.clone(),
        summary: request.summary.clone(),
        kind: request.detail.kind(),
        place: Some(RequestPlace {
            after: Some(MessageId("m_1".into())),
        }),
    }
}

pub fn ended(request: RequestSummary, resolution: Resolution) -> EndedRequest {
    EndedRequest {
        request,
        resolution,
    }
}

/// The request card A of the approved boards, with a destination of the most parts.
pub fn run_command() -> BotRequest {
    BotRequest {
        reason: Some(ClaimedReason(
            "Bento needs to push the HEIC fix to open the 2.4 pull request.".into(),
        )),
        ..request(
            "req_run",
            "bot_bento",
            "May I run this command?",
            RequestDetail::RunCommand(RunCommand {
                command: CommandLine("git push origin fix/heic-tile-stack".into()),
                directory: Some(ClaimedPath("lume/lume".into())),
                destination: list(
                    ["torre", "lume/lume", "origin", "a", "b", "c", "d", "e"]
                        .map(|part| ClaimedName(part.into()))
                        .to_vec(),
                ),
            }),
        )
    }
}

/// A command line and a folder at their bounds, in ASCII so the file stays small: the bound counts
/// code points, which other fixtures fill with astral characters.
fn command_at_its_bounds() -> BotRequest {
    request(
        "req_run_long",
        "bot_bento",
        "May I run this command?",
        RequestDetail::RunCommand(RunCommand {
            command: CommandLine(format!(
                "echo {}",
                "x".repeat(client_contract::bounds::COMMAND_LINE_MAX - 5)
            )),
            directory: Some(ClaimedPath(format!(
                "/{}",
                "d".repeat(client_contract::bounds::PATH_MAX - 1)
            ))),
            destination: list(vec![]),
        }),
    )
}

/// As many changed files as a request names, and a path at its bound.
fn paths_at_their_bounds() -> BotRequest {
    let mut files: Vec<FileChange> = (1..client_contract::bounds::PATHS_MAX)
        .map(|i| FileChange {
            path: FilePath(format!("src/{i}.rs")),
            added: 1,
            removed: 0,
        })
        .collect();
    files.push(FileChange {
        path: FilePath(format!(
            "/{}",
            "p".repeat(client_contract::bounds::PATH_MAX - 1)
        )),
        added: 0,
        removed: 1,
    });
    request(
        "req_change_many",
        "bot_musgo",
        "May I change these files?",
        RequestDetail::ChangeFiles(ChangeFiles { files: list(files) }),
    )
}

fn read_files() -> BotRequest {
    BotRequest {
        approvals: list(vec![Approval::ApproveOnce]),
        refusals: list(vec![Refusal::Deny]),
        ..request(
            "req_read",
            "bot_musgo",
            "May I read these files?",
            RequestDetail::ReadFiles(ReadFiles {
                paths: list(vec![FilePath("lume/Cargo.toml".into())]),
            }),
        )
    }
}

fn change_files(id: &str, added: u32, removed: u32) -> BotRequest {
    request(
        id,
        "bot_musgo",
        "May I change these files?",
        RequestDetail::ChangeFiles(ChangeFiles {
            files: list(vec![
                FileChange {
                    path: FilePath("Cargo.toml".into()),
                    added,
                    removed,
                },
                FileChange {
                    path: FilePath("Cargo.lock".into()),
                    added: 41,
                    removed: 38,
                },
            ]),
        }),
    )
}

fn permission() -> BotRequest {
    request(
        "req_permission",
        "bot_vega",
        "May an app act for you?",
        RequestDetail::AppPermission(AppPermission {
            app: Some(ClaimedName("Monitor".into())),
            action: ClaimedAction("Read the state of the services".into()),
        }),
    )
}

fn access() -> BotRequest {
    BotRequest {
        refusals: list(vec![Refusal::CancelTask]),
        ..request(
            "req_access",
            "bot_vega",
            "May I reach a connected app?",
            RequestDetail::AppAccess(AppAccess {
                app: None,
                action: ClaimedAction("Read the availability alerts".into()),
            }),
        )
    }
}

fn questions() -> BotRequest {
    BotRequest {
        approvals: list(vec![Approval::Reply]),
        refusals: list(vec![Refusal::Dismiss]),
        recommended: Some(Recommendation {
            question: 0,
            option: text("Needs info"),
        }),
        ..request(
            "req_question",
            "bot_coral",
            "Questions for you",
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
            }),
        )
    }
}

/// The approval token of the fixtures' `requestRead`: 24 characters of base64url.
pub fn token() -> ApprovalToken {
    ApprovalToken("Qm90UmVxdWVzdFRva2VuMDAx".into())
}

pub fn approve_once() -> RequestReply {
    RequestReply::ApproveOnce(OnceApproval {
        approval_token: token(),
    })
}

fn replies() -> Replies {
    Replies {
        approval_token: token(),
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

pub fn opened(request: RequestSummary) -> Event {
    Event::BotRequestOpened(BotRequestOpened { request })
}

pub fn appended(id: &str, offset: u32, piece: &str) -> Event {
    Event::MessageAppended(MessageAppended {
        message_id: MessageId(id.into()),
        channel_id: ChannelId("ch_bento".into()),
        offset,
        text: text(piece),
    })
}

pub fn finished(id: &str, length: u32) -> Event {
    Event::MessageFinished(MessageFinished {
        message_id: MessageId(id.into()),
        channel_id: ChannelId("ch_bento".into()),
        length,
    })
}

pub fn failed(id: &str, length: u32, reason: Option<FailureReason>) -> Event {
    Event::MessageFailed(MessageFailed {
        message_id: MessageId(id.into()),
        channel_id: ChannelId("ch_bento".into()),
        length,
        reason,
    })
}

pub fn space_full(full: bool) -> Event {
    Event::SpaceFullChanged(SpaceFullChanged { full })
}

pub fn preview_changed(channel: &str, preview: MessagePreview) -> Event {
    Event::ChannelPreviewChanged(ChannelPreviewChanged {
        channel_id: ChannelId(channel.into()),
        preview,
    })
}
