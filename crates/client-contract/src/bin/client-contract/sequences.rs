//! Recorded runs of a client against the service, with the state the client must end in.
//! `write` records each under `sequences/<name>.json`, and TypeScript and Dart replay them
//! (`packages/client-contract-ts/check/replay.ts`, `packages/client-contract-dart/tool/replay.dart`).
//!
//! A run is a list of steps: `connect`, `disconnect`, `send` (a command envelope), `receive`
//! (a frame from the service: an event or a reply), `silence` (`ms` milliseconds in which
//! nothing arrives), and `holds` (nothing happens, and the state then has the members of `state`,
//! each as written there). Every other step takes no time. Every run keeps the ordering rule of
//! [`EventEnvelope`], which a test checks.
//!
//! The expected state of every run but `lost_piece` is written out by hand, from the rules, and
//! [`replay`] here must reach it too. `lost_piece` takes its expected state from [`replay`].
//! So each of the three replays is checked against a state no replay wrote, and against Rust.
//!
//! The replayed state holds what the rules decide:
//!
//! - `clientId`: from `welcome`, null before.
//! - `position`: the last `seq` applied, from `stateRead` and from each event applied.
//! - `ignored`: events ignored because their `seq` was at or below `position`.
//! - `stale`: the reads the client owes after it found it lost an event, sorted: `state`, or
//!   `page <channelId>`. A `stateRead` clears all of them, and a channel's newest page clears
//!   its own.
//! - `bots`: each bot's activity, as its wire value.
//! - `channels`: each channel's unread count, read marker, the id of its `lastMessage`, and the
//!   history it holds (null until a page arrives, and again after a `stateRead`), each message
//!   with its text, its state, and its `failure` (null when it carries none). An older page goes in
//!   front of its anchor, the `before` it was asked with, in place of whatever the client held
//!   before it; when the client no longer holds the anchor, the page is dropped.
//!   Each channel's `ended` holds the requests that no longer wait, the one opened first first:
//!   null until a page of them arrives, and again after a `stateRead`. Its newest page replaces
//!   them, an older one goes in front of its anchor like a page of messages, and an open request
//!   that is resolved joins them, before the first one opened later. One opened before all of
//!   them does not join while the page says that older ones exist: it comes with their page.
//! - `requests`: the open requests, oldest first, each with its kind and its place (null when the
//!   service gave none), and the kind of its detail once a `requestRead` brought it, null before.
//! - `spaceFull`: whether the space is full, null while no service said.
//! - `liveness`: how many pings fell due, and how many connections the client gave up, by the
//!   rule on [`PING_AFTER_MS`].
//! - `away`: the notice's `since` and whether it is dismissed, or null.
//! - `devices`: the owner's devices, whole, as the last `stateRead` or `devicesChanged` gave them.
//!   Null while no service said.
//! - `links`: how each link this client made stands, by its id: `open` from `deviceLinkMade` or
//!   from a `stateRead` that names it, then how `deviceLinkEnded` says it ended, `used <clientId>`
//!   with the new device. One held as open that a `stateRead` does not name is `over`: it ended
//!   while the client was away. A link of another device is not held, and its end is ignored. The
//!   link's code is no part of the state.
//! - `removedBots`: the bots that were removed, the one removed first first, each with its
//!   conversation, the last name of the folder its notice is about (null without one), and the
//!   history of the conversation it holds, as a channel's. A conversation moves here from
//!   `channels` when its bot is removed, with its page, and a page asked before lands here. Null
//!   while no service said.
//! - `notices`: every [`FolderNotice`] the client shows, by the bot's id, from whichever place told of
//!   it: its id, the last name of the folder, how many wait behind it, and in `behind` their folders,
//!   the oldest first: null until `folderNoticesRead` brings them, and again once the notice or the
//!   count is another. One that this client left is there only while others wait.
//! - `update`: what the client holds of an [`Update`], kept while the connection is lost, and null while
//!   no service said. The `version` that runs, and `newPage`, true when it is not the first one the
//!   client read, so that its page came with another. The `phase`, and `since` when. The `run` under way:
//!   its `runId`, `at` when it began, and `by` the device that began it, with whether that is this client's
//!   `own`, or null for somebody at the computer. How the last `look` ended: `answered` or `failed`. The
//!   `offer`, by its id, and why it `needsComputer`, or null. The `last` update that was not left: its run,
//!   and how it `ended`, with its problem after a space. The last one when it was `left`: its run, and `by`
//!   whom. The `notice` the client shows, the first that it did not leave itself: its id, the `device` that
//!   began that update, and how many wait behind it.
//! - `made`: what the answer to `makeBot`, `makeChannel`, or `makeSpace` says was made, by the id
//!   of the command: the ids, with a space between them.
//! - `commands`: the outcome of each command by its id: `answered` for a read, `accepted`,
//!   `alreadyApplied`, or `rejected <reason>`. A later reply to a resend replaces it.
//!
//! A replay also works out the `before` of each `readRemovedBotNotices`, and stops at one that sends
//! another.

use crate::fixtures::{list, text};
use client_contract::*;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

mod update;

pub struct Sequence {
    pub name: &'static str,
    pub json: Value,
}

pub fn all() -> Vec<Sequence> {
    vec![
        reconnect_mid_stream(),
        lost_piece(),
        approve_with_token(),
        older_page_after_state(),
        failed_message(),
        request_place(),
        ended_older_than_page(),
        silent_peer(),
        device_chain(),
        bot_made_again(),
        bot_removed_while_read(),
        notice_seen_late(),
        notices_of_removed_bots(),
        update::changes_while_away(),
        update::fails_and_nothing_changed(),
        update::goes_back(),
        update::two_devices(),
        update::offer_gone(),
        update::at_the_computer(),
    ]
}

fn ch() -> ChannelId {
    ChannelId("ch_bento".into())
}

fn bento() -> BotId {
    BotId("bot_bento".into())
}

fn bot_author() -> Author {
    Author::Bot(BotAuthor { bot_id: bento() })
}

fn asked() -> Message {
    Message {
        command_id: Some(id("post-1")),
        ..message(
            "m_1",
            Author::Person(PersonAuthor {
                person_id: PersonId("p_owner".into()),
            }),
            "Can you fix the HEIC test?",
            MessageState::Complete,
        )
    }
}

fn writing(body: &str) -> Message {
    message("m_2", bot_author(), body, MessageState::Writing)
}

/// A command id as a client draws it: at least 22 characters.
fn id(name: &str) -> CommandId {
    CommandId(format!("{name}-7c1e44b09a2d4f63"))
}

fn bot(id: &str, name: &str, activity: BotActivity) -> Bot {
    Bot {
        bot_id: BotId(id.into()),
        name: text(name),
        role: text("Keeps the release green"),
        job: None,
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
        space_id: None,
        paused: None,
        made_in_file: None,
        trouble: None,
        folder_notice: None,
    }
}

fn preview(m: &Message) -> MessagePreview {
    MessagePreview {
        message_id: m.message_id.clone(),
        author: m.author.clone(),
        sent_at: m.sent_at.clone(),
        text: text(m.text.as_str()),
    }
}

struct State {
    position: u64,
    bots: Vec<Bot>,
    unread: u32,
    read_up_to: &'static str,
    last: Message,
    requests: Vec<RequestSummary>,
    away: Option<AwayNotice>,
}

fn state_read(s: State) -> Reply {
    state_read_with(s, false)
}

fn state_read_with(s: State, space_full: bool) -> Reply {
    Reply::StateRead(StateRead {
        position: Uint64(s.position),
        space: SpaceProfile { name: text("Lume") },
        owner: PersonId("p_owner".into()),
        bots: list(s.bots),
        channels: list(vec![Channel {
            channel_id: ch(),
            name: None,
            bot_ids: list(vec![bento()]),
            unread: s.unread,
            read_up_to: Some(MessageId(s.read_up_to.into())),
            last_message: Some(preview(&s.last)),
            space_id: None,
        }]),
        requests: list(s.requests),
        away: s.away,
        space_full: Some(space_full),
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
    })
}

fn newest_page() -> Command {
    Command::ReadMessages(ReadMessages {
        channel_id: ch(),
        before: None,
    })
}

fn page(position: u64, messages: Vec<Message>) -> Reply {
    Reply::MessagesRead(MessagesRead {
        position: Uint64(position),
        channel_id: ch(),
        messages: list(messages),
        has_older: false,
        removed_bots: None,
    })
}

fn appended(offset: u32, piece: &str) -> Event {
    Event::MessageAppended(MessageAppended {
        message_id: MessageId("m_2".into()),
        channel_id: ch(),
        offset,
        text: text(piece),
    })
}

fn finished(length: u32) -> Event {
    Event::MessageFinished(MessageFinished {
        message_id: MessageId("m_2".into()),
        channel_id: ch(),
        length,
    })
}

fn activity(bot: &str, activity: BotActivity) -> Event {
    Event::BotActivityChanged(BotActivityChanged {
        bot_id: BotId(bot.into()),
        activity,
    })
}

fn accepted(already_applied: bool) -> Reply {
    Reply::CommandAccepted(CommandAccepted { already_applied })
}

fn rejected(reason: CommandRejection) -> Reply {
    Reply::CommandRejected(CommandRejected {
        reason,
        folder_problem: None,
        bot_id: None,
    })
}

fn welcome() -> Reply {
    Reply::Welcome(Welcome {
        contract_version: CONTRACT_VERSION,
        oldest_contract_version: 2,
        client_id: ClientId("client_web_1".into()),
    })
}

fn hello() -> Command {
    Command::Hello(Hello {
        contract_version: CONTRACT_VERSION,
    })
}

/// A request to run a command, asked after a message.
fn run_command(id: &str, minute: u32, after: Option<&str>) -> RequestSummary {
    RequestSummary {
        request_id: BotRequestId(id.into()),
        bot_id: bento(),
        channel_id: ch(),
        opened_at: Timestamp(format!("2026-12-21T07:{minute:02}:00Z")),
        title: text("May I run this command?"),
        summary: ClaimedSummary("May I push the HEIC fix?".into()),
        kind: Some(RequestKind::RunCommand),
        place: Some(RequestPlace {
            after: after.map(|m| MessageId(m.into())),
        }),
    }
}

/// Connect, read the state and the newest page, follow; lose the connection while a bot writes a
/// message; connect again, read again, follow. A piece of the message arrives before the page
/// that holds it, and one after, on top of it. An answer comes too late, a command meets a busy
/// service and is sent again, and an event about a bot the client does not hold makes it read
/// the state a second time on the same connection.
fn reconnect_mid_stream() -> Sequence {
    let request = run_command("req_run", 44, Some("m_2"));
    let away = AwayNotice {
        since: Timestamp("2026-12-20T23:10:00Z".into()),
        counts: list(vec![AwayCount {
            kind: AwayKind::Messages,
            count: 1,
        }]),
        dismissed: false,
    };
    let bento_bot = |a| bot("bot_bento", "Bento", a);
    let steps = vec![
        step("connect"),
        send("hello-1", hello()),
        reply("hello-1", welcome()),
        send("state-1", Command::ReadState),
        reply(
            "state-1",
            state_read(State {
                position: 100,
                bots: vec![bento_bot(BotActivity::Working)],
                unread: 0,
                read_up_to: "m_1",
                last: asked(),
                requests: vec![],
                away: None,
            }),
        ),
        send("page-1", newest_page()),
        receive(
            101,
            Event::MessageCreated(MessageCreated {
                message: writing("Running"),
            }),
        ),
        // No page yet, so no m_2 to append to: the page will hold this piece.
        receive(102, appended(7, " the tests")),
        reply(
            "page-1",
            page(102, vec![asked(), writing("Running the tests")]),
        ),
        receive(103, activity("bot_bento", BotActivity::Writing)),
        // On top of the page.
        receive(104, appended(17, " on ARM")),
        // The service goes on without this client: 105 appends " 64-bit", 106 opens req_run,
        // and 107 counts the message as unread.
        step("disconnect"),
        step("connect"),
        send("hello-2", hello()),
        reply("hello-2", welcome()),
        send("state-2", Command::ReadState),
        // The new connection starts a little before where the old one stopped, and sends 104
        // again. The client applied it already: ignored.
        receive(104, appended(17, " on ARM")),
        reply(
            "state-2",
            state_read(State {
                position: 107,
                bots: vec![bento_bot(BotActivity::AwaitingApproval)],
                unread: 1,
                read_up_to: "m_1",
                last: asked(),
                requests: vec![request.clone()],
                away: Some(away.clone()),
            }),
        ),
        send("page-2", newest_page()),
        send(
            "request-1",
            Command::ReadRequest(ReadRequest {
                request_id: request.request_id.clone(),
            }),
        ),
        reply(
            "page-2",
            page(
                107,
                vec![asked(), writing("Running the tests on ARM 64-bit")],
            ),
        ),
        reply(
            "request-1",
            request_read(&request, "UmVhZE9uZVdlYjFSZXFSdW4x"),
        ),
        receive(108, appended(31, " processors.")),
        receive(109, finished(43)),
        receive(
            110,
            Event::ChannelPreviewChanged(ChannelPreviewChanged {
                channel_id: ch(),
                preview: preview(&message(
                    "m_2",
                    bot_author(),
                    "Running the tests on ARM 64-bit processors.",
                    MessageState::Complete,
                )),
            }),
        ),
        // The owner answers here, and another client answered first.
        send(
            "answer-1",
            Command::AnswerBotRequest(AnswerBotRequest {
                request_id: request.request_id.clone(),
                reply: approve_once("UmVhZE9uZVdlYjFSZXFSdW4x"),
            }),
        ),
        receive(
            111,
            Event::BotRequestResolved(BotRequestResolved {
                request_id: request.request_id.clone(),
                channel_id: ch(),
                resolution: Resolution::Client(ClientAnswer {
                    client_id: ClientId("client_phone_1".into()),
                    answer: RequestAnswer::ApproveOnce,
                }),
            }),
        ),
        reply("answer-1", rejected(CommandRejection::RequestEnded)),
        // The service is busy, records nothing, and the client sends the same envelope again.
        send("mark-1", mark_read()),
        reply("mark-1", rejected(CommandRejection::Busy)),
        send("mark-1", mark_read()),
        receive(
            112,
            Event::UnreadChanged(UnreadChanged {
                channel_id: ch(),
                unread: 0,
                read_up_to: Some(MessageId("m_2".into())),
            }),
        ),
        reply("mark-1", accepted(false)),
        send(
            "away-1",
            Command::DismissAway(DismissAway {
                since: away.since.clone(),
            }),
        ),
        receive(
            113,
            Event::AwayDismissed(AwayDismissed {
                since: away.since.clone(),
            }),
        ),
        reply("away-1", accepted(false)),
        // A bot the client does not hold: it lost an event, and reads the state again.
        receive(115, activity("bot_lola", BotActivity::Thinking)),
        send("state-3", Command::ReadState),
        receive(116, activity("bot_bento", BotActivity::Idle)),
        reply(
            "state-3",
            state_read(State {
                position: 116,
                bots: vec![
                    bento_bot(BotActivity::Idle),
                    bot("bot_lola", "Lola", BotActivity::Thinking),
                ],
                unread: 0,
                read_up_to: "m_2",
                last: message(
                    "m_2",
                    bot_author(),
                    "Running the tests on ARM 64-bit processors.",
                    MessageState::Complete,
                ),
                requests: vec![],
                away: Some(AwayNotice {
                    dismissed: true,
                    ..away
                }),
            }),
        ),
        receive(117, activity("bot_lola", BotActivity::Done)),
    ];
    let expected = json!({
        "clientId": "client_web_1",
        "position": "117",
        "ignored": 1,
        "stale": [],
        "bots": { "bot_bento": "idle", "bot_lola": "done" },
        "channels": {
            "ch_bento": { "unread": 0, "readUpTo": "m_2", "lastMessageId": "m_2", "page": null, "ended": null },
        },
        "requests": [],
        "spaceFull": false,
        "liveness": { "pings": 0, "givenUp": 0 },
        "away": { "since": "2026-12-20T23:10:00Z", "dismissed": true },
        "devices": null,
        "links": {},
        "removedBots": null,
        "notices": {},
        "update": null,
        "made": {},
        "commands": {
            id("hello-1").0: "answered",
            id("state-1").0: "answered",
            id("page-1").0: "answered",
            id("hello-2").0: "answered",
            id("state-2").0: "answered",
            id("page-2").0: "answered",
            id("request-1").0: "answered",
            id("answer-1").0: "rejected requestEnded",
            id("mark-1").0: "accepted",
            id("away-1").0: "accepted",
            id("state-3").0: "answered",
        },
    });
    sequence(
        "reconnect_mid_stream",
        "Connect, read, follow; lose the connection while a bot writes; connect again, read again, follow. A late answer, a busy retry, and a second state read after a lost event. No hole and no repeat.",
        steps,
        Some(expected),
    )
}

/// The client holds the newest page while a bot writes, and a piece goes missing: the next one
/// starts past the end of the text it holds. It reads the page again, ignores a piece it holds
/// already, and a finish whose length it does not hold, then a second finish.
fn lost_piece() -> Sequence {
    let steps = vec![
        step("connect"),
        send("hello-1", hello()),
        reply("hello-1", welcome()),
        send("state-1", Command::ReadState),
        reply(
            "state-1",
            state_read(State {
                position: 200,
                bots: vec![bot("bot_bento", "Bento", BotActivity::Writing)],
                unread: 0,
                read_up_to: "m_1",
                last: asked(),
                requests: vec![],
                away: None,
            }),
        ),
        send("page-1", newest_page()),
        reply("page-1", page(200, vec![asked(), writing("Running")])),
        receive(201, appended(7, " the")),
        // " tests" at 11 was lost; this piece starts at 17.
        receive(203, appended(17, " on ARM")),
        send("page-2", newest_page()),
        receive(204, appended(24, " 64-bit")),
        reply(
            "page-2",
            page(
                204,
                vec![asked(), writing("Running the tests on ARM 64-bit")],
            ),
        ),
        // A piece it holds already, then the finish with the length it holds.
        receive(205, appended(17, " on ARM")),
        receive(206, finished(31)),
        receive(207, finished(31)),
        // A failure after the finish changes nothing.
        receive(
            208,
            Event::MessageFailed(MessageFailed {
                message_id: MessageId("m_2".into()),
                channel_id: ch(),
                length: 31,
                reason: Some(FailureReason::Stopped),
            }),
        ),
        send(
            "unknown-1",
            Command::Unknown(UnknownMember(Map::from_iter([(
                "type".into(),
                json!("x-unknown-command"),
            )]))),
        ),
        reply("unknown-1", rejected(CommandRejection::UnknownCommand)),
    ];
    sequence(
        "lost_piece",
        "A piece of a message being written goes missing: the client reads the page again, then ignores a repeated piece and a second finish.",
        steps,
        None,
    )
}

/// The client reads the request whole, and approves with the token of that read: accepted. Before
/// that, an approval with a token another client read: `notShown`. After it, an answer the
/// request never offered, to the request now ended: `requestEnded`, which the service says first.
fn approve_with_token() -> Sequence {
    let request = run_command("req_push", 44, Some("m_1"));
    let answer = |reply| {
        Command::AnswerBotRequest(AnswerBotRequest {
            request_id: request.request_id.clone(),
            reply,
        })
    };
    let steps = vec![
        step("connect"),
        send("hello-1", hello()),
        reply("hello-1", welcome()),
        send("state-1", Command::ReadState),
        reply(
            "state-1",
            state_read(State {
                position: 300,
                bots: vec![bot("bot_bento", "Bento", BotActivity::AwaitingApproval)],
                unread: 0,
                read_up_to: "m_1",
                last: asked(),
                requests: vec![request.clone()],
                away: None,
            }),
        ),
        // A token the service made for another client's read of this request.
        send(
            "answer-1",
            answer(approve_once("UmVhZE9uZVBob25lMVJlcVB1c2gx")),
        ),
        reply("answer-1", rejected(CommandRejection::NotShown)),
        send(
            "request-1",
            Command::ReadRequest(ReadRequest {
                request_id: request.request_id.clone(),
            }),
        ),
        reply(
            "request-1",
            request_read(&request, "UmVhZE9uZVdlYjFSZXFQdXNoMQ"),
        ),
        send(
            "answer-2",
            answer(approve_once("UmVhZE9uZVdlYjFSZXFQdXNoMQ")),
        ),
        receive(
            301,
            Event::BotRequestResolved(BotRequestResolved {
                request_id: request.request_id.clone(),
                channel_id: ch(),
                resolution: Resolution::Client(ClientAnswer {
                    client_id: ClientId("client_web_1".into()),
                    answer: RequestAnswer::ApproveOnce,
                }),
            }),
        ),
        reply("answer-2", accepted(false)),
        // The request offered only approveOnce and deny, and it has ended.
        send("answer-3", answer(RequestReply::Dismiss)),
        reply("answer-3", rejected(CommandRejection::RequestEnded)),
    ];
    let expected = json!({
        "clientId": "client_web_1",
        "position": "301",
        "ignored": 0,
        "stale": [],
        "bots": { "bot_bento": "awaitingApproval" },
        "channels": {
            "ch_bento": { "unread": 0, "readUpTo": "m_1", "lastMessageId": "m_1", "page": null, "ended": null },
        },
        "requests": [],
        "spaceFull": false,
        "liveness": { "pings": 0, "givenUp": 0 },
        "away": null,
        "devices": null,
        "links": {},
        "removedBots": null,
        "notices": {},
        "update": null,
        "made": {},
        "commands": {
            id("hello-1").0: "answered",
            id("state-1").0: "answered",
            id("answer-1").0: "rejected notShown",
            id("request-1").0: "answered",
            id("answer-2").0: "accepted",
            id("answer-3").0: "rejected requestEnded",
        },
    });
    sequence(
        "approve_with_token",
        "An approval with a token another client read gets notShown; the client reads the request and approves with the token of its own read: accepted. An answer the ended request never offered gets requestEnded.",
        steps,
        Some(expected),
    )
}

/// The client holds the newest page and reads an older one. It loses an event and reads the
/// state, which drops its pages, then the newest page again. The reply to the older read arrives
/// after that: the client no longer holds its anchor, and drops it. An older read of the page it
/// holds now goes in front of it.
fn older_page_after_state() -> Sequence {
    let older = |position: u64, messages: Vec<Message>| {
        Reply::MessagesRead(MessagesRead {
            position: Uint64(position),
            channel_id: ch(),
            messages: list(messages),
            has_older: true,
            removed_bots: None,
        })
    };
    let read_before = |anchor: &str| {
        Command::ReadMessages(ReadMessages {
            channel_id: ch(),
            before: Some(MessageId(anchor.into())),
        })
    };
    let earlier = |id: &str, body: &str| message(id, bot_author(), body, MessageState::Complete);
    let state = |position: u64, bots: Vec<Bot>| {
        state_read(State {
            position,
            bots,
            unread: 0,
            read_up_to: "m_1",
            last: asked(),
            requests: vec![],
            away: None,
        })
    };
    let bento_bot = || bot("bot_bento", "Bento", BotActivity::Idle);
    let steps = vec![
        step("connect"),
        send("hello-1", hello()),
        reply("hello-1", welcome()),
        send("state-1", Command::ReadState),
        reply("state-1", state(400, vec![bento_bot()])),
        send("page-1", newest_page()),
        reply(
            "page-1",
            page(400, vec![earlier("m_0", "Good morning"), asked()]),
        ),
        send("older-1", read_before("m_0")),
        // A bot the client does not hold: it lost an event, and reads the state again.
        receive(401, activity("bot_lola", BotActivity::Thinking)),
        send("state-2", Command::ReadState),
        reply(
            "state-2",
            state(
                401,
                vec![bento_bot(), bot("bot_lola", "Lola", BotActivity::Thinking)],
            ),
        ),
        send("page-2", newest_page()),
        reply("page-2", page(401, vec![asked()])),
        // The older read's reply arrives last. The client holds m_1 alone, not m_0: it drops it.
        reply(
            "older-1",
            older(401, vec![earlier("m_minus_1", "Yesterday's notes")]),
        ),
        // An older read of the page it holds now goes in front of it.
        send("older-2", read_before("m_1")),
        reply("older-2", older(401, vec![earlier("m_0", "Good morning")])),
    ];
    let held = |id: &str, text: &str| json!({ "messageId": id, "text": text, "state": "complete", "failure": null });
    let expected = json!({
        "clientId": "client_web_1",
        "position": "401",
        "ignored": 0,
        "stale": [],
        "bots": { "bot_bento": "idle", "bot_lola": "thinking" },
        "channels": {
            "ch_bento": {
                "unread": 0,
                "readUpTo": "m_1",
                "lastMessageId": "m_1",
                "page": [held("m_0", "Good morning"), held("m_1", "Can you fix the HEIC test?")],
                "ended": null,
            },
        },
        "requests": [],
        "spaceFull": false,
        "liveness": { "pings": 0, "givenUp": 0 },
        "away": null,
        "devices": null,
        "links": {},
        "removedBots": null,
        "notices": {},
        "update": null,
        "made": {},
        "commands": {
            id("hello-1").0: "answered",
            id("state-1").0: "answered",
            id("page-1").0: "answered",
            id("older-1").0: "answered",
            id("state-2").0: "answered",
            id("page-2").0: "answered",
            id("older-2").0: "answered",
        },
    });
    sequence(
        "older_page_after_state",
        "The newest page held, an older page asked, an event lost, the state read again, then the newest page; the older page's reply arrives last and is dropped, its anchor no longer held. An older page of what the client holds now goes in front of it.",
        steps,
        Some(expected),
    )
}

/// The space fills up while a bot writes: the client is told, and the message fails with its
/// reason. After a reload the state says the space is full and the page carries the reason. Then
/// there is room again.
fn failed_message() -> Sequence {
    let stopped = Message {
        failure: Some(FailureReason::SpaceFull),
        ..message("m_2", bot_author(), "Running", MessageState::Failed)
    };
    let bento_bot = |a| bot("bot_bento", "Bento", a);
    let state = |position: u64, a, unread, last, space_full| {
        let state = State {
            position,
            bots: vec![bento_bot(a)],
            unread,
            read_up_to: "m_1",
            last,
            requests: vec![],
            away: None,
        };
        state_read_with(state, space_full)
    };
    let full = |full| Event::SpaceFullChanged(SpaceFullChanged { full });
    let steps = vec![
        step("connect"),
        send("hello-1", hello()),
        reply("hello-1", welcome()),
        send("state-1", Command::ReadState),
        reply(
            "state-1",
            state(500, BotActivity::Working, 0, asked(), false),
        ),
        send("page-1", newest_page()),
        reply("page-1", page(500, vec![asked()])),
        receive(
            501,
            Event::MessageCreated(MessageCreated {
                message: writing("Running"),
            }),
        ),
        receive(502, full(true)),
        receive(
            503,
            Event::MessageFailed(MessageFailed {
                message_id: MessageId("m_2".into()),
                channel_id: ch(),
                length: 7,
                reason: Some(FailureReason::SpaceFull),
            }),
        ),
        receive(
            504,
            Event::ChannelPreviewChanged(ChannelPreviewChanged {
                channel_id: ch(),
                preview: preview(&stopped),
            }),
        ),
        receive(
            505,
            Event::UnreadChanged(UnreadChanged {
                channel_id: ch(),
                unread: 1,
                read_up_to: Some(MessageId("m_1".into())),
            }),
        ),
        receive(506, activity("bot_bento", BotActivity::Error)),
        step("disconnect"),
        step("connect"),
        send("hello-2", hello()),
        reply("hello-2", welcome()),
        send("state-2", Command::ReadState),
        reply(
            "state-2",
            state(506, BotActivity::Error, 1, stopped.clone(), true),
        ),
        send("page-2", newest_page()),
        reply("page-2", page(506, vec![asked(), stopped])),
        receive(507, full(false)),
    ];
    let expected = json!({
        "clientId": "client_web_1",
        "position": "507",
        "ignored": 0,
        "stale": [],
        "bots": { "bot_bento": "error" },
        "channels": {
            "ch_bento": {
                "unread": 1,
                "readUpTo": "m_1",
                "lastMessageId": "m_2",
                "page": [
                    { "messageId": "m_1", "text": "Can you fix the HEIC test?", "state": "complete", "failure": null },
                    { "messageId": "m_2", "text": "Running", "state": "failed", "failure": "spaceFull" },
                ],
                "ended": null,
            },
        },
        "requests": [],
        "spaceFull": false,
        "liveness": { "pings": 0, "givenUp": 0 },
        "away": null,
        "devices": null,
        "links": {},
        "removedBots": null,
        "notices": {},
        "update": null,
        "made": {},
        "commands": {
            id("hello-1").0: "answered",
            id("state-1").0: "answered",
            id("page-1").0: "answered",
            id("hello-2").0: "answered",
            id("state-2").0: "answered",
            id("page-2").0: "answered",
        },
    });
    sequence(
        "failed_message",
        "The space fills up while a bot writes: the client is told, and the message fails with its reason. After a reload the state and the page still say both. Then the space has room again.",
        steps,
        Some(expected),
    )
}

/// Two requests asked after the same message, the one asked last ended first; then a reload. The
/// page of ended requests puts both back where they were, and an older page brings one opened
/// under version 2, whose kind and place the service does not know.
fn request_place() -> Sequence {
    let first = run_command("req_run", 44, Some("m_1"));
    let second = run_command("req_push", 45, Some("m_1"));
    let old = RequestSummary {
        kind: None,
        place: None,
        ..run_command("req_old", 10, None)
    };
    let by_phone = Resolution::Client(ClientAnswer {
        client_id: ClientId("client_phone_1".into()),
        answer: RequestAnswer::ApproveOnce,
    });
    let opened = |request: &RequestSummary| {
        Event::BotRequestOpened(BotRequestOpened {
            request: request.clone(),
        })
    };
    let resolved = |request: &RequestSummary, resolution: Resolution| {
        Event::BotRequestResolved(BotRequestResolved {
            request_id: request.request_id.clone(),
            channel_id: ch(),
            resolution,
        })
    };
    let ended = |request: &RequestSummary, resolution: Resolution| EndedRequest {
        request: request.clone(),
        resolution,
    };
    let read_ended = |before: Option<&RequestSummary>| {
        Command::ReadEndedRequests(ReadEndedRequests {
            channel_id: ch(),
            before: before.map(|r| r.request_id.clone()),
        })
    };
    let ended_read = |position: u64, requests: Vec<EndedRequest>, has_older: bool| {
        Reply::EndedRequestsRead(EndedRequestsRead {
            position: Uint64(position),
            channel_id: ch(),
            requests: list(requests),
            has_older,
            removed_bots: None,
        })
    };
    let done = || Message {
        command_id: Some(id("post-2")),
        ..message("m_2", asked().author, "Go ahead", MessageState::Complete)
    };
    let state = |position: u64, last: Message| {
        state_read(State {
            position,
            bots: vec![bot("bot_bento", "Bento", BotActivity::Idle)],
            unread: 0,
            read_up_to: "m_1",
            last,
            requests: vec![],
            away: None,
        })
    };
    let steps = vec![
        step("connect"),
        send("hello-1", hello()),
        reply("hello-1", welcome()),
        send("state-1", Command::ReadState),
        reply("state-1", state(600, asked())),
        send("page-1", newest_page()),
        send("ended-1", read_ended(None)),
        reply("page-1", page(600, vec![asked()])),
        reply(
            "ended-1",
            ended_read(600, vec![ended(&old, Resolution::Expired)], false),
        ),
        receive(601, opened(&first)),
        receive(602, opened(&second)),
        receive(603, resolved(&second, Resolution::Withdrawn)),
        receive(
            604,
            Event::MessageCreated(MessageCreated { message: done() }),
        ),
        receive(
            605,
            Event::ChannelPreviewChanged(ChannelPreviewChanged {
                channel_id: ch(),
                preview: preview(&done()),
            }),
        ),
        receive(606, resolved(&first, by_phone.clone())),
        step("disconnect"),
        step("connect"),
        send("hello-2", hello()),
        reply("hello-2", welcome()),
        send("state-2", Command::ReadState),
        reply("state-2", state(606, done())),
        send("page-2", newest_page()),
        send("ended-2", read_ended(None)),
        reply("page-2", page(606, vec![asked(), done()])),
        reply(
            "ended-2",
            ended_read(
                606,
                vec![
                    ended(&first, by_phone),
                    ended(&second, Resolution::Withdrawn),
                ],
                true,
            ),
        ),
        send("ended-3", read_ended(Some(&first))),
        reply(
            "ended-3",
            ended_read(606, vec![ended(&old, Resolution::Expired)], false),
        ),
    ];
    let held = |id: &str, text: &str| json!({ "messageId": id, "text": text, "state": "complete", "failure": null });
    let line = |id: &str, resolution: &str| json!({ "requestId": id, "kind": "runCommand", "place": { "after": "m_1" }, "resolution": resolution });
    let expected = json!({
        "clientId": "client_web_1",
        "position": "606",
        "ignored": 0,
        "stale": [],
        "bots": { "bot_bento": "idle" },
        "channels": {
            "ch_bento": {
                "unread": 0,
                "readUpTo": "m_1",
                "lastMessageId": "m_2",
                "page": [held("m_1", "Can you fix the HEIC test?"), held("m_2", "Go ahead")],
                "ended": [
                    { "requestId": "req_old", "kind": null, "place": null, "resolution": "expired" },
                    line("req_run", "client"),
                    line("req_push", "withdrawn"),
                ],
            },
        },
        "requests": [],
        "spaceFull": false,
        "liveness": { "pings": 0, "givenUp": 0 },
        "away": null,
        "devices": null,
        "links": {},
        "removedBots": null,
        "notices": {},
        "update": null,
        "made": {},
        "commands": {
            id("hello-1").0: "answered",
            id("state-1").0: "answered",
            id("page-1").0: "answered",
            id("ended-1").0: "answered",
            id("hello-2").0: "answered",
            id("state-2").0: "answered",
            id("page-2").0: "answered",
            id("ended-2").0: "answered",
            id("ended-3").0: "answered",
        },
    });
    sequence(
        "request_place",
        "Two requests asked after one message end, the later one first, and the owner writes in between. After a reload the page of ended requests puts both back where they were, in the order they were asked, and an older page goes in front of them.",
        steps,
        Some(expected),
    )
}

/// Two requests end that were opened before the page of ended requests the client holds, whose
/// `hasOlder` says that there are older ones. Neither enters the page: in front of it, it would
/// be the `before` of the next read, which then skips what lies between. The first one comes with
/// the older page. The last one waits for the page after that, which this run does not read.
fn ended_older_than_page() -> Sequence {
    let asked_at = |id: &str, minute: u32| run_command(id, minute, Some("m_1"));
    let earliest = asked_at("req_earliest", 41);
    let early = asked_at("req_early", 42);
    let between = asked_at("req_between", 43);
    let late = asked_at("req_late", 44);
    let latest = asked_at("req_latest", 45);
    let ended = |request: &RequestSummary, resolution: Resolution| EndedRequest {
        request: request.clone(),
        resolution,
    };
    let withdrawn = |request: &RequestSummary| {
        Event::BotRequestResolved(BotRequestResolved {
            request_id: request.request_id.clone(),
            channel_id: ch(),
            resolution: Resolution::Withdrawn,
        })
    };
    let read_ended = |before: Option<&RequestSummary>| {
        Command::ReadEndedRequests(ReadEndedRequests {
            channel_id: ch(),
            before: before.map(|r| r.request_id.clone()),
        })
    };
    let ended_read = |position: u64, requests: Vec<EndedRequest>| {
        Reply::EndedRequestsRead(EndedRequestsRead {
            position: Uint64(position),
            channel_id: ch(),
            requests: list(requests),
            has_older: true,
            removed_bots: None,
        })
    };
    let state = state_read(State {
        position: 800,
        bots: vec![bot("bot_bento", "Bento", BotActivity::Idle)],
        unread: 0,
        read_up_to: "m_1",
        last: asked(),
        requests: vec![earliest.clone(), early.clone()],
        away: None,
    });
    let steps = vec![
        step("connect"),
        send("hello-1", hello()),
        reply("hello-1", welcome()),
        send("state-1", Command::ReadState),
        reply("state-1", state),
        send("page-1", newest_page()),
        reply("page-1", page(800, vec![asked()])),
        send("ended-1", read_ended(None)),
        reply(
            "ended-1",
            ended_read(
                800,
                vec![
                    ended(&late, Resolution::Expired),
                    ended(&latest, Resolution::Expired),
                ],
            ),
        ),
        receive(801, withdrawn(&early)),
        send("ended-2", read_ended(Some(&late))),
        reply(
            "ended-2",
            ended_read(
                801,
                vec![
                    ended(&early, Resolution::Withdrawn),
                    ended(&between, Resolution::Expired),
                ],
            ),
        ),
        receive(802, withdrawn(&earliest)),
    ];
    let line = |id: &str, resolution: &str| json!({ "requestId": id, "kind": "runCommand", "place": { "after": "m_1" }, "resolution": resolution });
    let expected = json!({
        "clientId": "client_web_1",
        "position": "802",
        "ignored": 0,
        "stale": [],
        "bots": { "bot_bento": "idle" },
        "channels": {
            "ch_bento": {
                "unread": 0,
                "readUpTo": "m_1",
                "lastMessageId": "m_1",
                "page": [{ "messageId": "m_1", "text": "Can you fix the HEIC test?", "state": "complete", "failure": null }],
                "ended": [
                    line("req_early", "withdrawn"),
                    line("req_between", "expired"),
                    line("req_late", "expired"),
                    line("req_latest", "expired"),
                ],
            },
        },
        "requests": [],
        "spaceFull": false,
        "liveness": { "pings": 0, "givenUp": 0 },
        "away": null,
        "devices": null,
        "links": {},
        "removedBots": null,
        "notices": {},
        "update": null,
        "made": {},
        "commands": {
            id("hello-1").0: "answered",
            id("state-1").0: "answered",
            id("page-1").0: "answered",
            id("ended-1").0: "answered",
            id("ended-2").0: "answered",
        },
    });
    sequence(
        "ended_older_than_page",
        "Two requests end that were opened before the oldest ended one held, while the page says that older ones exist. Neither enters the page: the first comes with the older page, in its place, and the last waits for a page this run does not read.",
        steps,
        Some(expected),
    )
}

/// The service goes silent. The client pings when nothing arrived for `PING_AFTER_MS`, not a
/// millisecond before; an answer starts the wait again, and so does any other frame. When nothing
/// answers a ping for `GIVE_UP_AFTER_MS`, it gives the connection up and connects again. On the
/// next connection it waits twice as long, until a ping is answered within `GIVE_UP_AFTER_MS`.
fn silent_peer() -> Sequence {
    let state = |position: u64, a| {
        state_read(State {
            position,
            bots: vec![bot("bot_bento", "Bento", a)],
            unread: 0,
            read_up_to: "m_1",
            last: asked(),
            requests: vec![],
            away: None,
        })
    };
    let steps = vec![
        step("connect"),
        send("hello-1", hello()),
        reply("hello-1", welcome()),
        send("state-1", Command::ReadState),
        reply("state-1", state(700, BotActivity::Idle)),
        silence(PING_AFTER_MS - 1),
        receive(701, activity("bot_bento", BotActivity::Working)),
        silence(PING_AFTER_MS),
        send("ping-1", Command::Ping),
        silence(GIVE_UP_AFTER_MS - 1),
        reply("ping-1", accepted(false)),
        silence(PING_AFTER_MS),
        send("ping-2", Command::Ping),
        // Not the answer, and as good as one.
        receive(702, activity("bot_bento", BotActivity::Writing)),
        reply("ping-2", accepted(false)),
        silence(PING_AFTER_MS),
        send("ping-3", Command::Ping),
        silence(GIVE_UP_AFTER_MS),
        step("disconnect"),
        step("connect"),
        send("hello-2", hello()),
        reply("hello-2", welcome()),
        send("state-2", Command::ReadState),
        reply("state-2", state(710, BotActivity::Done)),
        silence(PING_AFTER_MS),
        send("ping-4", Command::Ping),
        silence(2 * GIVE_UP_AFTER_MS - 1),
        reply("ping-4", accepted(false)),
        silence(PING_AFTER_MS),
        send("ping-5", Command::Ping),
        silence(2 * GIVE_UP_AFTER_MS - 1),
        reply("ping-5", accepted(false)),
        silence(PING_AFTER_MS),
        send("ping-6", Command::Ping),
        silence(GIVE_UP_AFTER_MS - 1),
        reply("ping-6", accepted(false)),
        silence(PING_AFTER_MS),
        send("ping-7", Command::Ping),
        silence(GIVE_UP_AFTER_MS),
        step("disconnect"),
    ];
    let expected = json!({
        "clientId": "client_web_1",
        "position": "710",
        "ignored": 0,
        "stale": [],
        "bots": { "bot_bento": "done" },
        "channels": {
            "ch_bento": { "unread": 0, "readUpTo": "m_1", "lastMessageId": "m_1", "page": null, "ended": null },
        },
        "requests": [],
        "spaceFull": false,
        "liveness": { "pings": 7, "givenUp": 2 },
        "away": null,
        "devices": null,
        "links": {},
        "removedBots": null,
        "notices": {},
        "update": null,
        "made": {},
        "commands": {
            id("hello-1").0: "answered",
            id("state-1").0: "answered",
            id("ping-1").0: "accepted",
            id("ping-2").0: "accepted",
            id("hello-2").0: "answered",
            id("state-2").0: "answered",
            id("ping-4").0: "accepted",
            id("ping-5").0: "accepted",
            id("ping-6").0: "accepted",
        },
    });
    sequence(
        "silent_peer",
        "The service goes silent. The client pings after the contract's wait, takes any frame as a sign of life, and gives the connection up when nothing answers a ping in time. On the next connection it waits twice as long, through two late answers, until one comes within the first wait.",
        steps,
        Some(expected),
    )
}

/// The owner's laptop makes a link and a phone comes in by it. The phone makes one of its own,
/// which the laptop hears end and does not know, and a tablet comes in by that. The laptop
/// dismisses both notices, and leaves a second link open across a lost connection. Then it removes
/// the phone, and the tablet stays and passes to the laptop.
fn device_chain() -> Sequence {
    let time = |clock: &str| Timestamp(format!("2026-12-21T{clock}Z"));
    let autumn = |rest: &str| Timestamp(format!("2026-09-{rest}Z"));
    let client = |id: &str| ClientId(id.into());
    let link = |id: &str| DeviceLinkId(id.into());
    let laptop = Device {
        client_id: client("client_web_1"),
        name: text("Firefox on Linux"),
        added_at: autumn("01T07:00:00"),
        last_seen_at: time("07:40:00"),
        way: DeviceWay::ThisComputer,
        noticed: true,
        added_by: None,
        author_removed: None,
    };
    // A second branch, as it was when the phone goes. Its desktop is not used, and is forgotten:
    // the frames of this run are of 07:45 on 21 December, 90 days and more than an hour after it was
    // last seen, and that is written at most once an hour.
    let desktop = Device {
        client_id: client("client_desktop"),
        name: text("Chrome on Windows"),
        added_at: autumn("01T07:10:00"),
        last_seen_at: autumn("22T06:40:00"),
        way: DeviceWay::Network,
        noticed: true,
        added_by: Some(client("client_web_1")),
        author_removed: None,
    };
    let reader = |author: &str| Device {
        client_id: client("client_reader"),
        name: text("Firefox on Android"),
        added_at: autumn("02T09:00:00"),
        last_seen_at: time("06:30:00"),
        way: DeviceWay::Network,
        noticed: true,
        added_by: Some(client(author)),
        author_removed: None,
    };
    let phone = |noticed| Device {
        client_id: client("client_phone"),
        name: text("Safari on iPhone"),
        added_at: time("07:45:00"),
        last_seen_at: time("07:45:00"),
        way: DeviceWay::Network,
        noticed,
        added_by: Some(client("client_web_1")),
        author_removed: None,
    };
    let tablet = |noticed, author: &str| Device {
        client_id: client("client_tablet"),
        name: text("Chrome on Android"),
        added_at: time("07:45:00"),
        last_seen_at: time("07:45:00"),
        way: DeviceWay::Network,
        noticed,
        added_by: Some(client(author)),
        author_removed: None,
    };
    let state = |position, devices, open: Option<&str>| {
        let read = state_read(State {
            position,
            bots: vec![bot("bot_bento", "Bento", BotActivity::Idle)],
            unread: 0,
            read_up_to: "m_1",
            last: asked(),
            requests: vec![],
            away: None,
        });
        let Reply::StateRead(read) = read else {
            panic!("a state read is one");
        };
        Reply::StateRead(StateRead {
            devices: Some(list(devices)),
            open_link_id: open.map(link),
            ..read
        })
    };
    let by_phone = |noticed| tablet(noticed, "client_phone");
    let by_laptop = tablet(true, "client_web_1");
    let old = [laptop.clone(), desktop, reader("client_desktop")];
    // The list with the devices added since.
    let with = |added: &[Device]| [&old[..], added].concat();
    let devices = |devices| {
        Event::DevicesChanged(DevicesChanged {
            devices: list(devices),
        })
    };
    let made = |id: &str, letter: &str| {
        Reply::DeviceLinkMade(DeviceLinkMade {
            link_id: link(id),
            code: DeviceLinkCode(letter.repeat(bounds::DEVICE_LINK_CODE_LENGTH)),
            ends_at: time("07:50:00"),
            address: Some(text("https://lab.example.ts.net")),
        })
    };
    let over = |id: &str, ending| {
        Event::DeviceLinkEnded(DeviceLinkEnded {
            link_id: link(id),
            ending,
        })
    };
    let used = |id: &str| {
        DeviceLinkEnding::Used(UsedLink {
            client_id: client(id),
        })
    };
    let notice = |id: &str| {
        Command::NoticeDevice(NoticeDevice {
            client_id: client(id),
        })
    };
    let remove = || {
        Command::RemoveDevice(RemoveDevice {
            client_id: client("client_phone"),
        })
    };
    let steps = vec![
        step("connect"),
        send("hello-1", hello()),
        reply("hello-1", welcome()),
        send("state-1", Command::ReadState),
        reply("state-1", state(800, with(&[]), None)),
        send("make-1", Command::MakeDeviceLink),
        reply("make-1", made("link_1", "C")),
        receive(801, devices(with(&[phone(false)]))),
        receive(802, over("link_1", used("client_phone"))),
        send("notice-1", notice("client_phone")),
        reply("notice-1", accepted(false)),
        receive(803, devices(with(&[phone(true)]))),
        send("make-2", Command::MakeDeviceLink),
        reply("make-2", made("link_2", "D")),
        // The phone makes a link of its own, which ends this one.
        receive(804, over("link_2", DeviceLinkEnding::Replaced)),
        receive(805, devices(with(&[phone(true), by_phone(false)]))),
        receive(806, over("link_3", used("client_tablet"))),
        send("notice-2", notice("client_tablet")),
        reply("notice-2", accepted(false)),
        receive(807, devices(with(&[phone(true), by_phone(true)]))),
        send("make-3", Command::MakeDeviceLink),
        reply("make-3", made("link_4", "E")),
        step("disconnect"),
        step("connect"),
        send("hello-2", hello()),
        reply("hello-2", welcome()),
        send("state-2", Command::ReadState),
        reply(
            "state-2",
            state(808, with(&[phone(true), by_phone(true)]), Some("link_4")),
        ),
        send(
            "end-1",
            Command::EndDeviceLink(EndDeviceLink {
                link_id: link("link_4"),
            }),
        ),
        reply("end-1", accepted(false)),
        receive(809, over("link_4", DeviceLinkEnding::Cancelled)),
        send("make-4", Command::MakeDeviceLink),
        reply("make-4", made("link_5", "F")),
        // The service starts again, and the link it held in memory is gone.
        step("disconnect"),
        step("connect"),
        send("hello-3", hello()),
        reply("hello-3", welcome()),
        send("state-3", Command::ReadState),
        reply(
            "state-3",
            state(809, with(&[phone(true), by_phone(true)]), None),
        ),
        send("remove-1", remove()),
        reply(
            "remove-1",
            Reply::DevicesRemoved(DevicesRemoved {
                client_ids: list(vec![client("client_phone")]),
            }),
        ),
        // What the phone authorised passes to its own author.
        receive(810, devices(with(std::slice::from_ref(&by_laptop)))),
        send("remove-2", remove()),
        reply("remove-2", accepted(true)),
        // The desktop was not used for 90 days. What it authorised passes to its own author too.
        receive(
            811,
            devices(vec![laptop, reader("client_web_1"), by_laptop]),
        ),
    ];
    let left = json!([
        {
            "clientId": "client_web_1",
            "name": "Firefox on Linux",
            "addedAt": "2026-09-01T07:00:00Z",
            "lastSeenAt": "2026-12-21T07:40:00Z",
            "way": "thisComputer",
            "noticed": true,
        },
        {
            "clientId": "client_reader",
            "name": "Firefox on Android",
            "addedAt": "2026-09-02T09:00:00Z",
            "lastSeenAt": "2026-12-21T06:30:00Z",
            "way": "network",
            "noticed": true,
            "addedBy": "client_web_1",
        },
        {
            "clientId": "client_tablet",
            "name": "Chrome on Android",
            "addedAt": "2026-12-21T07:45:00Z",
            "lastSeenAt": "2026-12-21T07:45:00Z",
            "way": "network",
            "noticed": true,
            "addedBy": "client_web_1",
        },
    ]);
    let commands = json!({
        id("hello-1").0: "answered",
        id("state-1").0: "answered",
        id("make-1").0: "answered",
        id("notice-1").0: "accepted",
        id("make-2").0: "answered",
        id("notice-2").0: "accepted",
        id("make-3").0: "answered",
        id("hello-2").0: "answered",
        id("state-2").0: "answered",
        id("end-1").0: "accepted",
        id("make-4").0: "answered",
        id("hello-3").0: "answered",
        id("state-3").0: "answered",
        id("remove-1").0: "answered",
        id("remove-2").0: "alreadyApplied",
    });
    let expected = json!({
        "clientId": "client_web_1",
        "position": "811",
        "ignored": 0,
        "stale": [],
        "bots": { "bot_bento": "idle" },
        "channels": {
            "ch_bento": { "unread": 0, "readUpTo": "m_1", "lastMessageId": "m_1", "page": null, "ended": null },
        },
        "requests": [],
        "spaceFull": false,
        "liveness": { "pings": 0, "givenUp": 0 },
        "away": null,
        "devices": left,
        "links": {
            "link_1": "used client_phone",
            "link_2": "replaced",
            "link_4": "cancelled",
            "link_5": "over",
        },
        "removedBots": null,
        "notices": {},
        "update": null,
        "made": {},
        "commands": commands,
    });
    sequence(
        "device_chain",
        "A device makes a link and a second one comes in by it. The second makes a link of its own, and a third comes in by that. The first dismisses their notices, loses its connection with a link open, ends that link, and loses another to a service that starts again. It removes the second, and the third stays and passes to the first. In another branch, a device is not used for 90 days and is forgotten, and the one it authorised passes to the first too.",
        steps,
        Some(expected),
    )
}

/// Where the bots of the runs below are.
fn lume() -> SpaceId {
    SpaceId("sp_lume".into())
}

/// A bot as a service of version 5 tells it.
fn app_bot(id: &str, name: &str, a: BotActivity) -> Bot {
    Bot {
        space_id: Some(lume()),
        paused: Some(false),
        made_in_file: Some(false),
        ..bot(id, name, a)
    }
}

fn conversation(id: &str, name: Option<&str>, bots: &[&str], last: Option<&Message>) -> Channel {
    Channel {
        channel_id: ChannelId(id.into()),
        name: name.map(text),
        bot_ids: list(bots.iter().map(|b| BotId((*b).into())).collect()),
        unread: 0,
        read_up_to: last.map(|m| m.message_id.clone()),
        last_message: last.map(preview),
        space_id: Some(lume()),
    }
}

/// The state of a service of version 5 that lets the owner make and remove bots.
fn state_of_bots(position: u64, bots: Vec<Bot>, channels: Vec<Channel>) -> StateRead {
    StateRead {
        position: Uint64(position),
        space: SpaceProfile { name: text("Lume") },
        owner: PersonId("p_owner".into()),
        had_bots: Some(!bots.is_empty()),
        bots: list(bots),
        channels: list(channels),
        requests: list(vec![]),
        away: None,
        space_full: Some(false),
        devices: None,
        open_link_id: None,
        spaces: Some(list(vec![Space {
            space_id: lume(),
            name: text("Lume"),
        }])),
        removed_bots: Some(list(vec![])),
        older_removed_bots: Some(false),
        removed_bot_notices: Some(list(vec![])),
        older_removed_bot_notices: Some(false),
        computer: Some(ComputerState::Reachable),
        abilities: Some(list(vec![Ability::MakeBots, Ability::RemoveBots])),
        update: None,
    }
}

/// The owner makes a first bot, and the connection drops before the answer. The state of the next
/// connection holds the bot already, but not that it is the one this command made. The client sends
/// the same envelope, and is told which bot to open: there is one bot, not two. A new command for
/// the same name is another bot, and is refused.
fn bot_made_again() -> Sequence {
    let make = Command::MakeBot(MakeBot {
        space_id: lume(),
        name: text("Pipa"),
        job: text("Invitations"),
        look: bot("bot_pipa", "Pipa", BotActivity::Idle).look,
        folder: FolderChoice::Fresh(FreshFolder {
            name: NewFolderName("convites".into()),
        }),
        acts: Acts::Directly,
        publishes: Publishes::AsksAlways,
        strength: Strength::Strongest,
        role: None,
    });
    let pipa = || app_bot("bot_pipa", "Pipa", BotActivity::Idle);
    let own = || conversation("ch_pipa", None, &["bot_pipa"], None);
    let steps = vec![
        step("connect"),
        send("hello-1", hello()),
        reply("hello-1", welcome()),
        send("state-1", Command::ReadState),
        reply(
            "state-1",
            Reply::StateRead(state_of_bots(900, vec![], vec![])),
        ),
        send("make-1", make.clone()),
        receive(901, Event::BotChanged(BotChanged { bot: pipa() })),
        receive(
            902,
            Event::ChannelChanged(ChannelChanged { channel: own() }),
        ),
        // The answer to make-1 is lost.
        step("disconnect"),
        step("connect"),
        send("hello-2", hello()),
        reply("hello-2", welcome()),
        send("state-2", Command::ReadState),
        reply(
            "state-2",
            Reply::StateRead(state_of_bots(902, vec![pipa()], vec![own()])),
        ),
        send("make-1", make.clone()),
        reply(
            "make-1",
            Reply::BotMade(BotMade {
                bot_id: BotId("bot_pipa".into()),
                channel_id: ChannelId("ch_pipa".into()),
                folder: FolderPath("FoldBots/convites".into()),
            }),
        ),
        send("make-2", make),
        reply(
            "make-2",
            Reply::CommandRejected(CommandRejected {
                reason: CommandRejection::NameTaken,
                folder_problem: None,
                bot_id: Some(BotId("bot_pipa".into())),
            }),
        ),
    ];
    let expected = json!({
        "clientId": "client_web_1",
        "position": "902",
        "ignored": 0,
        "stale": [],
        "bots": { "bot_pipa": "idle" },
        "channels": {
            "ch_pipa": { "unread": 0, "readUpTo": null, "lastMessageId": null, "page": null, "ended": null },
        },
        "requests": [],
        "spaceFull": false,
        "liveness": { "pings": 0, "givenUp": 0 },
        "away": null,
        "devices": null,
        "links": {},
        "removedBots": [],
        "notices": {},
        "update": null,
        "made": { id("make-1").0: "bot_pipa ch_pipa" },
        "commands": {
            id("hello-1").0: "answered",
            id("state-1").0: "answered",
            id("hello-2").0: "answered",
            id("state-2").0: "answered",
            id("make-1").0: "answered",
            id("make-2").0: "rejected nameTaken",
        },
    });
    sequence(
        "bot_made_again",
        "The owner makes a bot and the answer is lost. After the reload the client sends the same envelope and hears which bot it made: one bot, not two. A new command for the same name is refused.",
        steps,
        Some(expected),
    )
}

/// This device reads a bot's conversation while another removes the bot. Its open request ends, the
/// message it was writing fails, the bot and its conversation leave the lists, and the channel it
/// was in goes on without it. The older page asked before that arrives after it, and still goes in
/// front of what the client holds. The conversation takes no message, and a second removal finds the
/// bot removed. The page of the channel brings the name of the bot that left. Then a third device
/// dismisses the notice of its folder, and the page stays.
fn bot_removed_while_read() -> Sequence {
    let pipa = || {
        Author::Bot(BotAuthor {
            bot_id: BotId("bot_pipa".into()),
        })
    };
    let said = |channel: &str, id: &str, author: Author, body: &str, state: MessageState| Message {
        channel_id: ChannelId(channel.into()),
        ..message(id, author, body, state)
    };
    let own = |id: &str, author: Author, body: &str| {
        said("ch_pipa", id, author, body, MessageState::Complete)
    };
    let owner = || asked().author;
    let first = own("m_1", owner(), "Can you print the invitations?");
    let second = own("m_2", pipa(), "How many?");
    let third = own("m_3", owner(), "Forty");
    let fourth = said("ch_pipa", "m_4", pipa(), "Printing", MessageState::Writing);
    let stopped = Message {
        failure: Some(FailureReason::Stopped),
        state: MessageState::Failed,
        ..fourth.clone()
    };
    let in_team = said(
        "ch_team",
        "m_t1",
        pipa(),
        "The list is ready",
        MessageState::Complete,
    );
    let request = RequestSummary {
        bot_id: BotId("bot_pipa".into()),
        channel_id: ChannelId("ch_pipa".into()),
        ..run_command("req_print", 44, Some("m_3"))
    };
    let gone = |folder_notice| {
        Event::BotRemoved(BotRemoved {
            bot: removed_bot("Pipa", Some(&stopped), folder_notice),
        })
    };
    let read = |channel: &str, before: Option<&str>| {
        Command::ReadMessages(ReadMessages {
            channel_id: ChannelId(channel.into()),
            before: before.map(|m| MessageId(m.into())),
        })
    };
    let page = |channel: &str, messages: Vec<Message>, older: bool, by: Option<Vec<BotFace>>| {
        Reply::MessagesRead(MessagesRead {
            position: Uint64(1004),
            channel_id: ChannelId(channel.into()),
            messages: list(messages),
            has_older: older,
            removed_bots: by.map(list),
        })
    };
    let state = StateRead {
        requests: list(vec![request.clone()]),
        removed_bots: Some(list(vec![removed_bot("Gota", None, None)])),
        older_removed_bots: Some(true),
        ..state_of_bots(
            1000,
            vec![
                app_bot("bot_bento", "Bento", BotActivity::Idle),
                app_bot("bot_pipa", "Pipa", BotActivity::AwaitingApproval),
            ],
            vec![
                conversation("ch_pipa", None, &["bot_pipa"], Some(&third)),
                conversation(
                    "ch_team",
                    Some("Equipe"),
                    &["bot_bento", "bot_pipa"],
                    Some(&in_team),
                ),
            ],
        )
    };
    let newest = Reply::MessagesRead(MessagesRead {
        position: Uint64(1000),
        channel_id: ChannelId("ch_pipa".into()),
        messages: list(vec![third.clone(), fourth.clone()]),
        has_older: true,
        removed_bots: None,
    });
    let steps = vec![
        step("connect"),
        send("hello-1", hello()),
        reply("hello-1", welcome()),
        send("state-1", Command::ReadState),
        reply("state-1", Reply::StateRead(state)),
        send("page-1", read("ch_pipa", None)),
        reply("page-1", newest),
        send("older-1", read("ch_pipa", Some("m_3"))),
        receive(
            1001,
            Event::BotRequestResolved(BotRequestResolved {
                request_id: request.request_id.clone(),
                channel_id: ChannelId("ch_pipa".into()),
                resolution: Resolution::TaskCancelled,
            }),
        ),
        receive(
            1002,
            Event::MessageFailed(MessageFailed {
                message_id: fourth.message_id.clone(),
                channel_id: ChannelId("ch_pipa".into()),
                length: 8,
                reason: Some(FailureReason::Stopped),
            }),
        ),
        receive(
            1003,
            gone(Some(notice("notice_1", "client_phone_1", "festa", 0))),
        ),
        receive(
            1004,
            Event::ChannelChanged(ChannelChanged {
                channel: conversation("ch_team", Some("Equipe"), &["bot_bento"], Some(&in_team)),
            }),
        ),
        // Asked while the bot was there.
        reply("older-1", page("ch_pipa", vec![first, second], false, None)),
        send(
            "post-1",
            Command::PostMessage(PostMessage {
                channel_id: ChannelId("ch_pipa".into()),
                text: text("Fifty, in fact"),
                attachments: list(vec![]),
                to: None,
            }),
        ),
        reply("post-1", rejected(CommandRejection::NotFound)),
        send(
            "remove-1",
            Command::RemoveBot(RemoveBot {
                bot_id: BotId("bot_pipa".into()),
            }),
        ),
        reply("remove-1", accepted(true)),
        send("team-1", read("ch_team", None)),
        reply(
            "team-1",
            page("ch_team", vec![in_team], false, Some(vec![face("Pipa")])),
        ),
        send(
            "removed-1",
            Command::ReadRemovedBots(ReadRemovedBots {
                before: Some(BotId("bot_gota".into())),
            }),
        ),
        reply(
            "removed-1",
            Reply::RemovedBotsRead(RemovedBotsRead {
                position: Uint64(1004),
                removed_bots: list(vec![removed_bot("Fofa", None, None)]),
                has_older: false,
            }),
        ),
        receive(1005, gone(None)),
    ];
    let held = |id: &str, text: &str| json!({ "messageId": id, "text": text, "state": "complete", "failure": null });
    let expected = json!({
        "clientId": "client_web_1",
        "position": "1005",
        "ignored": 0,
        "stale": [],
        "bots": { "bot_bento": "idle" },
        "channels": {
            "ch_team": {
                "unread": 0,
                "readUpTo": "m_t1",
                "lastMessageId": "m_t1",
                "page": [held("m_t1", "The list is ready")],
                "ended": null,
            },
        },
        "requests": [],
        "spaceFull": false,
        "liveness": { "pings": 0, "givenUp": 0 },
        "away": null,
        "devices": null,
        "links": {},
        "removedBots": [
            { "botId": "bot_fofa", "channelId": "ch_fofa", "notice": null, "page": null },
            { "botId": "bot_gota", "channelId": "ch_gota", "notice": null, "page": null },
            {
                "botId": "bot_pipa",
                "channelId": "ch_pipa",
                "notice": null,
                "page": [
                    held("m_1", "Can you print the invitations?"),
                    held("m_2", "How many?"),
                    held("m_3", "Forty"),
                    { "messageId": "m_4", "text": "Printing", "state": "failed", "failure": "stopped" },
                ],
            },
        ],
        "notices": {},
        "update": null,
        "made": {},
        "commands": {
            id("hello-1").0: "answered",
            id("state-1").0: "answered",
            id("page-1").0: "answered",
            id("older-1").0: "answered",
            id("post-1").0: "rejected notFound",
            id("remove-1").0: "alreadyApplied",
            id("team-1").0: "answered",
            id("removed-1").0: "answered",
        },
    });
    sequence(
        "bot_removed_while_read",
        "Another device removes a bot while this one reads its conversation. The bot leaves the lists, the older page asked before still lands in the conversation, which takes no message, and a second removal finds the bot removed. A bot removed earlier comes with an older page, and a dismissed notice changes nothing else.",
        steps,
        Some(expected),
    )
}

fn notice(id: &str, by: &str, folder: &str, waiting: u32) -> FolderNotice {
    FolderNotice {
        notice_id: FolderNoticeId(id.into()),
        client_id: ClientId(by.into()),
        device_name: text(match by {
            "client_web_1" => "Chrome on Linux",
            _ => "Safari on iPhone",
        }),
        folder_name: FolderName(folder.into()),
        at: Timestamp("2026-12-20T18:00:00Z".into()),
        waiting,
    }
}

fn removed_bot(
    name: &str,
    last: Option<&Message>,
    folder_notice: Option<FolderNotice>,
) -> RemovedBot {
    let low = name.to_lowercase();
    let bot = bot(&format!("bot_{low}"), name, BotActivity::Idle);
    RemovedBot {
        bot_id: bot.bot_id,
        name: bot.name,
        job: None,
        look: bot.look,
        space_id: lume(),
        channel_id: ChannelId(format!("ch_{low}")),
        removed_at: Timestamp("2026-12-21T07:45:00Z".into()),
        last_message: last.map(preview),
        folder_notice,
    }
}

fn face(name: &str) -> BotFace {
    let bot = removed_bot(name, None, None);
    BotFace {
        bot_id: bot.bot_id,
        name: bot.name,
        job: None,
        look: bot.look,
    }
}

fn notice_bots(notices: &[(&str, &str)]) -> Command {
    let seen = |(bot, notice): &(&str, &str)| SeenNotice {
        bot_id: BotId((*bot).into()),
        notice_id: FolderNoticeId((*notice).into()),
    };
    Command::NoticeBots(NoticeBots {
        notices: list(notices.iter().map(seen).collect()),
    })
}

/// A phone puts a bot in a folder that exists, and the owner dismisses the notice here as the
/// connection drops. Before the dismissal arrives, the phone puts the bot in another folder. The
/// state still shows the first notice, with one waiting. The dismissal goes again and takes the first
/// away, which brings the second: the owner sees it, though the dismissal came after the bot moved. The
/// same notice dismissed once more changes nothing. Then this device puts another bot in a folder
/// that exists. It shows no notice of its own, and cannot dismiss it: the command that names it beside
/// the one of the phone dismisses neither. The phone then moves that bot too. This device still has its
/// own notice as the one shown, with one waiting, and reads them all to learn of the other folder.
fn notice_seen_late() -> Sequence {
    let phone = "client_phone_1";
    let pipa = |folder_notice| Bot {
        folder_notice: Some(folder_notice),
        ..app_bot("bot_pipa", "Pipa", BotActivity::Idle)
    };
    let gota = |folder_notice| Bot {
        folder_notice,
        ..app_bot("bot_gota", "Gota", BotActivity::Idle)
    };
    let first = |waiting| notice("notice_1", phone, "cartazes", waiting);
    let second = || notice("notice_2", phone, "contas", 0);
    let own_first = || notice("notice_3", "client_web_1", "festa", 1);
    let state = |position, notice| {
        Reply::StateRead(StateRead {
            abilities: Some(list(vec![
                Ability::MakeBots,
                Ability::ExistingFolders,
                Ability::EditBots,
                Ability::ChangeFolder,
            ])),
            ..state_of_bots(
                position,
                vec![pipa(notice), gota(None)],
                vec![
                    conversation("ch_pipa", None, &["bot_pipa"], None),
                    conversation("ch_gota", None, &["bot_gota"], None),
                ],
            )
        })
    };
    let saw_first = notice_bots(&[("bot_pipa", "notice_1")]);
    let steps = vec![
        step("connect"),
        send("hello-1", hello()),
        reply("hello-1", welcome()),
        send("state-1", Command::ReadState),
        reply("state-1", state(1100, first(0))),
        // It does not arrive.
        send("notice-1", saw_first.clone()),
        step("disconnect"),
        step("connect"),
        send("hello-2", hello()),
        reply("hello-2", welcome()),
        send("state-2", Command::ReadState),
        reply("state-2", state(1101, first(1))),
        // Not the newer one, which would hide it.
        holds(json!({ "notices": {
            "bot_pipa": { "noticeId": "notice_1", "folder": "cartazes", "waiting": 1, "behind": null },
        } })),
        send("notice-1", saw_first.clone()),
        receive(
            1102,
            Event::BotChanged(BotChanged {
                bot: pipa(second()),
            }),
        ),
        reply("notice-1", accepted(false)),
        send("notice-2", saw_first),
        reply("notice-2", accepted(true)),
        send(
            "edit-1",
            Command::EditBot(EditBot {
                bot_id: BotId("bot_gota".into()),
                name: None,
                job: None,
                look: None,
                folder: Some(FolderChoice::Use(UseFolder {
                    path: FolderPath("Projetos/festa".into()),
                })),
                acts: None,
                publishes: None,
                strength: None,
            }),
        ),
        receive(
            1103,
            Event::BotChanged(BotChanged {
                bot: gota(Some(notice("notice_3", "client_web_1", "festa", 0))),
            }),
        ),
        reply("edit-1", accepted(false)),
        send(
            "notice-3",
            notice_bots(&[("bot_pipa", "notice_2"), ("bot_gota", "notice_3")]),
        ),
        reply("notice-3", rejected(CommandRejection::Invalid)),
        receive(
            1104,
            Event::BotChanged(BotChanged {
                bot: gota(Some(own_first())),
            }),
        ),
        holds(json!({ "notices": {
            "bot_gota": { "noticeId": "notice_3", "folder": "festa", "waiting": 1, "behind": null },
            "bot_pipa": { "noticeId": "notice_2", "folder": "contas", "waiting": 0, "behind": null },
        } })),
        send(
            "behind-1",
            Command::ReadFolderNotices(ReadFolderNotices {
                bot_id: BotId("bot_gota".into()),
            }),
        ),
        reply(
            "behind-1",
            Reply::FolderNoticesRead(FolderNoticesRead {
                bot_id: BotId("bot_gota".into()),
                notices: list(vec![own_first(), notice("notice_4", phone, "fotos", 0)]),
            }),
        ),
    ];
    let own = json!({ "unread": 0, "readUpTo": null, "lastMessageId": null, "page": null, "ended": null });
    let expected = json!({
        "clientId": "client_web_1",
        "position": "1104",
        "ignored": 0,
        "stale": [],
        "bots": { "bot_gota": "idle", "bot_pipa": "idle" },
        "channels": { "ch_gota": own, "ch_pipa": own },
        "requests": [],
        "spaceFull": false,
        "liveness": { "pings": 0, "givenUp": 0 },
        "away": null,
        "devices": null,
        "links": {},
        "removedBots": [],
        "notices": {
            "bot_gota": { "noticeId": "notice_3", "folder": "festa", "waiting": 1, "behind": ["fotos"] },
            "bot_pipa": { "noticeId": "notice_2", "folder": "contas", "waiting": 0, "behind": null },
        },
        "update": null,
        "made": {},
        "commands": {
            id("hello-1").0: "answered",
            id("state-1").0: "answered",
            id("hello-2").0: "answered",
            id("state-2").0: "answered",
            id("notice-1").0: "accepted",
            id("notice-2").0: "alreadyApplied",
            id("edit-1").0: "accepted",
            id("notice-3").0: "rejected invalid",
            id("behind-1").0: "answered",
        },
    });
    sequence(
        "notice_seen_late",
        "The owner dismisses the notice of a bot's folder, and before that arrives a phone puts the bot in another. The dismissal takes away the notice the owner saw and brings the next, which stays until it is seen. This device shows no notice of its own, and cannot dismiss it, until the phone moves that bot too: then it reads them all, and learns of the other folder.",
        steps,
        Some(expected),
    )
}

/// The notices of bots removed so long ago that the state does not hold the bots. The state has the
/// last of them, and two pages the others: the first is asked before the first notice of the state, and
/// the second before the first notice of the first page, though another device dismissed it meanwhile.
/// One more is dismissed, and the notice that waited takes its place. Neither puts a bot among the
/// removed ones the client holds, so that the older page brings each once. The bot removed first is told
/// of by its notice alone.
fn notices_of_removed_bots() -> Sequence {
    let phone = "client_phone_1";
    let apart = |name: &str, notice: FolderNotice| RemovedBotNotice {
        bot: face(name),
        notice,
    };
    let mola = || notice("notice_6", "client_web_1", "festa", 1);
    let nina = || notice("notice_4", phone, "notas", 0);
    let next = || notice("notice_8", phone, "fotos", 0);
    let state = StateRead {
        removed_bots: Some(list(vec![removed_bot("Gota", None, None)])),
        older_removed_bots: Some(true),
        removed_bot_notices: Some(list(vec![
            apart("Mola", mola()),
            apart("Vela", notice("notice_7", phone, "contas", 1)),
        ])),
        older_removed_bot_notices: Some(true),
        ..state_of_bots(1200, vec![], vec![])
    };
    let dismissed = |name, next| {
        Event::BotRemoved(BotRemoved {
            bot: removed_bot(name, None, next),
        })
    };
    let read = |before: &str| {
        Command::ReadRemovedBotNotices(ReadRemovedBotNotices {
            before: Some(BotId(before.into())),
        })
    };
    let page = |position, notices: Vec<RemovedBotNotice>, has_older| {
        Reply::RemovedBotNoticesRead(RemovedBotNoticesRead {
            position: Uint64(position),
            notices: list(notices),
            has_older,
        })
    };
    let steps = vec![
        step("connect"),
        send("hello-1", hello()),
        reply("hello-1", welcome()),
        send("state-1", Command::ReadState),
        reply("state-1", Reply::StateRead(state)),
        send("notices-1", read("bot_mola")),
        receive(1201, dismissed("Vela", Some(next()))),
        reply(
            "notices-1",
            page(
                1201,
                vec![
                    apart("Lupa", notice("notice_3", phone, "cartas", 0)),
                    apart("Nina", nina()),
                ],
                true,
            ),
        ),
        receive(1202, dismissed("Lupa", None)),
        send("notices-2", read("bot_lupa")),
        reply(
            "notices-2",
            page(
                1202,
                vec![apart("Tita", notice("notice_2", phone, "recibos", 0))],
                false,
            ),
        ),
        send(
            "removed-1",
            Command::ReadRemovedBots(ReadRemovedBots {
                before: Some(BotId("bot_gota".into())),
            }),
        ),
        reply(
            "removed-1",
            Reply::RemovedBotsRead(RemovedBotsRead {
                position: Uint64(1202),
                removed_bots: list(vec![
                    removed_bot("Lupa", None, None),
                    removed_bot("Nina", None, Some(nina())),
                    removed_bot("Mola", None, Some(mola())),
                    removed_bot("Vela", None, Some(next())),
                ]),
                has_older: true,
            }),
        ),
    ];
    let removed = |low: &str, folder: Value| json!({ "botId": format!("bot_{low}"), "channelId": format!("ch_{low}"), "notice": folder, "page": null });
    let expected = json!({
        "clientId": "client_web_1",
        "position": "1202",
        "ignored": 0,
        "stale": [],
        "bots": {},
        "channels": {},
        "requests": [],
        "spaceFull": false,
        "liveness": { "pings": 0, "givenUp": 0 },
        "away": null,
        "devices": null,
        "links": {},
        "removedBots": [
            removed("lupa", Value::Null),
            removed("nina", json!("notas")),
            removed("mola", json!("festa")),
            removed("vela", json!("fotos")),
            removed("gota", Value::Null),
        ],
        "notices": {
            "bot_mola": { "noticeId": "notice_6", "folder": "festa", "waiting": 1, "behind": null },
            "bot_nina": { "noticeId": "notice_4", "folder": "notas", "waiting": 0, "behind": null },
            "bot_tita": { "noticeId": "notice_2", "folder": "recibos", "waiting": 0, "behind": null },
            "bot_vela": { "noticeId": "notice_8", "folder": "fotos", "waiting": 0, "behind": null },
        },
        "update": null,
        "made": {},
        "commands": {
            id("hello-1").0: "answered",
            id("state-1").0: "answered",
            id("notices-1").0: "answered",
            id("notices-2").0: "answered",
            id("removed-1").0: "answered",
        },
    });
    sequence(
        "notices_of_removed_bots",
        "The state holds the last notices of bots removed earlier than the ones it lists, and two pages bring the others, each asked before the first notice of what came before it. Another device dismisses two. No bot joins the removed ones the client holds for it, and the older page brings each once.",
        steps,
        Some(expected),
    )
}

fn approve_once(token: &str) -> RequestReply {
    RequestReply::ApproveOnce(OnceApproval {
        approval_token: ApprovalToken(token.into()),
    })
}

/// The whole request a summary stands for: a command to run, approved once or denied.
fn request_read(request: &RequestSummary, token: &str) -> Reply {
    Reply::RequestRead(RequestRead {
        request: BotRequest {
            request_id: request.request_id.clone(),
            bot_id: request.bot_id.clone(),
            channel_id: request.channel_id.clone(),
            opened_at: request.opened_at.clone(),
            machine: text("torre"),
            title: request.title.clone(),
            summary: request.summary.clone(),
            reason: None,
            detail: RequestDetail::RunCommand(RunCommand {
                command: CommandLine("git push origin fix/heic-tile-stack".into()),
                directory: None,
                destination: list(vec![]),
            }),
            approvals: list(vec![Approval::ApproveOnce]),
            refusals: list(vec![Refusal::Deny]),
            recommended: None,
        },
        approval_token: ApprovalToken(token.into()),
    })
}

fn mark_read() -> Command {
    Command::MarkRead(MarkRead {
        channel_id: ch(),
        up_to: MessageId("m_2".into()),
    })
}

/// A run, with its expected state written out or, when `expected` is `None`, computed by
/// [`replay`].
fn sequence(
    name: &'static str,
    about: &str,
    steps: Vec<Value>,
    expected: Option<Value>,
) -> Sequence {
    let expected = expected.unwrap_or_else(|| replay(&steps));
    Sequence {
        name,
        json: json!({
            "contractVersion": CONTRACT_VERSION,
            "about": about,
            "steps": steps,
            "expected": expected,
        }),
    }
}

fn message(id: &str, author: Author, body: &str, state: MessageState) -> Message {
    Message {
        message_id: MessageId(id.into()),
        channel_id: ch(),
        author,
        sent_at: Timestamp("2026-12-21T07:40:00Z".into()),
        text: text(body),
        attachments: list(vec![]),
        reply_to: None,
        command_id: None,
        failure: None,
        routine: None,
        file_count: None,
        state,
    }
}

fn step(kind: &str) -> Value {
    json!({ "step": kind })
}

/// What the client holds at this step: of the state, the members written here, whole.
fn holds(state: Value) -> Value {
    json!({ "step": "holds", "state": state })
}

fn silence(ms: u32) -> Value {
    json!({ "step": "silence", "ms": ms })
}

fn send(name: &str, command: Command) -> Value {
    let envelope = CommandEnvelope {
        command_id: id(name),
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

fn reply(name: &str, reply: Reply) -> Value {
    let envelope = ReplyEnvelope {
        command_id: id(name),
        at: Timestamp("2026-12-21T07:45:00Z".into()),
        reply,
    };
    json!({ "step": "receive", "envelope": envelope })
}

// ---------- the client's rules, in Rust ----------

fn wire<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or_else(|e| panic!("{e}"))
}

fn held(m: &Message) -> Value {
    json!({
        "messageId": m.message_id.0,
        "text": m.text.as_str(),
        "state": wire(&m.state),
        "failure": m.failure.as_ref().map(wire),
    })
}

/// A channel without the requests that ended in it, which are kept apart.
fn held_channel(c: &Channel, page: Value) -> Value {
    json!({
        "unread": c.unread,
        "readUpTo": c.read_up_to.as_ref().map(|m| &m.0),
        "lastMessageId": c.last_message.as_ref().map(|m| &m.message_id.0),
        "page": page,
    })
}

/// A bot that was removed, with the history of its conversation that the client holds.
struct Removed {
    bot: RemovedBot,
    page: Value,
}

impl Removed {
    fn new(bot: RemovedBot) -> Self {
        Self {
            bot,
            page: Value::Null,
        }
    }

    fn line(&self) -> Value {
        json!({
            "botId": self.bot.bot_id.0,
            "channelId": self.bot.channel_id.0,
            "notice": self.bot.folder_notice.as_ref().map(|n| &n.folder_name.0),
            "page": self.page,
        })
    }
}

/// The requests of a channel that ended, as far as the client read them.
struct EndedPage {
    /// The one opened first first.
    requests: Vec<EndedRequest>,
    has_older: bool,
}

/// A request the client holds, open or ended.
#[derive(Clone)]
struct Asked {
    summary: RequestSummary,
    /// The kind of its detail, once read.
    detail: Value,
}

impl Asked {
    fn open(&self) -> Value {
        json!({
            "requestId": self.summary.request_id.0,
            "kind": self.summary.kind.as_ref().map(wire),
            "place": self.summary.place.as_ref().map(wire),
            "detail": self.detail,
        })
    }
}

fn ended_line(ended: &EndedRequest) -> Value {
    json!({
        "requestId": ended.request.request_id.0,
        "kind": ended.request.kind.as_ref().map(wire),
        "place": ended.request.place.as_ref().map(wire),
        "resolution": wire(&ended.resolution)["by"],
    })
}

/// How long the client has waited on the connection it has.
struct Liveness {
    connected: bool,
    /// Milliseconds since the last frame, or since the ping when one waits.
    quiet: u32,
    pinged: bool,
    /// How long it waits after a ping.
    patience: u32,
    pings: u32,
    given_up: u32,
}

impl Default for Liveness {
    fn default() -> Self {
        Self {
            connected: false,
            quiet: 0,
            pinged: false,
            patience: GIVE_UP_AFTER_MS,
            pings: 0,
            given_up: 0,
        }
    }
}

impl Liveness {
    fn heard(&mut self) {
        if self.pinged && self.quiet < GIVE_UP_AFTER_MS {
            self.patience = GIVE_UP_AFTER_MS;
        }
        (self.quiet, self.pinged) = (0, false);
    }

    fn silence(&mut self, ms: u32) {
        if !self.connected {
            return;
        }
        self.quiet += ms;
        if !self.pinged && self.quiet >= PING_AFTER_MS {
            self.quiet -= PING_AFTER_MS;
            self.pinged = true;
            self.pings += 1;
        }
        if self.pinged && self.quiet >= self.patience {
            self.connected = false;
            self.patience = GIVE_UP_AFTER_MAX_MS.min(2 * self.patience);
            self.given_up += 1;
        }
    }
}

/// The state a client following the rules ends in after `steps`.
pub fn replay(steps: &[Value]) -> Value {
    let mut position: Option<u64> = None;
    let mut ignored = 0u64;
    let mut client_id = Value::Null;
    let mut stale = BTreeSet::<String>::new();
    let mut bots = Map::new();
    let mut channels = Map::new();
    let mut requests: Vec<Asked> = vec![];
    let mut space_full: Option<bool> = None;
    // The ended requests of each channel. A channel without a page of them has no entry.
    let mut ended = std::collections::BTreeMap::<String, EndedPage>::new();
    let mut liveness = Liveness::default();
    let mut away = Value::Null;
    let mut devices = Value::Null;
    let mut links = Map::new();
    let mut removed: Option<Vec<Removed>> = None;
    // The notice of each bot in `bots`, and of each removed bot told of apart from `removed`.
    let mut live_notices = Notices::new();
    let mut notices_apart = Notices::new();
    // What the next `readRemovedBotNotices` sends as `before`, and none when there is no more to read,
    // with the pages asked since the last state.
    let mut notices_before: Option<String> = None;
    let mut notice_pages = BTreeSet::<String>::new();
    let mut all_notices = std::collections::BTreeMap::<String, Vec<FolderNotice>>::new();
    let mut update = update::Held::default();
    let mut made = Map::new();
    let mut commands = Map::new();
    // The `before` of each page asked, by command id: the newest page replaces what the client
    // holds; an older one goes in front of its anchor, or is dropped when the client
    // no longer holds the anchor.
    let mut reads = std::collections::BTreeMap::<String, Option<String>>::new();

    for step in steps {
        let envelope = &step["envelope"];
        match step["step"].as_str() {
            Some("send") => {
                let sent: CommandEnvelope =
                    serde_json::from_value(envelope.clone()).unwrap_or_else(|e| panic!("{e}"));
                match &sent.command {
                    Command::ReadMessages(read) => {
                        reads.insert(sent.command_id.0, read.before.as_ref().map(|m| m.0.clone()));
                    }
                    Command::ReadEndedRequests(read) => {
                        reads.insert(sent.command_id.0, read.before.as_ref().map(|r| r.0.clone()));
                    }
                    Command::ReadRemovedBots(read) => {
                        reads.insert(sent.command_id.0, read.before.as_ref().map(|b| b.0.clone()));
                    }
                    Command::ReadRemovedBotNotices(read) => {
                        let before = read.before.as_ref().map(|b| b.0.clone());
                        assert!(
                            before.is_some() && before == notices_before,
                            "{} asks before {before:?}, and the rules say {notices_before:?}",
                            sent.command_id.0
                        );
                        notice_pages.insert(sent.command_id.0);
                    }
                    _ => {}
                }
                continue;
            }
            Some("holds") => continue,
            Some("receive") => liveness.heard(),
            Some("silence") => {
                let ms = step["ms"].as_u64().and_then(|ms| u32::try_from(ms).ok());
                liveness.silence(ms.unwrap_or_else(|| panic!("a silence without its ms")));
                continue;
            }
            // Neither changes anything held.
            Some("connect") => {
                (liveness.quiet, liveness.pinged) = (0, false);
                liveness.connected = true;
                continue;
            }
            _ => {
                liveness.connected = false;
                continue;
            }
        }
        let frame: ServiceFrame =
            serde_json::from_value(envelope.clone()).unwrap_or_else(|e| panic!("{e}"));
        match frame {
            ServiceFrame::Reply(r) => {
                let id = r.command_id.0;
                let outcome = match r.reply {
                    Reply::Welcome(w) => {
                        client_id = json!(w.client_id.0);
                        "answered".to_string()
                    }
                    Reply::StateRead(s) => {
                        position = Some(s.position.0);
                        stale.clear();
                        devices = s.devices.as_ref().map_or(Value::Null, wire);
                        for how in links.values_mut().filter(|how| **how == "open") {
                            *how = json!("over");
                        }
                        if let Some(link) = &s.open_link_id {
                            links.insert(link.0.clone(), json!("open"));
                        }
                        bots = s
                            .bots
                            .iter()
                            .map(|b| (b.bot_id.0.clone(), wire(&b.activity)))
                            .collect();
                        live_notices = s
                            .bots
                            .iter()
                            .filter_map(|b| Some((b.bot_id.0.clone(), b.folder_notice.clone()?)))
                            .collect();
                        notices_apart = s
                            .removed_bot_notices
                            .iter()
                            .flat_map(|notices| notices.iter())
                            .map(|n| (n.bot.bot_id.0.clone(), n.notice.clone()))
                            .collect();
                        let has_older = s.older_removed_bot_notices == Some(true);
                        let first = s.removed_bot_notices.as_ref().and_then(|n| n.first());
                        notices_before =
                            first.filter(|_| has_older).map(|n| n.bot.bot_id.0.clone());
                        notice_pages.clear();
                        channels = s
                            .channels
                            .iter()
                            .map(|c| (c.channel_id.0.clone(), held_channel(c, Value::Null)))
                            .collect();
                        removed = s
                            .removed_bots
                            .as_ref()
                            .map(|bots| bots.iter().cloned().map(Removed::new).collect());
                        requests = s
                            .requests
                            .iter()
                            .map(|q| Asked {
                                summary: q.clone(),
                                detail: Value::Null,
                            })
                            .collect();
                        ended.clear();
                        space_full = s.space_full;
                        update.told(s.update.map(|update| *update));
                        away = s.away.map_or(
                            Value::Null,
                            |a| json!({ "since": a.since.0, "dismissed": a.dismissed }),
                        );
                        "answered".into()
                    }
                    Reply::MessagesRead(p) => {
                        let conversation = match channels.get_mut(&p.channel_id.0) {
                            Some(channel) => Some(&mut channel["page"]),
                            None => removed
                                .iter_mut()
                                .flatten()
                                .find(|r| r.bot.channel_id == p.channel_id)
                                .map(|r| &mut r.page),
                        };
                        if let Some(history) = conversation {
                            let page: Vec<Value> = p.messages.iter().map(held).collect();
                            match reads.get(&id).cloned().flatten() {
                                None => {
                                    stale.remove(&format!("page {}", p.channel_id.0));
                                    *history = Value::Array(page);
                                }
                                Some(anchor) => {
                                    if let Value::Array(held) = history
                                        && let Some(at) =
                                            held.iter().position(|m| m["messageId"] == anchor)
                                    {
                                        held.splice(..at, page);
                                    }
                                }
                            }
                        }
                        "answered".into()
                    }
                    Reply::EndedRequestsRead(p) => {
                        let page = p.requests.iter().cloned();
                        match reads.get(&id).cloned().flatten() {
                            None if channels.contains_key(&p.channel_id.0) => {
                                let page = EndedPage {
                                    requests: page.collect(),
                                    has_older: p.has_older,
                                };
                                ended.insert(p.channel_id.0, page);
                            }
                            None => {}
                            Some(anchor) => {
                                if let Some(held) = ended.get_mut(&p.channel_id.0)
                                    && let Some(at) = held
                                        .requests
                                        .iter()
                                        .position(|e| e.request.request_id.0 == anchor)
                                {
                                    held.requests.splice(..at, page);
                                    held.has_older = p.has_older;
                                }
                            }
                        }
                        "answered".into()
                    }
                    Reply::RequestRead(read) => {
                        let kind = wire(&read.request.detail)["kind"].clone();
                        if let Some(asked) = requests
                            .iter_mut()
                            .find(|q| q.summary.request_id == read.request.request_id)
                        {
                            asked.detail = kind;
                        }
                        "answered".into()
                    }
                    Reply::RemovedBotsRead(p) => {
                        let page = p.removed_bots.iter().cloned().map(Removed::new);
                        match reads.get(&id).cloned().flatten() {
                            None => removed = Some(page.collect()),
                            Some(anchor) => {
                                if let Some(held) = &mut removed
                                    && let Some(at) =
                                        held.iter().position(|r| r.bot.bot_id.0 == anchor)
                                {
                                    held.splice(..at, page);
                                }
                            }
                        }
                        "answered".into()
                    }
                    Reply::FolderNoticesRead(read) => {
                        all_notices.insert(read.bot_id.0, read.notices.iter().cloned().collect());
                        "answered".into()
                    }
                    Reply::RemovedBotNoticesRead(p) => {
                        let page = p.notices.iter();
                        notices_apart
                            .extend(page.map(|n| (n.bot.bot_id.0.clone(), n.notice.clone())));
                        if notice_pages.contains(&id) {
                            let first = p.notices.first().filter(|_| p.has_older);
                            notices_before = first.map(|n| n.bot.bot_id.0.clone());
                        }
                        "answered".into()
                    }
                    Reply::BotMade(bot) => {
                        let ids = format!("{} {}", bot.bot_id.0, bot.channel_id.0);
                        made.insert(id.clone(), json!(ids));
                        "answered".into()
                    }
                    Reply::ChannelMade(channel) => {
                        made.insert(id.clone(), json!(channel.channel_id.0));
                        "answered".into()
                    }
                    Reply::SpaceMade(space) => {
                        made.insert(id.clone(), json!(space.space_id.0));
                        "answered".into()
                    }
                    // Nothing the state holds.
                    Reply::FoldersRead(_) | Reply::BotSettingsRead(_) => "answered".into(),
                    // `devicesChanged` says the same to every client, and this reply sets nothing.
                    Reply::DevicesRemoved(_) => "answered".into(),
                    Reply::DeviceLinkMade(made) => {
                        links.insert(made.link_id.0, json!("open"));
                        "answered".into()
                    }
                    Reply::CommandAccepted(a) if a.already_applied => "alreadyApplied".into(),
                    Reply::CommandAccepted(_) => "accepted".into(),
                    Reply::CommandRejected(r) => {
                        format!("rejected {}", wire(&r.reason).as_str().unwrap_or_default())
                    }
                    Reply::TasksRead(_)
                    | Reply::TaskRead(_)
                    | Reply::RoutinesRead(_)
                    | Reply::RoutineRunsRead(_)
                    | Reply::MessageFilesRead(_)
                    | Reply::RoutineCreated(_)
                    | Reply::Unknown(_) => "answered".into(),
                };
                commands.insert(id, json!(outcome));
            }
            ServiceFrame::Event(e) => {
                let seq = e.seq.0;
                if position.is_some_and(|p| seq <= p) {
                    ignored += 1;
                    continue;
                }
                position = Some(seq);
                match &e.event {
                    Event::SpaceFullChanged(changed) => space_full = Some(changed.full),
                    Event::UpdateChanged(changed) => update.told(Some((*changed.update).clone())),
                    Event::DevicesChanged(changed) => devices = wire(&changed.devices),
                    Event::DeviceLinkEnded(over) => {
                        if let Some(how) = links.get_mut(&over.link_id.0) {
                            *how = json!(ending(&over.ending));
                        }
                    }
                    Event::ChannelChanged(ChannelChanged { channel }) => {
                        let page = channels
                            .get(&channel.channel_id.0)
                            .map_or(Value::Null, |held| held["page"].clone());
                        channels.insert(channel.channel_id.0.clone(), held_channel(channel, page));
                    }
                    Event::ChannelRemoved(gone) => {
                        channels.remove(&gone.channel_id.0);
                    }
                    Event::BotChanged(BotChanged { bot }) => {
                        set_notice(&mut live_notices, &bot.bot_id, bot.folder_notice.as_ref());
                    }
                    Event::BotRemoved(BotRemoved { bot }) => {
                        live_notices.remove(&bot.bot_id.0);
                        if notices_apart.contains_key(&bot.bot_id.0) {
                            let next = bot.folder_notice.as_ref();
                            set_notice(&mut notices_apart, &bot.bot_id, next);
                        }
                        let was_there = bots.remove(&bot.bot_id.0).is_some();
                        let page = channels
                            .remove(&bot.channel_id.0)
                            .map_or(Value::Null, |held| held["page"].clone());
                        let list = removed.get_or_insert_default();
                        match list.iter_mut().find(|r| r.bot.bot_id == bot.bot_id) {
                            Some(held) => held.bot = bot.clone(),
                            None if was_there => list.push(Removed {
                                bot: bot.clone(),
                                page,
                            }),
                            // Removed before those the client holds: it comes with their page.
                            None => {}
                        }
                    }
                    _ => {}
                }
                apply(
                    e.event,
                    &mut stale,
                    &mut bots,
                    &mut channels,
                    &mut requests,
                    &mut ended,
                    &mut away,
                );
            }
        }
    }
    for (id, channel) in channels.iter_mut() {
        channel["ended"] = json!(
            ended
                .get(id)
                .map(|held| held.requests.iter().map(ended_line).collect::<Vec<_>>())
        );
    }
    let mut notices = notices_apart;
    notices.extend(live_notices);
    for bot in removed.iter().flatten().map(|r| &r.bot) {
        set_notice(&mut notices, &bot.bot_id, bot.folder_notice.as_ref());
    }
    notices.retain(|_, n| client_id != n.client_id.0.as_str() || n.waiting > 0);
    let notices: Map<String, Value> = notices
        .into_iter()
        .map(|(bot, n)| {
            let line = notice_line(&n, all_notices.get(&bot));
            (bot, line)
        })
        .collect();
    json!({
        "clientId": client_id,
        "position": position.map_or(String::new(), |p| p.to_string()),
        "ignored": ignored,
        "stale": stale,
        "bots": bots,
        "channels": channels,
        "requests": requests.iter().map(Asked::open).collect::<Vec<_>>(),
        "spaceFull": space_full,
        "liveness": { "pings": liveness.pings, "givenUp": liveness.given_up },
        "away": away,
        "devices": devices,
        "links": links,
        "removedBots": removed.map(|bots| bots.iter().map(Removed::line).collect::<Vec<_>>()),
        "notices": notices,
        "update": update.line(&client_id),
        "made": made,
        "commands": commands,
    })
}

/// Notices by the id of their bot.
type Notices = std::collections::BTreeMap<String, FolderNotice>;

fn set_notice(notices: &mut Notices, bot: &BotId, notice: Option<&FolderNotice>) {
    match notice {
        Some(notice) => notices.insert(bot.0.clone(), notice.clone()),
        None => notices.remove(&bot.0),
    };
}

/// A notice as `notices` writes it, with `all` of its bot as the client last read them.
fn notice_line(notice: &FolderNotice, all: Option<&Vec<FolderNotice>>) -> Value {
    let current = all.filter(|all| all.first() == Some(notice));
    let folder = |n: &FolderNotice| n.folder_name.0.clone();
    json!({
        "noticeId": notice.notice_id.0,
        "folder": notice.folder_name.0,
        "waiting": notice.waiting,
        "behind": current.map(|all| all.iter().skip(1).map(folder).collect::<Vec<_>>()),
    })
}

/// How a link ended, as `links` writes it.
fn ending(ending: &DeviceLinkEnding) -> String {
    let how = wire(ending)["how"].as_str().unwrap_or_default().to_owned();
    match ending {
        DeviceLinkEnding::Used(used) => format!("{how} {}", used.client_id.0),
        _ => how,
    }
}

/// The message a channel's page holds, by id. None when the client holds no page of it.
fn held_message<'a>(
    channels: &'a mut Map<String, Value>,
    channel: &ChannelId,
    message: &MessageId,
) -> Option<&'a mut Value> {
    channels
        .get_mut(&channel.0)?
        .get_mut("page")?
        .as_array_mut()?
        .iter_mut()
        .find(|m| m["messageId"] == message.0.as_str())
}

/// Applies one event that is not a repeat.
fn apply(
    event: Event,
    stale: &mut BTreeSet<String>,
    bots: &mut Map<String, Value>,
    channels: &mut Map<String, Value>,
    requests: &mut Vec<Asked>,
    ended: &mut std::collections::BTreeMap<String, EndedPage>,
    away: &mut Value,
) {
    // An event that names a bot, channel, or request the client should hold and does not.
    let lost = |stale: &mut BTreeSet<String>| {
        stale.insert("state".into());
    };
    let lost_piece = |stale: &mut BTreeSet<String>, channel: &ChannelId| {
        stale.insert(format!("page {}", channel.0));
    };
    match event {
        Event::MessageCreated(MessageCreated { message: m }) => {
            match channels.get_mut(&m.channel_id.0) {
                None => lost(stale),
                Some(channel) => {
                    if let Value::Array(page) = &mut channel["page"] {
                        page.retain(|h| h["messageId"] != m.message_id.0.as_str());
                        page.push(held(&m));
                    }
                }
            }
        }
        Event::MessageAppended(a) => {
            if !channels.contains_key(&a.channel_id.0) {
                return lost(stale);
            }
            let Some(m) = held_message(channels, &a.channel_id, &a.message_id) else {
                return;
            };
            if m["state"] != "writing" {
                return;
            }
            let have = m["text"].as_str().unwrap_or_default().to_string();
            let length = have.chars().count() as u64;
            let (offset, piece) = (u64::from(a.offset), a.text.as_str());
            if offset == length {
                m["text"] = json!(have + piece);
            } else if offset + piece.chars().count() as u64 > length {
                lost_piece(stale, &a.channel_id);
            }
        }
        Event::MessageFinished(MessageFinished {
            message_id,
            channel_id,
            length,
        }) => end(
            stale,
            channels,
            &channel_id,
            &message_id,
            length,
            "complete",
            None,
        ),
        Event::MessageFailed(MessageFailed {
            message_id,
            channel_id,
            length,
            reason,
        }) => end(
            stale,
            channels,
            &channel_id,
            &message_id,
            length,
            "failed",
            reason,
        ),
        Event::ChannelPreviewChanged(changed) => match channels.get_mut(&changed.channel_id.0) {
            None => lost(stale),
            Some(channel) => channel["lastMessageId"] = json!(changed.preview.message_id.0),
        },
        Event::UnreadChanged(changed) => match channels.get_mut(&changed.channel_id.0) {
            None => lost(stale),
            Some(channel) => {
                channel["unread"] = json!(changed.unread);
                channel["readUpTo"] = json!(changed.read_up_to.map(|m| m.0));
            }
        },
        Event::BotChanged(changed) => {
            bots.insert(changed.bot.bot_id.0, wire(&changed.bot.activity));
        }
        Event::BotActivityChanged(changed) => match bots.get_mut(&changed.bot_id.0) {
            None => lost(stale),
            Some(activity) => *activity = wire(&changed.activity),
        },
        Event::BotRequestOpened(BotRequestOpened { request: summary }) => {
            if !requests
                .iter()
                .any(|q| q.summary.request_id == summary.request_id)
            {
                requests.push(Asked {
                    summary,
                    detail: Value::Null,
                });
            }
        }
        Event::BotRequestResolved(resolved) => {
            let Some(at) = requests
                .iter()
                .position(|q| q.summary.request_id == resolved.request_id)
            else {
                return lost(stale);
            };
            let request = requests.remove(at).summary;
            if let Some(held) = ended.get_mut(&resolved.channel_id.0) {
                // The recordings write every time in one form, so their order is the text's.
                let at = held
                    .requests
                    .iter()
                    .position(|e| e.request.opened_at.0 > request.opened_at.0)
                    .unwrap_or(held.requests.len());
                if at == 0 && held.has_older && !held.requests.is_empty() {
                    return; // it comes with the older page
                }
                held.requests.insert(
                    at,
                    EndedRequest {
                        request,
                        resolution: resolved.resolution,
                    },
                );
            }
        }
        Event::AwayDismissed(dismissed) => {
            if away["since"] == dismissed.since.0.as_str() {
                away["dismissed"] = json!(true);
            }
        }
        // The space, the devices, the links, the channels, the removed bots, and the update are applied
        // by the caller.
        Event::SpaceFullChanged(_)
        | Event::UpdateChanged(_)
        | Event::DevicesChanged(_)
        | Event::DeviceLinkEnded(_)
        | Event::ChannelChanged(_)
        | Event::ChannelRemoved(_)
        | Event::BotRemoved(_)
        // Version 1 kinds, kinds this build does not know, and what the state does not hold.
        | Event::SpacesChanged(_)
        | Event::ComputerChanged(_)
        | Event::MessageAdded(_)
        | Event::MessageDelta(_)
        | Event::TaskStateChanged(_)
        | Event::AuthorizationPending(_)
        | Event::TaskChanged(_)
        | Event::RoutineChanged(_)
        | Event::RoutineRemoved(_)
        | Event::RoutineRunChanged(_)
        | Event::MessageFilesChanged(_)
        | Event::Unknown(_) => {}
    }
}

/// A finish or a failure: applies only to a message the client holds while it is `writing`.
fn end(
    stale: &mut BTreeSet<String>,
    channels: &mut Map<String, Value>,
    channel: &ChannelId,
    message: &MessageId,
    length: u32,
    state: &str,
    failure: Option<FailureReason>,
) {
    let Some(m) = held_message(channels, channel, message) else {
        return;
    };
    if m["state"] != "writing" {
        return;
    }
    if m["text"].as_str().unwrap_or_default().chars().count() == length as usize {
        m["state"] = json!(state);
        m["failure"] = json!(failure.as_ref().map(wire));
    } else {
        stale.insert(format!("page {}", channel.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hand-written expected state is what the Rust rules reach too.
    #[test]
    fn rust_reaches_every_expected_state() {
        for sequence in all() {
            let steps = sequence.json["steps"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                replay(&steps),
                sequence.json["expected"],
                "{}",
                sequence.name
            );
        }
    }

    /// What a run says the client holds on the way is what the rules reach at that step.
    #[test]
    fn rust_holds_what_each_run_says_on_the_way() {
        let mut checked = 0;
        for sequence in all() {
            let steps = sequence.json["steps"].as_array().expect("steps");
            for (i, step) in steps.iter().enumerate() {
                for (member, held) in step["state"].as_object().into_iter().flatten() {
                    assert_eq!(
                        &replay(&steps[..i])[member],
                        held,
                        "{}: step {i}",
                        sequence.name
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked > 0, "no run says what the client holds on the way");
    }

    /// A state read after the first repeats the read marker the run left: the one of the read
    /// before it, or of an `unreadChanged` since. This holds for these recordings, where no run
    /// moves the marker out of the client's sight; the contract itself allows it, as when
    /// another client marks as read while this one is away.
    #[test]
    fn every_state_read_holds_the_read_marker_the_run_left() {
        let mut checked = 0;
        for sequence in all() {
            let steps = sequence.json["steps"].as_array().expect("steps");
            for (i, step) in steps.iter().enumerate() {
                let reply = &step["envelope"]["reply"];
                if reply["type"] != "stateRead" {
                    continue;
                }
                let before = replay(&steps[..i]);
                for channel in reply["channels"].as_array().expect("channels") {
                    let id = channel["channelId"].as_str().expect("channelId");
                    if let Some(held) = before["channels"].get(id) {
                        assert_eq!(
                            channel["readUpTo"], held["readUpTo"],
                            "{}: step {i}, {id}",
                            sequence.name
                        );
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 0, "no run reads the state twice");
    }

    /// What the client put together from events is what it reads after the reload.
    #[test]
    fn an_ended_request_keeps_its_place_across_a_reload() {
        let sequence = request_place();
        let steps = sequence.json["steps"].as_array().expect("steps");
        let reload = steps
            .iter()
            .position(|s| s["step"] == "disconnect")
            .expect("a reload");
        let before = replay(&steps[..reload])["channels"]["ch_bento"]["ended"].clone();
        let after = replay(steps)["channels"]["ch_bento"]["ended"].clone();
        assert_eq!(before.as_array().map(Vec::len), Some(3));
        assert_eq!(before, after);
    }

    /// A run sends a ping exactly when one fell due.
    #[test]
    fn every_ping_sent_was_due() {
        for sequence in all() {
            let steps = sequence.json["steps"].as_array().expect("steps");
            for (i, step) in steps.iter().enumerate() {
                if step["envelope"]["command"]["type"] == "ping" {
                    let due = |steps: &[Value]| replay(steps)["liveness"]["pings"].clone();
                    assert_ne!(due(&steps[..i]), due(&steps[..i - 1]), "{}", sequence.name);
                }
            }
            let sent = steps
                .iter()
                .filter(|s| s["envelope"]["command"]["type"] == "ping")
                .count();
            assert_eq!(
                sequence.json["expected"]["liveness"]["pings"], sent,
                "{}",
                sequence.name
            );
        }
    }

    /// Every run keeps the ordering rule: on one connection, `seq` grows strictly, and every
    /// event before a reply that carries a `position` is at or below it, every event after it
    /// above. Every command sent gets exactly one reply, and a reply answers a command sent.
    #[test]
    fn every_run_keeps_the_ordering_rule() {
        for sequence in all() {
            let name = sequence.name;
            let mut last_seq: Option<u64> = None;
            let mut floor: Option<u64> = None;
            let mut waiting = std::collections::BTreeMap::<String, usize>::new();
            for step in sequence.json["steps"].as_array().into_iter().flatten() {
                let envelope = &step["envelope"];
                match step["step"].as_str() {
                    Some("connect") => {
                        (last_seq, floor) = (None, None);
                        assert!(
                            waiting.values().all(|n| *n == 0),
                            "{name}: a command left unanswered"
                        );
                    }
                    Some("disconnect") => waiting.clear(),
                    Some("silence" | "holds") => {}
                    Some("send") => {
                        *waiting
                            .entry(envelope["commandId"].as_str().unwrap_or_default().into())
                            .or_default() += 1;
                    }
                    Some("receive") => {
                        match serde_json::from_value::<ServiceFrame>(envelope.clone()) {
                            Ok(ServiceFrame::Event(e)) => {
                                let seq = e.seq.0;
                                assert!(
                                    last_seq.is_none_or(|l| seq > l),
                                    "{name}: seq {seq} does not grow"
                                );
                                assert!(
                                    floor.is_none_or(|f| seq > f),
                                    "{name}: seq {seq} at or below a position before it"
                                );
                                last_seq = Some(seq);
                            }
                            Ok(ServiceFrame::Reply(r)) => {
                                let id = r.command_id.0;
                                let open = waiting.get_mut(&id).filter(|n| **n > 0);
                                *open.unwrap_or_else(|| {
                                    panic!("{name}: a reply to {id}, which waits for none")
                                }) -= 1;
                                let position = match &r.reply {
                                    Reply::StateRead(s) => Some(s.position.0),
                                    Reply::MessagesRead(p) => Some(p.position.0),
                                    Reply::EndedRequestsRead(p) => Some(p.position.0),
                                    Reply::RemovedBotsRead(p) => Some(p.position.0),
                                    Reply::RemovedBotNoticesRead(p) => Some(p.position.0),
                                    _ => None,
                                };
                                if let Some(p) = position {
                                    assert!(
                                        last_seq.is_none_or(|l| l <= p),
                                        "{name}: {id} has position {p}, below an event before it"
                                    );
                                    floor = Some(floor.map_or(p, |f| f.max(p)));
                                }
                            }
                            Err(e) => panic!("{name}: {e}"),
                        }
                    }
                    other => panic!("{name}: unknown step {other:?}"),
                }
            }
            assert!(
                waiting.values().all(|n| *n == 0),
                "{name}: a command left unanswered"
            );
        }
    }
}
