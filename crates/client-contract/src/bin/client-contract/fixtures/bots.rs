//! Fixtures for the bots, channels, and spaces the owner makes from the app: what version 5 added.
//!
//! As for the devices, each bound that came with them stands in a `_bounds` fixture, at the bound
//! itself, so that one that shrinks fails in every language. `must-reject/` holds the other side.

use super::devices::fill;
use super::screens::{bot_author, bots, channel, message, owner, person, preview};
use super::{Case, Fixture, command, event, list, raw, reply, text};
use client_contract::bounds::*;
use client_contract::*;
use serde_json::json;

fn bot_id(id: &str) -> BotId {
    BotId(id.into())
}

fn channel_id(id: &str) -> ChannelId {
    ChannelId(id.into())
}

fn space_id(id: &str) -> SpaceId {
    SpaceId(id.into())
}

fn path(path: &str) -> FolderPath {
    FolderPath(path.into())
}

pub(super) fn at(time: &str) -> Timestamp {
    Timestamp(format!("2026-12-23T{time}Z"))
}

/// An id at its bound, and the `n`th of its kind.
pub(super) fn longest_id(kind: &str, n: usize) -> String {
    fill(&format!("{kind}_{n:02}_"), ID_MAX)
}

/// As many characters as a text takes, each of two UTF-16 units and four bytes.
pub(super) fn longest<const MAX: usize>() -> Text<MAX> {
    text(&"😀".repeat(MAX))
}

/// As long as the shape lets one be.
pub(super) fn longest_time() -> Timestamp {
    at("10:00:00.123456789")
}

pub(super) fn longest_value() -> Text<UNKNOWN_VALUE_MAX> {
    text(&fill("x-unknown-", UNKNOWN_VALUE_MAX))
}

/// A path at its bound that holds what its shape is made of: a name that starts with one dot, one
/// that starts with two, and one of three.
fn longest_path() -> FolderPath {
    let start = "Projetos/.a/..b/.../";
    path(&format!(
        "{start}{}",
        "😀".repeat(FOLDER_PATH_MAX - start.len())
    ))
}

fn longest_name() -> FolderName {
    FolderName(format!("..{}", "😀".repeat(FOLDER_NAME_MAX - 2)))
}

fn look() -> Look {
    bots()[0].look.clone()
}

fn longest_look() -> Look {
    Look {
        shape: Shape::Unknown(longest_value()),
        color: BotColor::Unknown(longest_value()),
        eyes: Eyes::Unknown(longest_value()),
        mouth: Mouth::Unknown(longest_value()),
        cheek: Cheek::Unknown(longest_value()),
        temperament: Temperament::Unknown(longest_value()),
    }
}

fn fresh(name: &str) -> FolderChoice {
    FolderChoice::Fresh(FreshFolder {
        name: NewFolderName(name.into()),
    })
}

fn made_at(at: &str) -> FolderChoice {
    FolderChoice::Make(MakeFolder { path: path(at) })
}

fn existing(at: &str) -> FolderChoice {
    FolderChoice::Use(UseFolder { path: path(at) })
}

/// A choice no version knows, as deep and as heavy as a reader keeps one.
fn heaviest_choice() -> FolderChoice {
    // The member, its tag, and the three keys and values around the filler.
    let around = 1 + (4 + 1 + 16) + (1 + 1) + (1 + 1) + 1 + (1 + 1);
    let filler = "x".repeat(UNKNOWN_FOLDER_CHOICE.weight - around);
    FolderChoice::Unknown(raw(
        json!({ "kind": "x-unknown-choice", "a": { "b": [{ "c": filler }] } }),
    ))
}

fn pipa(folder: FolderChoice) -> MakeBot {
    MakeBot {
        space_id: space_id("sp_lume"),
        name: text("Pipa"),
        job: text("Invitations"),
        look: look(),
        folder,
        acts: Acts::Directly,
        publishes: Publishes::AsksAlways,
        strength: Strength::Strongest,
        role: None,
    }
}

/// An edit that changes nothing, for a fixture to fill in.
fn edit(bot: &str) -> EditBot {
    EditBot {
        bot_id: bot_id(bot),
        name: None,
        job: None,
        look: None,
        folder: None,
        acts: None,
        publishes: None,
        strength: None,
    }
}

fn notice() -> FolderNotice {
    FolderNotice {
        notice_id: FolderNoticeId("notice_1".into()),
        client_id: ClientId("cl_phone".into()),
        device_name: text("Safari on iPhone"),
        folder_name: FolderName("cartazes".into()),
        at: at("09:30:00"),
        waiting: 0,
    }
}

fn longest_notice(n: usize) -> FolderNotice {
    FolderNotice {
        notice_id: FolderNoticeId(longest_id("notice", n)),
        client_id: ClientId(longest_id("cl", 0)),
        device_name: longest(),
        folder_name: longest_name(),
        at: longest_time(),
        waiting: u32::MAX,
    }
}

/// A page of a channel's requests that ended, one of each of these bots.
fn ended_by(bots: Vec<RemovedBot>) -> Reply {
    let asked = |(n, bot): (usize, &RemovedBot)| EndedRequest {
        request: RequestSummary {
            request_id: BotRequestId(format!("req_{n}")),
            bot_id: bot.bot_id.clone(),
            channel_id: channel_id("ch_team"),
            opened_at: at("09:15:00"),
            title: text("May I run this command?"),
            summary: ClaimedSummary("Run the tests".into()),
            kind: Some(RequestKind::RunCommand),
            place: Some(RequestPlace { after: None }),
        },
        resolution: Resolution::TaskCancelled,
    };
    Reply::EndedRequestsRead(EndedRequestsRead {
        position: Uint64(158),
        channel_id: channel_id("ch_team"),
        requests: list(bots.iter().enumerate().map(asked).collect()),
        has_older: false,
        removed_bots: Some(list(bots.iter().map(face).collect())),
    })
}

/// The notice of a bot that was removed, as it travels apart from the bot.
fn apart(bot: &RemovedBot) -> RemovedBotNotice {
    RemovedBotNotice {
        bot: face(bot),
        notice: bot.folder_notice.clone().expect("a notice"),
    }
}

/// As many as a list of `count` takes, the last with every string at its bound.
fn notices_up_to(count: usize) -> Vec<RemovedBotNotice> {
    let short = |n| RemovedBotNotice {
        bot: face(&short_removed(n)),
        notice: FolderNotice {
            notice_id: FolderNoticeId(longest_id("notice", n)),
            ..notice()
        },
    };
    let last = apart(&longest_removed(count - 1));
    (0..count - 1).map(short).chain([last]).collect()
}

fn seen(bot: &str, notice: &str) -> SeenNotice {
    SeenNotice {
        bot_id: bot_id(bot),
        notice_id: FolderNoticeId(notice.into()),
    }
}

fn spaces() -> Vec<Space> {
    let space = |id: &str, name: &str| Space {
        space_id: space_id(id),
        name: text(name),
    };
    vec![space("sp_lume", "Lume"), space("sp_casa", "Casa")]
}

fn most_spaces() -> Vec<Space> {
    (0..SPACES_MAX)
        .map(|n| Space {
            space_id: SpaceId(longest_id("sp", n)),
            name: longest(),
        })
        .collect()
}

/// A bot of the app, with what version 5 says of one.
fn pipa_made() -> Bot {
    Bot {
        bot_id: bot_id("bot_pipa"),
        name: text("Pipa"),
        role: text("Invitations"),
        job: Some(text("Invitations")),
        pinned: false,
        activity: BotActivity::Idle,
        space_id: Some(space_id("sp_lume")),
        paused: Some(false),
        made_in_file: Some(false),
        folder_notice: Some(notice()),
        ..bots()[0].clone()
    }
}

pub(super) fn gota() -> RemovedBot {
    RemovedBot {
        bot_id: bot_id("bot_gota"),
        name: text("Gota"),
        job: Some(text("Release")),
        look: bots()[1].look.clone(),
        space_id: space_id("sp_lume"),
        channel_id: channel_id("ch_gota"),
        removed_at: at("09:45:00"),
        last_message: Some(preview("m_gota_9", bot_author("bot_gota"))),
        folder_notice: Some(notice()),
    }
}

/// One that never wrote, had no job, and was in a folder made for it.
fn fofa() -> RemovedBot {
    RemovedBot {
        bot_id: bot_id("bot_fofa"),
        name: text("Fofa"),
        job: None,
        channel_id: channel_id("ch_fofa"),
        last_message: None,
        folder_notice: None,
        ..gota()
    }
}

/// One removed before those a state holds, with a notice that others wait behind.
fn vela() -> RemovedBot {
    RemovedBot {
        bot_id: bot_id("bot_vela"),
        name: text("Vela"),
        channel_id: channel_id("ch_vela"),
        folder_notice: Some(FolderNotice {
            notice_id: FolderNoticeId("notice_2".into()),
            waiting: 3,
            ..notice()
        }),
        ..gota()
    }
}

pub(super) fn longest_removed(n: usize) -> RemovedBot {
    RemovedBot {
        bot_id: BotId(longest_id("bot", n)),
        name: longest(),
        job: Some(longest()),
        look: longest_look(),
        space_id: SpaceId(longest_id("sp", 0)),
        channel_id: ChannelId(longest_id("ch", n)),
        removed_at: longest_time(),
        last_message: Some(MessagePreview {
            message_id: MessageId(longest_id("m", n)),
            author: Author::Bot(BotAuthor {
                bot_id: BotId(longest_id("bot", n)),
            }),
            sent_at: longest_time(),
            text: longest(),
        }),
        folder_notice: Some(longest_notice(n)),
    }
}

/// A removed bot as a list of many holds it: the ids at their bound, the rest short.
fn short_removed(n: usize) -> RemovedBot {
    RemovedBot {
        bot_id: BotId(longest_id("bot", n)),
        channel_id: ChannelId(longest_id("ch", n)),
        ..fofa()
    }
}

/// As many removed bots as a list of `count` takes, the last with every string at its bound.
fn removed_up_to(count: usize) -> Vec<RemovedBot> {
    let last = count - 1;
    (0..last)
        .map(short_removed)
        .chain([longest_removed(last)])
        .collect()
}

fn abilities() -> Vec<Ability> {
    vec![
        Ability::MakeBots,
        Ability::ExistingFolders,
        Ability::EditBots,
        Ability::ChangeFolder,
        Ability::PauseBots,
        Ability::RemoveBots,
        Ability::Channels,
        Ability::Spaces,
        Ability::AsksFirst,
        Ability::PublishOnItsOwn,
        Ability::Updates,
        Ability::Attachments,
    ]
}

/// A channel of two bots, in a space.
fn team() -> Channel {
    Channel {
        bot_ids: list(vec![bot_id("bot_bento"), bot_id("bot_pipa")]),
        space_id: Some(space_id("sp_lume")),
        ..channel("ch_team", Some("Equipe"), "bot_bento", 0, None)
    }
}

/// A state with nothing of version 5 yet, for a fixture to fill in.
pub(super) fn empty_state() -> StateRead {
    StateRead {
        position: Uint64(150),
        space: SpaceProfile { name: text("Lume") },
        owner: owner(),
        bots: list(vec![]),
        channels: list(vec![]),
        requests: list(vec![]),
        away: None,
        space_full: Some(false),
        devices: None,
        open_link_id: None,
        spaces: Some(list(spaces())),
        removed_bots: Some(list(vec![])),
        older_removed_bots: Some(false),
        removed_bot_notices: Some(list(vec![])),
        older_removed_bot_notices: Some(false),
        had_bots: Some(false),
        computer: Some(ComputerState::Reachable),
        abilities: Some(list(vec![])),
        update: None,
    }
}

fn entry(name: &str, state: FolderState, bot: Option<&str>) -> FolderEntry {
    FolderEntry {
        name: FolderName(name.into()),
        state,
        git: false,
        bot_id: bot.map(bot_id),
    }
}

fn settings(acts: Acts, publishes: Publishes, strength: Strength) -> Reply {
    Reply::BotSettingsRead(BotSettingsRead {
        bot_id: bot_id("bot_pipa"),
        settings: BotSettings {
            folder: path("FoldBots/convites"),
            acts,
            publishes,
            strength,
        },
    })
}

pub(super) fn face(bot: &RemovedBot) -> BotFace {
    BotFace {
        bot_id: bot.bot_id.clone(),
        name: bot.name.clone(),
        job: bot.job.clone(),
        look: bot.look.clone(),
    }
}

fn page(messages: Vec<Message>, removed: Vec<BotFace>) -> Reply {
    Reply::MessagesRead(MessagesRead {
        position: Uint64(151),
        channel_id: channel_id("ch_team"),
        messages: list(messages),
        has_older: true,
        removed_bots: Some(list(removed)),
    })
}

pub(super) fn rejected(name: &'static str, to: &str, reason: CommandRejection) -> Fixture {
    reply(
        name,
        &[Case::Absent, Case::Enum],
        to,
        Reply::CommandRejected(CommandRejected {
            reason,
            folder_problem: None,
            bot_id: None,
        }),
    )
}

fn folder_refused(name: &'static str, problem: FolderProblem, bot: Option<&str>) -> Fixture {
    let case = match problem {
        FolderProblem::Unknown(_) => Case::UnknownEnumValue,
        _ => Case::Enum,
    };
    reply(
        name,
        &[case],
        "cmd_make_bot_use",
        Reply::CommandRejected(CommandRejected {
            reason: CommandRejection::FolderRefused,
            folder_problem: Some(problem),
            bot_id: bot.map(bot_id),
        }),
    )
}

pub fn all() -> Vec<Fixture> {
    [commands(), events(), replies(), refusals()]
        .into_iter()
        .flatten()
        .collect()
}

fn commands() -> Vec<Fixture> {
    use Case::*;
    vec![
        command(
            "cmd_read_folders",
            &[Absent],
            Command::ReadFolders(ReadFolders {
                path: None,
                after: None,
            }),
        ),
        command(
            "cmd_read_folders_next_page",
            &[],
            Command::ReadFolders(ReadFolders {
                path: Some(path("Projetos/cartazes de São João")),
                after: Some(FolderName("fotos".into())),
            }),
        ),
        command(
            "cmd_read_folders_bounds",
            &[LengthBounds],
            Command::ReadFolders(ReadFolders {
                path: Some(longest_path()),
                after: Some(longest_name()),
            }),
        ),
        command(
            "cmd_make_bot_fresh",
            &[Absent, NestedUnion, Enum],
            Command::MakeBot(pipa(fresh("convites"))),
        ),
        command(
            "cmd_make_bot_make",
            &[NestedUnion, Enum],
            Command::MakeBot(MakeBot {
                acts: Acts::AsksFirst,
                publishes: Publishes::AsksToSend,
                strength: Strength::Fastest,
                ..pipa(made_at("Documentos/convites"))
            }),
        ),
        command(
            "cmd_make_bot_use",
            &[NestedUnion, Enum],
            Command::MakeBot(MakeBot {
                publishes: Publishes::OnItsOwn,
                role: Some(text("Writes the invitations and keeps the list of guests")),
                ..pipa(existing("Projetos/cartazes"))
            }),
        ),
        command(
            "cmd_make_bot_bounds",
            &[LengthBounds, UnknownEnumValue],
            Command::MakeBot(MakeBot {
                space_id: SpaceId(longest_id("sp", 0)),
                name: longest(),
                job: longest(),
                look: longest_look(),
                folder: FolderChoice::Fresh(FreshFolder {
                    name: NewFolderName("😀".repeat(NEW_FOLDER_NAME_MAX)),
                }),
                acts: Acts::Unknown(longest_value()),
                publishes: Publishes::Unknown(longest_value()),
                strength: Strength::Unknown(longest_value()),
                role: Some(longest()),
            }),
        ),
        command(
            "cmd_make_bot_make_bounds",
            &[LengthBounds],
            Command::MakeBot(pipa(FolderChoice::Make(MakeFolder {
                path: longest_path(),
            }))),
        ),
        command(
            "cmd_unknown_folder_choice",
            &[UnknownUnionMember],
            Command::MakeBot(pipa(FolderChoice::Unknown(raw(
                json!({ "kind": "x-unknown-choice", "copyOf": "Projetos/cartazes" }),
            )))),
        ),
        command(
            "cmd_unknown_folder_choice_bounds",
            &[LengthBounds, UnknownUnionMember],
            Command::EditBot(EditBot {
                folder: Some(heaviest_choice()),
                ..edit("bot_pipa")
            }),
        ),
        command(
            "cmd_read_bot_settings",
            &[],
            Command::ReadBotSettings(ReadBotSettings {
                bot_id: bot_id("bot_pipa"),
            }),
        ),
        command(
            "cmd_edit_bot_name",
            &[Absent],
            Command::EditBot(EditBot {
                name: Some(text("Pipa da Festa")),
                ..edit("bot_pipa")
            }),
        ),
        command(
            "cmd_edit_bot_whole",
            &[NestedUnion, Enum],
            Command::EditBot(EditBot {
                bot_id: bot_id("bot_pipa"),
                name: Some(text("Pipa da Festa")),
                job: Some(text("Party")),
                look: Some(look()),
                folder: Some(existing("Projetos/festa")),
                acts: Some(Acts::Directly),
                publishes: Some(Publishes::AsksAlways),
                strength: Some(Strength::Fastest),
            }),
        ),
        command(
            "cmd_edit_bot_bounds",
            &[LengthBounds, UnknownEnumValue],
            Command::EditBot(EditBot {
                bot_id: BotId(longest_id("bot", 0)),
                name: Some(longest()),
                job: Some(longest()),
                look: Some(longest_look()),
                folder: Some(FolderChoice::Use(UseFolder {
                    path: longest_path(),
                })),
                acts: Some(Acts::Unknown(longest_value())),
                publishes: Some(Publishes::Unknown(longest_value())),
                strength: Some(Strength::Unknown(longest_value())),
            }),
        ),
        command(
            "cmd_notice_bots",
            &[],
            Command::NoticeBots(NoticeBots {
                notices: list(vec![
                    seen("bot_pipa", "notice_1"),
                    seen("bot_gota", "notice_4"),
                ]),
            }),
        ),
        command(
            "cmd_notice_bots_bounds",
            &[LengthBounds],
            Command::NoticeBots(NoticeBots {
                notices: list(
                    (0..BOTS_MAX)
                        .map(|n| seen(&longest_id("bot", n), &longest_id("notice", n)))
                        .collect(),
                ),
            }),
        ),
        command(
            "cmd_read_folder_notices",
            &[],
            Command::ReadFolderNotices(ReadFolderNotices {
                bot_id: bot_id("bot_pipa"),
            }),
        ),
        command(
            "cmd_read_removed_bot_notices",
            &[Absent],
            Command::ReadRemovedBotNotices(ReadRemovedBotNotices { before: None }),
        ),
        command(
            "cmd_read_removed_bot_notices_older",
            &[LengthBounds],
            Command::ReadRemovedBotNotices(ReadRemovedBotNotices {
                before: Some(BotId(longest_id("bot", 0))),
            }),
        ),
        command(
            "cmd_pause_bot",
            &[],
            Command::PauseBot(PauseBot {
                bot_id: bot_id("bot_pipa"),
            }),
        ),
        command(
            "cmd_resume_bot",
            &[],
            Command::ResumeBot(ResumeBot {
                bot_id: bot_id("bot_pipa"),
            }),
        ),
        command(
            "cmd_remove_bot",
            &[],
            Command::RemoveBot(RemoveBot {
                bot_id: bot_id("bot_gota"),
            }),
        ),
        command(
            "cmd_read_removed_bots",
            &[Absent],
            Command::ReadRemovedBots(ReadRemovedBots { before: None }),
        ),
        command(
            "cmd_read_removed_bots_older",
            &[],
            Command::ReadRemovedBots(ReadRemovedBots {
                before: Some(bot_id("bot_gota")),
            }),
        ),
        command(
            "cmd_make_channel",
            &[],
            Command::MakeChannel(MakeChannel {
                space_id: space_id("sp_lume"),
                name: text("Equipe"),
                bot_ids: list(vec![bot_id("bot_bento"), bot_id("bot_pipa")]),
            }),
        ),
        command(
            "cmd_make_channel_bounds",
            &[LengthBounds],
            Command::MakeChannel(MakeChannel {
                space_id: SpaceId(longest_id("sp", 0)),
                name: longest(),
                bot_ids: list(
                    (0..CHANNEL_BOTS_MAX)
                        .map(|n| BotId(longest_id("bot", n)))
                        .collect(),
                ),
            }),
        ),
        command(
            "cmd_edit_channel_name",
            &[Absent],
            Command::EditChannel(EditChannel {
                channel_id: channel_id("ch_team"),
                name: Some(text("Festa")),
                bot_ids: None,
            }),
        ),
        command(
            "cmd_edit_channel_bots",
            &[Absent],
            Command::EditChannel(EditChannel {
                channel_id: channel_id("ch_team"),
                name: None,
                bot_ids: Some(list(vec![bot_id("bot_bento"), bot_id("bot_lola")])),
            }),
        ),
        command(
            "cmd_edit_channel_bounds",
            &[LengthBounds],
            Command::EditChannel(EditChannel {
                channel_id: ChannelId(longest_id("ch", 0)),
                name: Some(longest()),
                bot_ids: Some(list(
                    (0..CHANNEL_BOTS_MAX)
                        .map(|n| BotId(longest_id("bot", n)))
                        .collect(),
                )),
            }),
        ),
        command(
            "cmd_remove_channel",
            &[],
            Command::RemoveChannel(RemoveChannel {
                channel_id: channel_id("ch_team"),
            }),
        ),
        command(
            "cmd_make_space",
            &[],
            Command::MakeSpace(MakeSpace { name: text("Casa") }),
        ),
        command(
            "cmd_rename_space_bounds",
            &[LengthBounds],
            Command::RenameSpace(RenameSpace {
                space_id: SpaceId(longest_id("sp", 0)),
                name: longest(),
            }),
        ),
        command(
            "cmd_remove_space",
            &[],
            Command::RemoveSpace(RemoveSpace {
                space_id: space_id("sp_casa"),
            }),
        ),
        command(
            "cmd_post_message_to_one",
            &[],
            Command::PostMessage(PostMessage {
                channel_id: channel_id("ch_team"),
                text: text("Can you look at the list?"),
                attachments: list(vec![]),
                to: Some(list(vec![bot_id("bot_pipa")])),
            }),
        ),
        // The same as without `to`.
        command(
            "cmd_post_message_to_nobody_named",
            &[],
            Command::PostMessage(PostMessage {
                channel_id: channel_id("ch_team"),
                text: text("Good morning"),
                attachments: list(vec![]),
                to: Some(list(vec![])),
            }),
        ),
        command(
            "cmd_post_message_to_bounds",
            &[LengthBounds],
            Command::PostMessage(PostMessage {
                channel_id: channel_id("ch_team"),
                text: text("Good morning"),
                attachments: list(vec![]),
                to: Some(list(
                    (0..CHANNEL_BOTS_MAX)
                        .map(|n| BotId(longest_id("bot", n)))
                        .collect(),
                )),
            }),
        ),
    ]
}

fn events() -> Vec<Fixture> {
    use Case::*;
    let changed = |bot| Event::BotChanged(BotChanged { bot });
    let computer = |computer| Event::ComputerChanged(ComputerChanged { computer });
    vec![
        event(
            "evt_bot_changed_with_notice",
            &[Absent],
            140,
            changed(pipa_made()),
        ),
        event(
            "evt_bot_changed_paused_without_folder",
            &[Absent, Enum],
            141,
            changed(Bot {
                activity: BotActivity::Paused,
                paused: Some(true),
                trouble: Some(BotTrouble::FolderGone),
                folder_notice: None,
                ..pipa_made()
            }),
        ),
        event(
            "evt_bot_changed_made_in_file",
            &[Absent, Enum],
            142,
            changed(Bot {
                made_in_file: Some(true),
                trouble: Some(BotTrouble::CannotStart),
                folder_notice: None,
                ..pipa_made()
            }),
        ),
        event(
            "evt_bot_changed_bounds",
            &[LengthBounds, UnknownEnumValue],
            143,
            changed(Bot {
                bot_id: BotId(longest_id("bot", 0)),
                space_id: Some(SpaceId(longest_id("sp", 0))),
                trouble: Some(BotTrouble::Unknown(longest_value())),
                folder_notice: Some(longest_notice(0)),
                ..pipa_made()
            }),
        ),
        event(
            "evt_channel_changed",
            &[Null],
            144,
            Event::ChannelChanged(ChannelChanged { channel: team() }),
        ),
        event(
            "evt_channel_changed_left_with_none",
            &[],
            145,
            Event::ChannelChanged(ChannelChanged {
                channel: Channel {
                    bot_ids: list(vec![]),
                    ..team()
                },
            }),
        ),
        event(
            "evt_channel_changed_bounds",
            &[LengthBounds],
            146,
            Event::ChannelChanged(ChannelChanged {
                channel: Channel {
                    channel_id: ChannelId(longest_id("ch", 0)),
                    name: Some(longest()),
                    bot_ids: list(
                        (0..CHANNEL_BOTS_MAX)
                            .map(|n| BotId(longest_id("bot", n)))
                            .collect(),
                    ),
                    space_id: Some(SpaceId(longest_id("sp", 0))),
                    ..team()
                },
            }),
        ),
        event(
            "evt_channel_removed",
            &[],
            147,
            Event::ChannelRemoved(ChannelRemoved {
                channel_id: channel_id("ch_team"),
            }),
        ),
        event(
            "evt_bot_removed",
            &[NestedUnion],
            148,
            Event::BotRemoved(BotRemoved { bot: gota() }),
        ),
        // Again, once a device dismissed a notice: the next comes, and then none.
        event(
            "evt_bot_removed_next_notice",
            &[],
            149,
            Event::BotRemoved(BotRemoved { bot: vela() }),
        ),
        event(
            "evt_bot_removed_notice_dismissed",
            &[Absent],
            149,
            Event::BotRemoved(BotRemoved {
                bot: RemovedBot {
                    folder_notice: None,
                    ..gota()
                },
            }),
        ),
        event(
            "evt_bot_removed_without_messages",
            &[Absent, Null],
            150,
            Event::BotRemoved(BotRemoved { bot: fofa() }),
        ),
        event(
            "evt_bot_removed_bounds",
            &[LengthBounds, UnknownEnumValue],
            151,
            Event::BotRemoved(BotRemoved {
                bot: longest_removed(0),
            }),
        ),
        event(
            "evt_spaces_changed",
            &[],
            152,
            Event::SpacesChanged(SpacesChanged {
                spaces: list(spaces()),
            }),
        ),
        event(
            "evt_spaces_changed_bounds",
            &[LengthBounds],
            153,
            Event::SpacesChanged(SpacesChanged {
                spaces: list(most_spaces()),
            }),
        ),
        event(
            "evt_computer_unreachable",
            &[Enum],
            154,
            computer(ComputerState::Unreachable),
        ),
        event(
            "evt_computer_reachable",
            &[Enum],
            155,
            computer(ComputerState::Reachable),
        ),
        event(
            "evt_unknown_computer_state_bounds",
            &[LengthBounds, UnknownEnumValue],
            156,
            computer(ComputerState::Unknown(longest_value())),
        ),
    ]
}

fn replies() -> Vec<Fixture> {
    use Case::*;
    let longest_abilities = || {
        let more = (abilities().len()..ABILITIES_MAX)
            .map(|n| Ability::Unknown(text(&fill(&format!("x-unknown-{n}-"), UNKNOWN_VALUE_MAX))));
        abilities().into_iter().chain(more).collect()
    };
    let by = |id: &str, bot: &RemovedBot| {
        let author = bot_author(&bot.bot_id.0);
        Message {
            channel_id: channel_id("ch_team"),
            ..message(id, author, "Done", MessageState::Complete, None)
        }
    };
    vec![
        // A space on its first day: no bot yet, and a service that makes them.
        reply(
            "rpl_state_read_before_the_first_bot",
            &[],
            "cmd_read_state",
            Reply::StateRead(StateRead {
                spaces: Some(list(spaces()[..1].to_vec())),
                abilities: Some(list(vec![Ability::MakeBots])),
                ..empty_state()
            }),
        ),
        reply(
            "rpl_state_read_with_removed_bots",
            &[Absent, Null, Enum],
            "cmd_read_state",
            Reply::StateRead(StateRead {
                bots: list(vec![pipa_made()]),
                channels: list(vec![team()]),
                removed_bots: Some(list(vec![fofa(), gota()])),
                older_removed_bots: Some(true),
                removed_bot_notices: Some(list(vec![apart(&vela())])),
                older_removed_bot_notices: Some(true),
                had_bots: Some(true),
                computer: Some(ComputerState::Unreachable),
                abilities: Some(list(abilities())),
                ..empty_state()
            }),
        ),
        reply(
            "rpl_state_read_spaces_bounds",
            &[LengthBounds, UnknownEnumValue],
            "cmd_read_state",
            Reply::StateRead(StateRead {
                spaces: Some(list(most_spaces())),
                removed_bots: Some(list(removed_up_to(REMOVED_BOTS_MAX))),
                removed_bot_notices: Some(list(notices_up_to(REMOVED_BOT_NOTICES_MAX))),
                older_removed_bot_notices: Some(true),
                computer: Some(ComputerState::Unknown(longest_value())),
                abilities: Some(list(longest_abilities())),
                ..empty_state()
            }),
        ),
        reply(
            "rpl_messages_read_by_removed_bots",
            &[Absent],
            "cmd_read_messages_newest",
            page(
                vec![
                    by("m_1", &gota()),
                    Message {
                        channel_id: channel_id("ch_team"),
                        ..message("m_2", person(), "Thanks", MessageState::Complete, None)
                    },
                    by("m_3", &fofa()),
                    by("m_4", &gota()),
                ],
                vec![face(&gota()), face(&fofa())],
            ),
        ),
        reply(
            "rpl_messages_read_by_removed_bots_bounds",
            &[LengthBounds, UnknownEnumValue],
            "cmd_read_messages_newest",
            page(
                (0..PAGE_REMOVED_BOTS_MAX)
                    .map(|n| by(&format!("m_{n}"), &longest_removed(n)))
                    .collect(),
                (0..PAGE_REMOVED_BOTS_MAX)
                    .map(|n| face(&longest_removed(n)))
                    .collect(),
            ),
        ),
        reply(
            "rpl_ended_requests_read_by_removed_bots",
            &[Absent],
            "cmd_read_ended_requests_newest",
            ended_by(vec![gota(), fofa()]),
        ),
        reply(
            "rpl_ended_requests_read_by_removed_bots_bounds",
            &[LengthBounds, UnknownEnumValue],
            "cmd_read_ended_requests_newest",
            ended_by((0..PAGE_REMOVED_BOTS_MAX).map(longest_removed).collect()),
        ),
        reply(
            "rpl_folders_read",
            &[Absent, Enum, UnknownEnumValue],
            "cmd_read_folders",
            Reply::FoldersRead(FoldersRead {
                folders: list(vec![
                    entry("FoldBots", FolderState::HoldsBot, None),
                    entry("Projetos", FolderState::OpenOnly, None),
                    entry("cartazes de São João", FolderState::Free, None),
                    FolderEntry {
                        git: true,
                        ..entry("loja", FolderState::Free, None)
                    },
                    entry("site", FolderState::TakenByBot, Some("bot_bento")),
                    entry(
                        "x-unknown",
                        FolderState::Unknown(text("x-unknown-state")),
                        None,
                    ),
                ]),
                more: false,
            }),
        ),
        reply(
            "rpl_folders_read_empty",
            &[],
            "cmd_read_folders_next_page",
            Reply::FoldersRead(FoldersRead {
                folders: list(vec![]),
                more: false,
            }),
        ),
        reply(
            "rpl_folders_read_bounds",
            &[LengthBounds, UnknownEnumValue],
            "cmd_read_folders",
            Reply::FoldersRead(FoldersRead {
                folders: list(
                    (1..FOLDERS_MAX)
                        .map(|n| entry(&format!("{n:03}"), FolderState::Free, None))
                        .chain([FolderEntry {
                            name: longest_name(),
                            state: FolderState::Unknown(longest_value()),
                            git: true,
                            bot_id: Some(BotId(longest_id("bot", 0))),
                        }])
                        .collect(),
                ),
                more: true,
            }),
        ),
        // The name asked was taken by another folder.
        reply(
            "rpl_bot_made",
            &[],
            "cmd_make_bot_fresh",
            Reply::BotMade(BotMade {
                bot_id: bot_id("bot_pipa"),
                channel_id: channel_id("ch_pipa"),
                folder: path("FoldBots/convites-2"),
            }),
        ),
        reply(
            "rpl_bot_made_bounds",
            &[LengthBounds],
            "cmd_make_bot_make_bounds",
            Reply::BotMade(BotMade {
                bot_id: BotId(longest_id("bot", 0)),
                channel_id: ChannelId(longest_id("ch", 0)),
                folder: longest_path(),
            }),
        ),
        reply(
            "rpl_bot_settings_read",
            &[Enum],
            "cmd_read_bot_settings",
            settings(Acts::Directly, Publishes::AsksAlways, Strength::Strongest),
        ),
        reply(
            "rpl_bot_settings_read_bounds",
            &[LengthBounds, UnknownEnumValue],
            "cmd_read_bot_settings",
            Reply::BotSettingsRead(BotSettingsRead {
                bot_id: BotId(longest_id("bot", 0)),
                settings: BotSettings {
                    folder: longest_path(),
                    acts: Acts::Unknown(longest_value()),
                    publishes: Publishes::Unknown(longest_value()),
                    strength: Strength::Unknown(longest_value()),
                },
            }),
        ),
        reply(
            "rpl_removed_bots_read",
            &[Absent, Null],
            "cmd_read_removed_bots",
            Reply::RemovedBotsRead(RemovedBotsRead {
                position: Uint64(157),
                removed_bots: list(vec![fofa(), gota()]),
                has_older: false,
            }),
        ),
        reply(
            "rpl_removed_bots_read_bounds",
            &[LengthBounds, UnknownEnumValue],
            "cmd_read_removed_bots_older",
            Reply::RemovedBotsRead(RemovedBotsRead {
                position: Uint64(158),
                removed_bots: list(removed_up_to(REMOVED_BOTS_PAGE_MAX)),
                has_older: true,
            }),
        ),
        reply(
            "rpl_folder_notices_read",
            &[],
            "cmd_read_folder_notices",
            Reply::FolderNoticesRead(FolderNoticesRead {
                bot_id: bot_id("bot_pipa"),
                notices: list(vec![
                    FolderNotice {
                        waiting: 1,
                        ..notice()
                    },
                    FolderNotice {
                        notice_id: FolderNoticeId("notice_4".into()),
                        client_id: ClientId("cl_web".into()),
                        device_name: text("Chrome on Linux"),
                        folder_name: FolderName("contas".into()),
                        at: at("09:35:00"),
                        waiting: 0,
                    },
                ]),
            }),
        ),
        reply(
            "rpl_folder_notices_read_none",
            &[],
            "cmd_read_folder_notices",
            Reply::FolderNoticesRead(FolderNoticesRead {
                bot_id: bot_id("bot_pipa"),
                notices: list(vec![]),
            }),
        ),
        reply(
            "rpl_folder_notices_read_bounds",
            &[LengthBounds],
            "cmd_read_folder_notices",
            Reply::FolderNoticesRead(FolderNoticesRead {
                bot_id: BotId(longest_id("bot", 0)),
                notices: list((0..FOLDER_NOTICES_MAX).map(longest_notice).collect()),
            }),
        ),
        reply(
            "rpl_removed_bot_notices_read",
            &[],
            "cmd_read_removed_bot_notices",
            Reply::RemovedBotNoticesRead(RemovedBotNoticesRead {
                position: Uint64(159),
                notices: list(vec![apart(&vela()), apart(&gota())]),
                has_older: false,
            }),
        ),
        reply(
            "rpl_removed_bot_notices_read_bounds",
            &[LengthBounds, UnknownEnumValue],
            "cmd_read_removed_bot_notices_older",
            Reply::RemovedBotNoticesRead(RemovedBotNoticesRead {
                position: Uint64(160),
                notices: list(notices_up_to(REMOVED_BOT_NOTICES_PAGE_MAX)),
                has_older: true,
            }),
        ),
        reply(
            "rpl_channel_made",
            &[],
            "cmd_make_channel",
            Reply::ChannelMade(ChannelMade {
                channel_id: channel_id("ch_team"),
            }),
        ),
        reply(
            "rpl_space_made",
            &[],
            "cmd_make_space",
            Reply::SpaceMade(SpaceMade {
                space_id: space_id("sp_casa"),
            }),
        ),
    ]
}

fn refusals() -> Vec<Fixture> {
    use CommandRejection::*;
    vec![
        // A bot has the name.
        reply(
            "rpl_rejected_name_taken",
            &[Case::Enum],
            "cmd_make_bot_fresh",
            Reply::CommandRejected(CommandRejected {
                reason: NameTaken,
                folder_problem: None,
                bot_id: Some(bot_id("bot_pipa")),
            }),
        ),
        // A space has it.
        rejected(
            "rpl_rejected_name_taken_by_a_space",
            "cmd_make_space",
            NameTaken,
        ),
        rejected(
            "rpl_rejected_computer_unreachable",
            "cmd_make_bot_fresh",
            ComputerUnreachable,
        ),
        rejected(
            "rpl_rejected_computer_full",
            "cmd_make_bot_fresh",
            ComputerFull,
        ),
        rejected("rpl_rejected_bot_working", "cmd_edit_bot_whole", BotWorking),
        rejected(
            "rpl_rejected_login_may_not_publish",
            "cmd_make_bot_use",
            LoginMayNotPublish,
        ),
        rejected(
            "rpl_rejected_made_in_file",
            "cmd_read_bot_settings",
            MadeInFile,
        ),
        rejected("rpl_rejected_too_many", "cmd_make_channel", TooMany),
        rejected(
            "rpl_rejected_waiting_full",
            "cmd_post_message_to_one",
            WaitingFull,
        ),
        rejected(
            "rpl_rejected_notices_full",
            "cmd_edit_bot_whole",
            NoticesFull,
        ),
        rejected(
            "rpl_rejected_space_not_empty",
            "cmd_remove_space",
            SpaceNotEmpty,
        ),
        folder_refused("rpl_folder_refused_missing", FolderProblem::Missing, None),
        folder_refused("rpl_folder_refused_exists", FolderProblem::Exists, None),
        folder_refused(
            "rpl_folder_refused_top_folder",
            FolderProblem::TopFolder,
            None,
        ),
        folder_refused(
            "rpl_folder_refused_taken_by_bot",
            FolderProblem::TakenByBot,
            Some("bot_bento"),
        ),
        folder_refused(
            "rpl_folder_refused_not_allowed",
            FolderProblem::NotAllowed,
            None,
        ),
        folder_refused(
            "rpl_folder_refused_others_can_write",
            FolderProblem::OthersCanWrite,
            None,
        ),
        folder_refused(
            "rpl_folder_refused_cannot_work",
            FolderProblem::CannotWork,
            None,
        ),
        folder_refused(
            "rpl_folder_refused_unknown_problem_bounds",
            FolderProblem::Unknown(longest_value()),
            Some(&longest_id("bot", 0)),
        ),
    ]
}
