//! Fixtures for the files that stand in a message: every state, every reason one cannot be had, and what a
//! client sends to get one.

use super::bots::{longest_id, longest_value};
use super::devices::body;
use super::screens::message;
use super::{Case, Envelope, Fixture, command, event, list, reply, text};
use client_contract::bounds::*;
use client_contract::*;

const WORDS: &str = "Pronto. O indicador parado O indicador girando";

fn file(n: usize, at: u32, length: u32, state: FileState) -> MessageFile {
    MessageFile {
        file_id: FileId(format!("file_{n}")),
        at,
        length,
        state,
        picture: None,
        missing: None,
    }
}

fn ready(n: usize, at: u32, length: u32) -> MessageFile {
    MessageFile {
        picture: Some(Picture {
            media_type: text("image/png"),
            size_bytes: Uint64(48_213),
            width: 1280,
            height: 720,
        }),
        ..file(n, at, length, FileState::Ready)
    }
}

fn missing(n: usize, at: u32, length: u32, why: FileMissing) -> MessageFile {
    MessageFile {
        missing: Some(why),
        ..file(n, at, length, FileState::Missing)
    }
}

/// A file with every field at its longest.
pub fn longest_file(n: usize) -> MessageFile {
    MessageFile {
        file_id: FileId(longest_id("file", n)),
        at: u32::MAX,
        length: u32::MAX,
        state: FileState::Unknown(longest_value()),
        picture: Some(Picture {
            media_type: text(&"m".repeat(MEDIA_TYPE_MAX)),
            size_bytes: Uint64(u64::MAX),
            width: u32::MAX,
            height: u32::MAX,
        }),
        missing: Some(FileMissing::Unknown(longest_value())),
    }
}

fn with_files(count: u32) -> Message {
    let author = Author::Bot(BotAuthor {
        bot_id: BotId("bot_bento".into()),
    });
    Message {
        file_count: Some(count),
        ..message("m_9", author, WORDS, MessageState::Complete, None)
    }
}

fn changed(name: &'static str, cases: &[Case], files: Vec<MessageFile>) -> Fixture {
    event(
        name,
        cases,
        211,
        Event::MessageFilesChanged(MessageFilesChanged {
            message_id: MessageId("m_9".into()),
            channel_id: ChannelId("ch_bento".into()),
            files: list(files),
        }),
    )
}

fn read(name: &'static str, cases: &[Case], files: Vec<MessageFile>) -> Fixture {
    reply(
        name,
        cases,
        "cmd_read_message_files",
        Reply::MessageFilesRead(MessageFilesRead {
            position: Uint64(211),
            channel_id: ChannelId("ch_bento".into()),
            message_id: MessageId("m_9".into()),
            files: list(files),
        }),
    )
}

pub fn all() -> Vec<Fixture> {
    use Case::*;
    let mut fixtures = vec![
        event(
            "evt_message_created_with_files",
            &[Absent],
            210,
            Event::MessageCreated(MessageCreated {
                message: with_files(2),
            }),
        ),
        event(
            "evt_message_created_file_count_bounds",
            &[IntegerBounds],
            210,
            Event::MessageCreated(MessageCreated {
                message: with_files(u32::MAX),
            }),
        ),
        event(
            "evt_message_created_file_count_zero",
            &[IntegerBounds],
            210,
            Event::MessageCreated(MessageCreated {
                message: with_files(0),
            }),
        ),
        // The least a picture says: a service sends no such file, and a reader takes it.
        changed(
            "evt_message_files_changed_zero",
            &[IntegerBounds],
            vec![MessageFile {
                picture: Some(Picture {
                    media_type: text(""),
                    size_bytes: Uint64(0),
                    width: 0,
                    height: 0,
                }),
                ..file(1, 0, 0, FileState::Ready)
            }],
        ),
        command(
            "cmd_read_message_files",
            &[],
            Command::ReadMessageFiles(ReadMessageFiles {
                channel_id: ChannelId("ch_bento".into()),
                message_id: MessageId("m_9".into()),
            }),
        ),
        read(
            "rpl_message_files_read",
            &[Enum, Absent],
            vec![ready(1, 8, 18), file(2, 27, 19, FileState::Coming)],
        ),
        read(
            "rpl_message_files_read_bounds",
            &[LengthBounds, UnknownEnumValue, U64Max, IntegerBounds],
            (0..MESSAGE_FILES_MAX).map(longest_file).collect(),
        ),
        changed(
            "evt_message_files_changed_ready",
            &[Enum],
            vec![ready(1, 8, 18), ready(2, 27, 19)],
        ),
        changed("evt_message_files_changed_none", &[LengthBounds], vec![]),
        changed(
            "evt_message_files_changed_bounds",
            &[LengthBounds, UnknownEnumValue, U64Max, IntegerBounds],
            (0..MESSAGE_FILES_MAX).map(longest_file).collect(),
        ),
        body(
            "http_file_request",
            Envelope::FileRequest,
            &[],
            &FileRequest {
                key: ClientKey("Kq3vR8sT1uW5xY9zA2bC4dE6fG7hJ0kL".into()),
                file_id: FileId("file_1".into()),
            },
        ),
    ];
    let reasons = [
        ("not_found", FileMissing::NotFound),
        ("outside", FileMissing::Outside),
        ("not_shown", FileMissing::NotShown),
        ("too_large", FileMissing::TooLarge),
        ("no_room", FileMissing::NoRoom),
        ("removed", FileMissing::Removed),
        ("unavailable", FileMissing::Unavailable),
    ];
    fixtures.extend(reasons.map(|(name, why)| {
        let name = format!("evt_message_files_changed_{name}").leak();
        changed(name, &[Enum], vec![missing(1, 8, 18, why)])
    }));
    fixtures
}
