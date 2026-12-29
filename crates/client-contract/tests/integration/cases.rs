//! The rules no frame carries, against `cases.json`. TypeScript and Dart read the same file
//! (`check/cases.mjs`, `tool/cases.dart`).

use client_contract::*;
use serde_json::{Value, json};

fn cases() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/cases.json");
    let text = std::fs::read_to_string(path).expect("cases.json");
    serde_json::from_str(&text).expect("JSON")
}

#[test]
fn every_text_is_blank_or_not_as_recorded() {
    let cases = cases();
    let list = cases["blank"].as_array().expect("blank");
    assert!(!list.is_empty());
    for case in list {
        let text = case["text"].as_str().expect("text");
        assert_eq!(is_blank(text), case["blank"], "{text:?}");
    }
}

/// The cases hold both ends of every range and the characters around them, so a list that differs
/// by one character in any language fails.
#[test]
fn the_cases_hold_the_edges_of_every_blank_range() {
    let cases = cases();
    let held: Vec<&str> = cases["blank"]
        .as_array()
        .expect("blank")
        .iter()
        .filter_map(|c| c["text"].as_str())
        .collect();
    for (first, last) in BLANK {
        for point in [first - 1, first, last, last + 1] {
            let text = char::from_u32(point).expect("a character").to_string();
            assert!(held.contains(&text.as_str()), "no case for U+{point:04X}");
        }
    }
}

#[test]
fn every_close_reason_is_recorded_with_its_code() {
    let recorded = cases()["closeReasons"]["known"].clone();
    let written: Vec<Value> = CloseReason::ALL
        .iter()
        .map(|r| json!({ "reason": r.as_str(), "code": r.code() }))
        .collect();
    assert_eq!(recorded, json!(written));
    for reason in &CloseReason::ALL {
        assert_eq!(json!(reason), reason.as_str());
        let read: CloseReason = serde_json::from_value(json!(reason.as_str())).expect("a reason");
        assert_eq!(&read, reason);
        // A close frame takes 123 bytes of reason.
        assert!(reason.as_str().len() <= 123);
    }
    for reason in cases()["closeReasons"]["unknown"]
        .as_array()
        .expect("unknown")
    {
        let read: CloseReason = serde_json::from_value(reason.clone()).expect("a reason");
        assert!(matches!(read, CloseReason::Unknown(_)), "{reason}");
    }
}

/// The list after `named` is removed: without it, and what it authorised under its own author, which
/// says so in a list that tells (version 5).
fn left(devices: &[Device], named: &ClientId) -> Vec<Device> {
    let author = devices.iter().find(|d| d.client_id == *named);
    let author = author.and_then(|d| d.added_by.clone());
    let stay = devices.iter().filter(|d| d.client_id != *named).cloned();
    stay.map(|d| match &d.added_by {
        Some(by) if by == named => Device {
            added_by: author.clone(),
            author_removed: d.author_removed.map(|_| true),
            ..d
        },
        _ => d,
    })
    .collect()
}

/// The devices whose author the list does not have.
fn of_unknown_author(devices: &[Device]) -> Vec<&ClientId> {
    let listed = |id: &ClientId| devices.iter().any(|d| d.client_id == *id);
    devices
        .iter()
        .filter(|d| d.added_by.as_ref().is_some_and(|by| !listed(by)))
        .map(|d| &d.client_id)
        .collect()
}

/// Whether every device leads, author by author, to one without an author.
fn every_line_ends(devices: &[Device]) -> bool {
    let author = |id: &ClientId| {
        devices
            .iter()
            .find(|d| d.client_id == *id)?
            .added_by
            .as_ref()
    };
    devices.iter().all(|d| {
        std::iter::successors(Some(&d.client_id), |id| author(id))
            .nth(devices.len())
            .is_none()
    })
}

/// Every device under its author, as a view draws the list: an author before those it authorised,
/// and each device once.
fn view(devices: &[Device]) -> Vec<&ClientId> {
    fn walk<'a>(devices: &'a [Device], from: &'a ClientId, shown: &mut Vec<&'a ClientId>) {
        if shown.contains(&from) {
            return;
        }
        shown.push(from);
        for d in devices.iter().filter(|d| d.added_by.as_ref() == Some(from)) {
            walk(devices, &d.client_id, shown);
        }
    }
    let unknown = of_unknown_author(devices);
    let top = |d: &&Device| d.added_by.is_none() || unknown.contains(&&d.client_id);
    let mut shown = Vec::new();
    for d in devices.iter().filter(top) {
        walk(devices, &d.client_id, &mut shown);
    }
    // What no top leads to: a loop.
    for d in devices {
        walk(devices, &d.client_id, &mut shown);
    }
    shown
}

/// What the client `me` says of a link that ended while it was away: it held the list `before`
/// when it made the link, and reads the list `after`.
fn of_ended_link(me: &ClientId, before: &[Device], after: &[Device]) -> &'static str {
    let mine = |d: &&Device| d.added_by.as_ref() == Some(me);
    let is_in = |list: &[Device], d: &Device| list.iter().any(|x| x.client_id == d.client_id);
    let mine_now: Vec<Device> = after.iter().filter(mine).cloned().collect();
    let added = mine_now.iter().any(|d| !is_in(before, d));
    let kept = before.iter().filter(mine).all(|d| is_in(&mine_now, d));
    if added && kept { "used" } else { "over" }
}

fn devices_of(list: &Value) -> Vec<Device> {
    serde_json::from_value(list.clone()).expect("devices")
}

#[test]
fn a_removal_takes_only_the_device_it_names() {
    let cases = cases();
    let removals = cases["removals"].as_array().expect("removals");
    assert!(!removals.is_empty());
    let mut wrong = Vec::new();
    for case in removals {
        let devices = devices_of(&case["devices"]);
        let named = serde_json::from_value(case["remove"].clone()).expect("an id");
        let left = left(&devices, &named);
        if left != devices_of(&case["left"])
            || !of_unknown_author(&left).is_empty()
            || !every_line_ends(&left)
        {
            wrong.push(case["about"].to_string());
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn an_author_the_list_does_not_have_is_unknown() {
    let cases = cases();
    let authors = cases["authors"].as_array().expect("authors");
    assert!(!authors.is_empty());
    for case in authors {
        let devices = devices_of(&case["devices"]);
        let unknown = json!(of_unknown_author(&devices));
        assert_eq!(unknown, case["unknownAuthor"], "{}", case["about"]);
    }
}

#[test]
fn a_view_by_author_shows_every_device_once() {
    let cases = cases();
    for case in cases["authors"].as_array().expect("authors") {
        let devices = devices_of(&case["devices"]);
        let mut shown = view(&devices);
        shown.sort_by_key(|id| &id.0);
        let mut all: Vec<&ClientId> = devices.iter().map(|d| &d.client_id).collect();
        all.sort_by_key(|id| &id.0);
        assert_eq!(shown, all, "{}", case["about"]);
    }
}

#[test]
fn a_client_that_was_away_says_of_its_link_what_the_list_shows() {
    let cases = cases();
    let links = cases["openLinks"].as_array().expect("openLinks");
    assert!(!links.is_empty());
    let mut wrong = Vec::new();
    for case in links {
        let me = serde_json::from_value(case["me"].clone()).expect("an id");
        let [before, after] = ["before", "after"].map(|list| devices_of(&case[list]));
        if of_ended_link(&me, &before, &after) != case["then"] {
            wrong.push(case["about"].to_string());
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// What a client does with the answer to `makeDeviceLink`, by whether the owner still waits.
fn next(reply: &Reply, waiting: bool) -> &'static str {
    match reply {
        Reply::DeviceLinkMade(_) if waiting => "show",
        Reply::DeviceLinkMade(_) => "endLink",
        _ if !waiting => "nothing",
        Reply::CommandAccepted(_) => "makeAnother",
        Reply::CommandRejected(r) if r.reason == CommandRejection::Busy => "sendAgain",
        _ => "sayWhy",
    }
}

#[test]
fn a_client_answers_each_link_reply_as_recorded() {
    let cases = cases();
    let answers = cases["linkAnswers"].as_array().expect("linkAnswers");
    assert!(!answers.is_empty());
    for case in answers {
        let reply: Reply = serde_json::from_value(case["reply"].clone()).expect("a reply");
        let waiting = case["waiting"].as_bool().expect("waiting");
        assert_eq!(next(&reply, waiting), case["then"], "{}", case["about"]);
    }
}

/// The version that brought a command, and what it takes of the service. `None` when one older than
/// version 5 does it too.
fn takes(command: &Command) -> Option<(u64, Vec<Ability>)> {
    let chosen = |folder: Option<&FolderChoice>, acts: Option<&Acts>, sends: Option<&Publishes>| {
        [
            matches!(folder, Some(FolderChoice::Use(_))).then_some(Ability::ExistingFolders),
            (acts == Some(&Acts::AsksFirst)).then_some(Ability::AsksFirst),
            (sends == Some(&Publishes::OnItsOwn)).then_some(Ability::PublishOnItsOwn),
        ]
        .into_iter()
        .flatten()
    };
    let since = match command {
        Command::LookForUpdate
        | Command::StartUpdate(_)
        | Command::LeaveUpdate(_)
        | Command::DismissUpdateNotice(_) => 6,
        Command::ReadTasks(_) | Command::ReadTask(_) | Command::CancelTask(_) => 7,
        Command::ReadRoutines(_)
        | Command::ReadRoutineRuns(_)
        | Command::CreateRoutine(_)
        | Command::ChangeRoutine(_)
        | Command::PauseRoutine(_)
        | Command::ResumeRoutine(_)
        | Command::RunRoutine(_)
        | Command::RemoveRoutine(_)
        | Command::DismissRoutineNotice(_) => 8,
        _ => 5,
    };
    let taken = match command {
        Command::ReadFolders(_) | Command::ReadBotSettings(_) => vec![Ability::MakeBots],
        Command::MakeBot(m) => {
            let chosen = chosen(Some(&m.folder), Some(&m.acts), Some(&m.publishes));
            [Ability::MakeBots].into_iter().chain(chosen).collect()
        }
        Command::EditBot(e) => {
            let texts = e.name.is_some() || e.job.is_some() || e.look.is_some();
            let works = e.acts.is_some() || e.publishes.is_some() || e.strength.is_some();
            let edits = (texts || works).then_some(Ability::EditBots);
            let moves = e.folder.as_ref().map(|_| Ability::ChangeFolder);
            let chosen = chosen(e.folder.as_ref(), e.acts.as_ref(), e.publishes.as_ref());
            edits.into_iter().chain(moves).chain(chosen).collect()
        }
        Command::PauseBot(_) | Command::ResumeBot(_) => vec![Ability::PauseBots],
        Command::RemoveBot(_) | Command::ReadRemovedBots(_) => vec![Ability::RemoveBots],
        Command::MakeChannel(_) | Command::EditChannel(_) | Command::RemoveChannel(_) => {
            vec![Ability::Channels]
        }
        Command::MakeSpace(_) | Command::RenameSpace(_) | Command::RemoveSpace(_) => {
            vec![Ability::Spaces]
        }
        Command::NoticeBots(_)
        | Command::ReadFolderNotices(_)
        | Command::ReadRemovedBotNotices(_)
        | Command::DismissUpdateNotice(_) => vec![],
        Command::LookForUpdate | Command::StartUpdate(_) | Command::LeaveUpdate(_) => {
            vec![Ability::Updates]
        }
        Command::ReadTasks(_) | Command::ReadTask(_) | Command::CancelTask(_) => {
            vec![Ability::Tasks]
        }
        Command::ReadRoutines(_)
        | Command::ReadRoutineRuns(_)
        | Command::CreateRoutine(_)
        | Command::ChangeRoutine(_)
        | Command::PauseRoutine(_)
        | Command::ResumeRoutine(_)
        | Command::RunRoutine(_)
        | Command::RemoveRoutine(_)
        | Command::DismissRoutineNotice(_) => vec![Ability::Routines],
        Command::PostMessage(m) if !m.attachments.is_empty() => vec![Ability::Attachments],
        Command::PostMessage(m) if m.to.as_ref().is_some_and(|to| !to.is_empty()) => vec![],
        _ => return None,
    };
    Some((since, taken))
}

#[test]
fn a_client_sends_only_what_the_service_does() {
    let cases = cases();
    let offers = cases["offers"].as_array().expect("offers");
    assert!(!offers.is_empty());
    let mut wrong = Vec::new();
    for case in offers {
        let command = serde_json::from_value(case["command"].clone()).expect("a command");
        let listed: Vec<Ability> = case
            .get("abilities")
            .map(|a| serde_json::from_value(a.clone()).expect("abilities"))
            .unwrap_or_default();
        let version = case["version"].as_u64().expect("version");
        let offered = takes(&command).is_none_or(|(since, taken)| {
            version >= since && taken.iter().all(|a| listed.contains(a))
        });
        if offered != case["offered"] {
            wrong.push(case["about"].to_string());
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The bots of a channel that answer a message for `to`, or why it is refused.
fn hearing(bots: &[String], to: &[String]) -> Value {
    let twice = (1..to.len()).any(|i| to[..i].contains(&to[i]));
    if bots.is_empty() {
        return json!("notFound");
    }
    if twice || to.iter().any(|b| !bots.contains(b)) {
        return json!("invalid");
    }
    let named = |b: &&String| to.is_empty() || to.contains(b);
    json!(bots.iter().filter(named).collect::<Vec<_>>())
}

#[test]
fn a_message_is_answered_by_the_bots_it_names_or_by_all() {
    let cases = cases();
    let hearers = cases["hearers"].as_array().expect("hearers");
    assert!(!hearers.is_empty());
    for case in hearers {
        let ids = |list: Option<&Value>| -> Vec<String> {
            list.map(|l| serde_json::from_value(l.clone()).expect("ids"))
                .unwrap_or_default()
        };
        let then = hearing(&ids(case.get("botIds")), &ids(case.get("to")));
        assert_eq!(then, case["then"], "{}", case["about"]);
    }
}

/// A page of the folders inside one whose folders are `names`, and whether there are more.
fn folder_page(
    names: &[String],
    home: bool,
    after: Option<&str>,
    size: usize,
) -> (Vec<String>, bool) {
    const OURS: &str = "FoldBots";
    let others = names.iter().filter(|n| !home || *n != OURS).cloned();
    let list: Vec<String> = match after {
        Some(last) => others.skip_while(|n| n != last).skip(1).collect(),
        None if home => std::iter::once(OURS.to_string()).chain(others).collect(),
        None => others.collect(),
    };
    let more = list.len() > size;
    (list.into_iter().take(size).collect(), more)
}

#[test]
fn the_folder_of_the_bots_comes_first_and_once() {
    let cases = cases();
    let pages = cases["folderPages"].as_array().expect("folderPages");
    assert!(!pages.is_empty());
    for case in pages {
        let names: Vec<String> = serde_json::from_value(case["names"].clone()).expect("names");
        let home = case["home"].as_bool().expect("home");
        let size = case["size"].as_u64().expect("size") as usize;
        let (page, more) = folder_page(&names, home, case["after"].as_str(), size);
        assert_eq!(json!(page), case["then"], "{}", case["about"]);
        assert_eq!(more, case["more"], "{}", case["about"]);
        // What a client sends next is never the folder that comes out of its place.
        assert!(!(home && more && page.last().is_some_and(|n| n == "FoldBots")));
    }
}

/// What the owner can press on the page of updates.
fn presses(abilities: &[Ability], update: Option<&Update>) -> Vec<&'static str> {
    let Some(update) = update.filter(|_| abilities.contains(&Ability::Updates)) else {
        return vec![];
    };
    let startable = update
        .offer
        .as_ref()
        .is_some_and(|o| o.needs_computer.is_none());
    match update.phase {
        UpdatePhase::Idle if startable => vec!["look", "start"],
        UpdatePhase::Idle => vec!["look"],
        UpdatePhase::Fetching | UpdatePhase::Building => vec!["leave"],
        UpdatePhase::Looking
        | UpdatePhase::Leaving
        | UpdatePhase::Changing
        | UpdatePhase::Unknown(_) => vec![],
    }
}

#[test]
fn the_page_of_updates_offers_what_the_phase_lets() {
    let cases = cases();
    let pages = cases["updatePages"].as_array().expect("updatePages");
    assert!(!pages.is_empty());
    for case in pages {
        let abilities: Vec<Ability> =
            serde_json::from_value(case["abilities"].clone()).expect("abilities");
        let update: Option<Update> = case
            .get("update")
            .map(|u| serde_json::from_value(u.clone()).expect("an update"));
        let then = presses(&abilities, update.as_ref());
        assert_eq!(json!(then), case["then"], "{}", case["about"]);
    }
}

/// How many bots a change now stops in the middle, and how many it stops that wait for the owner.
fn stopped(activities: &[BotActivity]) -> Value {
    use BotActivity::*;
    let (mut working, mut waiting) = (0, 0);
    for activity in activities {
        match activity {
            Thinking | Working | Writing | Unknown(_) => working += 1,
            AwaitingApproval | Asking => waiting += 1,
            Idle | Done | Paused | Error | RateLimited => {}
        }
    }
    json!({ "working": working, "waiting": waiting })
}

#[test]
fn the_bots_at_work_are_counted_as_recorded() {
    let cases = cases();
    let lists = cases["botsAtWork"].as_array().expect("botsAtWork");
    assert!(!lists.is_empty());
    for case in lists {
        let activities: Vec<BotActivity> =
            serde_json::from_value(case["activities"].clone()).expect("activities");
        assert_eq!(stopped(&activities), case["then"], "{}", case["about"]);
    }
}
