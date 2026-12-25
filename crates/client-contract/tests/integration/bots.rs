//! Bots, channels, and spaces made from the app, on the wire: a folder is named from the owner's
//! home on and never by its real path, no name of one reaches a formatted string, and an older
//! reader takes everything version 5 adds.

use client_contract::bounds::*;
use client_contract::*;
use serde_json::{Value, json};

const AT: &str = "2026-12-23T10:00:00.123456789Z";

fn event(event: Value) -> Result<Event, FrameError> {
    let frame = json!({ "seq": u64::MAX.to_string(), "at": AT, "event": event });
    EventEnvelope::from_text(&frame.to_string()).map(|e| e.event)
}

fn reply(reply: Value) -> Result<Reply, FrameError> {
    let frame = json!({ "commandId": "cmd_1", "at": AT, "reply": reply });
    ReplyEnvelope::from_text(&frame.to_string()).map(|r| r.reply)
}

fn command(command: Value) -> Result<Command, FrameError> {
    let frame = json!({ "commandId": "cmd_1", "command": command });
    CommandEnvelope::from_text(&frame.to_string()).map(|c| c.command)
}

fn read_folders(path: &str) -> Result<Command, FrameError> {
    command(json!({ "type": "readFolders", "path": path }))
}

fn listed(name: &str) -> Result<Reply, FrameError> {
    reply(
        json!({ "type": "foldersRead", "folders": [{ "name": name, "state": "free", "git": false }], "more": false }),
    )
}

#[test]
fn a_folder_is_named_from_the_home_on() {
    let longest = "x".repeat(FOLDER_PATH_MAX);
    for path in [
        "a",
        "Projetos/cartazes",
        "Projetos/cartazes de São João/2026",
        ".ssh",
        "a/.git",
        "..a",
        "...",
        "a/.../b",
        "a.",
        "a..",
        " ",
        "~",
        "C:\\Users",
        "a\nb/c",
        "😀/😀",
        longest.as_str(),
    ] {
        assert!(read_folders(path).is_ok(), "{path:?} is a path");
    }
    // The format counts characters, takes what only looks like a `/`, and tells apart two ways to
    // write one letter: the computer has the last word on a name.
    let bytes = "ç".repeat(FOLDER_NAME_MAX);
    for path in [
        "a\u{2215}b",
        "a\u{ff0f}..",
        "caf\u{e9}",
        "cafe\u{301}",
        &bytes,
    ] {
        let Ok(Command::ReadFolders(read)) = read_folders(path) else {
            panic!("{path:?} is a path");
        };
        assert_eq!(read.path.map(|p| p.0).as_deref(), Some(path));
    }
    let long = "x".repeat(FOLDER_PATH_MAX + 1);
    for path in [
        "",
        "/",
        "/home/owner",
        "/home/owner/Projetos",
        "a/",
        "a//b",
        ".",
        "..",
        "./a",
        "../a",
        "a/.",
        "a/..",
        "a/./b",
        "a/../b",
        "\0",
        "a\0",
        ".\0",
        "a/b\0c",
        "a/..\0",
        long.as_str(),
    ] {
        assert!(read_folders(path).is_err(), "{path:?} is no path");
    }
}

#[test]
fn a_folders_name_is_one_name_and_never_a_path() {
    let fresh = |name: &str| {
        serde_json::from_value::<FolderChoice>(json!({ "kind": "fresh", "name": name })).is_ok()
    };
    let after = |name: &str| command(json!({ "type": "readFolders", "after": name })).is_ok();
    for name in ["a", ".git", "..a", "...", "a b", "~", "😀", "a\nb"] {
        assert!(
            listed(name).is_ok() && fresh(name) && after(name),
            "{name:?}"
        );
    }
    for name in [
        "",
        ".",
        "..",
        "/",
        "a/b",
        "/home/owner/Projetos",
        "Projetos/cartazes",
        "a/",
        "\0",
        "a\0b",
        "..\0",
    ] {
        assert!(
            listed(name).is_err() && !fresh(name) && !after(name),
            "{name:?}"
        );
    }
    let name = |length: usize| "x".repeat(length);
    assert!(listed(&name(FOLDER_NAME_MAX)).is_ok() && after(&name(FOLDER_NAME_MAX)));
    assert!(listed(&name(FOLDER_NAME_MAX + 1)).is_err() && !after(&name(FOLDER_NAME_MAX + 1)));
    assert!(fresh(&name(NEW_FOLDER_NAME_MAX)) && !fresh(&name(NEW_FOLDER_NAME_MAX + 1)));
}

/// What a leak would show. No word of a type or of an error holds it.
const FOLDER: &str = "QQfolder";

fn frames_with(folder: &str) -> [Value; 12] {
    let notice = json!({
        "noticeId": "notice_1", "clientId": "cl_1", "deviceName": "Safari", "folderName": folder, "at": AT, "waiting": 0,
    });
    let choice = |kind: &str, field: &str| json!({ "kind": kind, field: folder });
    let make = |choice: Value| {
        json!({
            "type": "makeBot", "spaceId": "sp_1", "name": "Pipa", "job": "Invitations", "look": look(),
            "folder": choice, "acts": "directly", "publishes": "asksAlways", "strength": "strongest",
        })
    };
    [
        json!({ "event": { "type": "botRemoved", "bot": {
            "botId": "bot_1", "name": "Pipa", "look": look(), "spaceId": "sp_1", "channelId": "ch_1", "removedAt": AT,
            "lastMessage": null,
            "folderNotice": notice,
        } } }),
        json!({ "reply": { "type": "folderNoticesRead", "botId": "bot_1", "notices": [notice] } }),
        json!({ "reply": { "type": "removedBotNoticesRead", "position": "1", "hasOlder": false, "notices": [
            { "bot": { "botId": "bot_1", "name": "Pipa", "look": look() }, "notice": notice },
        ] } }),
        json!({ "command": { "type": "readFolders", "path": folder } }),
        json!({ "command": { "type": "readFolders", "after": folder } }),
        json!({ "command": make(choice("fresh", "name")) }),
        json!({ "command": make(choice("make", "path")) }),
        json!({ "command": make(choice("use", "path")) }),
        json!({ "command": { "type": "editBot", "botId": "bot_1", "folder": choice("use", "path") } }),
        json!({ "reply": { "type": "foldersRead", "folders": [{ "name": folder, "state": "free", "git": true }], "more": false } }),
        json!({ "reply": { "type": "botMade", "botId": "bot_1", "channelId": "ch_1", "folder": folder } }),
        json!({ "reply": { "type": "botSettingsRead", "botId": "bot_1", "settings": {
            "folder": folder, "acts": "directly", "publishes": "asksAlways", "strength": "strongest",
        } } }),
    ]
}

/// Reads a frame, and gives what `Debug` writes of it.
fn debug_of(frame: &Value) -> Result<String, String> {
    let mut frame = frame.clone();
    if frame["event"].is_object() {
        frame["seq"] = json!("1");
    } else {
        frame["commandId"] = json!("cmd_1");
    }
    let shown = if frame["command"].is_object() {
        CommandEnvelope::from_text(&frame.to_string()).map(|c| format!("{c:?} {c:#?}"))
    } else {
        frame["at"] = json!(AT);
        ServiceFrame::from_text(&frame.to_string()).map(|r| format!("{r:?} {r:#?}"))
    };
    shown.map_err(|e| format!("{e} {e:?}"))
}

#[test]
fn the_name_of_a_folder_never_reaches_a_formatted_string() {
    for frame in frames_with(FOLDER) {
        let shown = debug_of(&frame).unwrap_or_else(|e| panic!("{frame}: {e}"));
        assert!(!shown.contains(FOLDER), "{shown}");
        assert!(shown.contains("[redacted]"), "{shown}");
    }
    // A real path is refused in each of these places, and the error does not quote it.
    for frame in frames_with(&format!("/home/{FOLDER}")) {
        let error = debug_of(&frame).expect_err("a real path was taken");
        assert!(!error.contains(FOLDER), "{error}");
    }
    let unknown = json!({ "kind": "x-unknown-choice", "path": format!("/home/{FOLDER}") });
    let kept: FolderChoice = serde_json::from_value(unknown).expect("an unknown choice");
    assert!(!format!("{kept:?}").contains(FOLDER), "{kept:?}");
}

/// The fields that hold a value of one of `targets`, as `Type.field`.
fn holders(schema: &Value, targets: &[&str]) -> Vec<String> {
    fn holds(value: &Value, targets: &[&str]) -> bool {
        match value {
            Value::Object(fields) => {
                let target = fields.get("$ref").and_then(Value::as_str);
                target.is_some_and(|t| targets.contains(&t.trim_start_matches("#/$defs/")))
                    || fields.values().any(|v| holds(v, targets))
            }
            Value::Array(items) => items.iter().any(|v| holds(v, targets)),
            _ => false,
        }
    }
    let mut found = vec![];
    for (name, def) in schema["$defs"].as_object().expect("$defs") {
        for (field, p) in def["properties"].as_object().into_iter().flatten() {
            if holds(p, targets) {
                found.push(format!("{name}.{field}"));
            }
        }
    }
    found.sort();
    found
}

/// Where the name of a folder may stand. A new field that holds one is a decision, made here too:
/// in an event or in the state it reaches every client, as the last name in a notice does.
#[test]
fn a_folder_is_named_only_where_the_contract_says() {
    let schema = schema();
    assert_eq!(
        holders(&schema, &["FolderPath", "FolderName", "NewFolderName"]),
        [
            "BotMade.folder",
            "BotSettings.folder",
            "FolderEntry.name",
            "FolderNotice.folderName",
            "FreshFolder.name",
            "MakeFolder.path",
            "ReadFolders.after",
            "ReadFolders.path",
            "UseFolder.path",
        ]
    );
}

fn look() -> Value {
    let value = "v".repeat(UNKNOWN_VALUE_MAX);
    json!({ "shape": value, "color": value, "eyes": value, "mouth": value, "cheek": value, "temperament": value })
}

fn id() -> String {
    "i".repeat(ID_MAX)
}

fn notice() -> Value {
    json!({
        "noticeId": id(), "clientId": id(), "deviceName": "n".repeat(DEVICE_NAME_MAX),
        "folderName": "f".repeat(FOLDER_NAME_MAX), "at": AT, "waiting": u32::MAX,
    })
}

/// The preview of a message whose author is of a kind the reader does not know, at its weight.
fn preview() -> Value {
    let author =
        json!({ "kind": "x-unknown-author", "a": "a".repeat(UNKNOWN_AUTHOR.weight - 1 - 21 - 2) });
    json!({ "messageId": id(), "author": author, "sentAt": AT, "text": "t".repeat(PREVIEW_MAX) })
}

/// A removed bot with every field there, each at its bound.
fn removed_bot() -> Value {
    json!({
        "botId": id(), "name": "n".repeat(BOT_NAME_MAX), "job": "j".repeat(BOT_JOB_MAX), "look": look(),
        "spaceId": id(), "channelId": id(), "removedAt": AT, "lastMessage": preview(), "folderNotice": notice(),
    })
}

fn channel() -> Value {
    json!({
        "channelId": id(), "name": "n".repeat(NAME_MAX), "botIds": vec![id(); CHANNEL_BOTS_MAX],
        "unread": u32::MAX, "readUpTo": id(), "lastMessage": preview(), "spaceId": id(),
    })
}

fn space() -> Value {
    json!({ "spaceId": id(), "name": "n".repeat(SPACE_NAME_MAX) })
}

/// The same member under a kind of as many characters that this build does not know, which is what
/// it is to an older reader.
fn as_unknown(member: &Value) -> Value {
    let mut member = member.clone();
    let length = member["type"].as_str().expect("a type").len();
    member["type"] = json!(format!("{:-<length$}", "x-un"));
    member
}

/// A reader of version 4 or older keeps an event or a reply it does not know up to a weight, and
/// refuses the frame past it, which would close its connection.
#[test]
fn an_older_client_takes_every_new_event_at_its_largest() {
    for new in [
        json!({ "type": "channelChanged", "channel": channel() }),
        json!({ "type": "channelRemoved", "channelId": id() }),
        json!({ "type": "botRemoved", "bot": removed_bot() }),
        json!({ "type": "spacesChanged", "spaces": vec![space(); SPACES_MAX] }),
        json!({ "type": "computerChanged", "computer": "v".repeat(UNKNOWN_VALUE_MAX) }),
    ] {
        let known = event(new.clone()).unwrap_or_else(|e| panic!("{}: {e}", new["type"]));
        assert!(!matches!(known, Event::Unknown(_)), "{}", new["type"]);
        let older = event(as_unknown(&new)).unwrap_or_else(|e| panic!("{}: {e}", new["type"]));
        assert!(matches!(older, Event::Unknown(_)), "{}", new["type"]);
    }
}

#[test]
fn an_older_reader_keeps_every_new_reply_at_its_largest() {
    let entry = json!({ "name": "n".repeat(FOLDER_NAME_MAX), "state": "v".repeat(UNKNOWN_VALUE_MAX), "git": false, "botId": id() });
    let folders = |n: usize| json!({ "type": "foldersRead", "folders": vec![entry.clone(); n], "more": true });
    let removed = |n: usize| {
        json!({
            "type": "removedBotsRead", "position": u64::MAX.to_string(),
            "removedBots": vec![removed_bot(); n], "hasOlder": true,
        })
    };
    let apart = json!({
        "bot": { "botId": id(), "name": "n".repeat(BOT_NAME_MAX), "job": "j".repeat(BOT_JOB_MAX), "look": look() },
        "notice": notice(),
    });
    let notices = |n: usize| {
        json!({
            "type": "removedBotNoticesRead", "position": u64::MAX.to_string(),
            "notices": vec![apart.clone(); n], "hasOlder": true,
        })
    };
    let path = "p".repeat(FOLDER_PATH_MAX);
    let value = "v".repeat(UNKNOWN_VALUE_MAX);
    for new in [
        folders(FOLDERS_MAX),
        removed(REMOVED_BOTS_PAGE_MAX),
        notices(REMOVED_BOT_NOTICES_PAGE_MAX),
        json!({ "type": "folderNoticesRead", "botId": id(), "notices": vec![notice(); FOLDER_NOTICES_MAX] }),
        json!({ "type": "botMade", "botId": id(), "channelId": id(), "folder": path }),
        json!({ "type": "botSettingsRead", "botId": id(), "settings": {
            "folder": path, "acts": value, "publishes": value, "strength": value,
        } }),
        json!({ "type": "channelMade", "channelId": id() }),
        json!({ "type": "spaceMade", "spaceId": id() }),
    ] {
        let known = reply(new.clone()).unwrap_or_else(|e| panic!("{}: {e}", new["type"]));
        assert!(!matches!(known, Reply::Unknown(_)), "{}", new["type"]);
        let older = reply(as_unknown(&new)).unwrap_or_else(|e| panic!("{}: {e}", new["type"]));
        assert!(matches!(older, Reply::Unknown(_)), "{}", new["type"]);
    }
    // Why the pages are not the 200 folders and the 50 bots the screens would like.
    assert!(reply(as_unknown(&folders(200))).is_err());
    assert!(reply(as_unknown(&removed(50))).is_err());
}

/// The service is the older reader here: it answers `unknownCommand`, and does not close.
#[test]
fn an_older_service_keeps_every_new_command_at_its_largest() {
    let value = "v".repeat(UNKNOWN_VALUE_MAX);
    let choice = json!({ "kind": "use", "path": "p".repeat(FOLDER_PATH_MAX) });
    let (name, job) = ("n".repeat(BOT_NAME_MAX), "j".repeat(BOT_JOB_MAX));
    let ids = |n: usize| vec![id(); n];
    for new in [
        json!({ "type": "readFolders", "path": "p".repeat(FOLDER_PATH_MAX), "after": "a".repeat(FOLDER_NAME_MAX) }),
        json!({
            "type": "makeBot", "spaceId": id(), "name": name, "job": job, "look": look(), "folder": choice,
            "acts": value, "publishes": value, "strength": value, "role": "r".repeat(BOT_ROLE_MAX),
        }),
        json!({ "type": "readBotSettings", "botId": id() }),
        json!({
            "type": "editBot", "botId": id(), "name": name, "job": job, "look": look(), "folder": choice,
            "acts": value, "publishes": value, "strength": value,
        }),
        json!({ "type": "noticeBots", "notices": vec![json!({ "botId": id(), "noticeId": id() }); BOTS_MAX] }),
        json!({ "type": "readFolderNotices", "botId": id() }),
        json!({ "type": "readRemovedBotNotices", "before": id() }),
        json!({ "type": "pauseBot", "botId": id() }),
        json!({ "type": "resumeBot", "botId": id() }),
        json!({ "type": "removeBot", "botId": id() }),
        json!({ "type": "readRemovedBots", "before": id() }),
        json!({ "type": "makeChannel", "spaceId": id(), "name": "n".repeat(NAME_MAX), "botIds": ids(CHANNEL_BOTS_MAX) }),
        json!({ "type": "editChannel", "channelId": id(), "name": "n".repeat(NAME_MAX), "botIds": ids(CHANNEL_BOTS_MAX) }),
        json!({ "type": "removeChannel", "channelId": id() }),
        json!({ "type": "makeSpace", "name": "n".repeat(SPACE_NAME_MAX) }),
        json!({ "type": "renameSpace", "spaceId": id(), "name": "n".repeat(SPACE_NAME_MAX) }),
        json!({ "type": "removeSpace", "spaceId": id() }),
    ] {
        let known = command(new.clone()).unwrap_or_else(|e| panic!("{}: {e}", new["type"]));
        assert!(!matches!(known, Command::Unknown(_)), "{}", new["type"]);
        let older = command(as_unknown(&new)).unwrap_or_else(|e| panic!("{}: {e}", new["type"]));
        assert!(matches!(older, Command::Unknown(_)), "{}", new["type"]);
    }
}

/// The central service tells a command sent again from another by the digest of what it writes, so
/// a message that names nobody is written as version 4 wrote it, byte for byte.
#[test]
fn a_message_that_names_nobody_is_written_as_before() {
    let before = r#"{"type":"postMessage","channelId":"ch_1","text":"Oi","attachments":[]}"#;
    let read: Command = serde_json::from_str(before).expect("a message");
    assert_eq!(serde_json::to_string(&read).expect("JSON"), before);
    let Command::PostMessage(PostMessage { to, .. }) = &read else {
        panic!("{read:?}");
    };
    assert_eq!(to, &None);
}

/// A decoder counts no least number of items: the service answers `invalid`, and the client hears
/// it on a connection that stays.
#[test]
fn a_list_too_short_is_the_services_to_refuse() {
    for short in [
        json!({ "type": "noticeBots", "notices": [] }),
        json!({ "type": "makeChannel", "spaceId": "sp_1", "name": "Equipe", "botIds": ["bot_1"] }),
        json!({ "type": "editChannel", "channelId": "ch_1" }),
        json!({ "type": "editBot", "botId": "bot_1" }),
        json!({ "type": "postMessage", "channelId": "ch_1", "text": "Oi", "attachments": [], "to": [] }),
    ] {
        assert!(command(short.clone()).is_ok(), "{short}");
    }
}

/// A later version adds abilities, and a client of this one must read the state that lists them.
#[test]
fn a_state_lists_up_to_32_abilities() {
    let state = |count: usize| {
        let abilities: Vec<String> = (0..count).map(|n| format!("x-unknown-{n}")).collect();
        reply(json!({
            "type": "stateRead", "position": "1", "space": { "name": "Lume" }, "owner": "p_owner",
            "bots": [], "channels": [], "requests": [], "away": null, "abilities": abilities,
        }))
    };
    let Ok(Reply::StateRead(read)) = state(32) else {
        panic!("a state with 32 abilities was refused");
    };
    assert_eq!(read.abilities.map(|a| a.len()), Some(32));
    assert!(state(33).is_err());
}
