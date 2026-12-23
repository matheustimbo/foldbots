//! The notice that a device put a bot in a folder that existed: who sees it, and what makes it go away.
//! Whoever holds a device could do that to read the folder, so nothing they can do may hide it.

mod support;

use central::Timing;
use client_contract::CommandRejection as Why;
use client_contract::*;
use support::client::*;
use support::computer::Tower;
use support::*;

/// Makes a bot in `folder`, which exists, or in a new one of that name.
async fn makes(client: &mut Client, name: &str, folder: &str, exists: bool) -> BotId {
    let spaces = client.state().await.spaces.expect("spaces");
    let path = FolderPath(folder.into());
    let make = MakeBot {
        space_id: spaces[0].space_id.clone(),
        name: text(name),
        job: text("Convites"),
        look: a_bot("b", "b", BotActivity::Idle).look,
        folder: if exists {
            FolderChoice::Use(UseFolder { path })
        } else {
            FolderChoice::Make(MakeFolder { path })
        },
        acts: Acts::Directly,
        publishes: Publishes::AsksToSend,
        strength: Strength::Fastest,
        role: None,
    };
    match client.ask(Command::MakeBot(make)).await {
        Reply::BotMade(made) => made.bot_id,
        other => panic!("no bot: {other:?}"),
    }
}

/// A service where `phone` put the bot `Pipa` in a folder that existed.
async fn with_one() -> (World, Client, BotId, FolderNotice) {
    let world = World::with_tower(&Tower::default(), Timing::default()).await;
    let mut phone = world.client("phone").await;
    let bot = makes(&mut phone, "Pipa", "Projetos/notas", true).await;
    let notice = shown(&mut phone, &bot).await.expect("a notice");
    (world, phone, bot, notice)
}

/// The notice the state shows of a bot.
async fn shown(client: &mut Client, bot: &BotId) -> Option<FolderNotice> {
    let state = client.state().await;
    let bot = state.bots.iter().find(|b| b.bot_id == *bot).expect("there");
    bot.folder_notice.clone()
}

fn seen(notices: &[(&BotId, &FolderNoticeId)]) -> Command {
    let notices = notices.iter().map(|(bot, notice)| SeenNotice {
        bot_id: (*bot).clone(),
        notice_id: (*notice).clone(),
    });
    Command::NoticeBots(NoticeBots {
        notices: list(notices.collect()),
    })
}

async fn all(client: &mut Client, bot: &BotId) -> Vec<FolderNotice> {
    let read = ReadFolderNotices {
        bot_id: bot.clone(),
    };
    match client.ask(Command::ReadFolderNotices(read)).await {
        Reply::FolderNoticesRead(read) => {
            assert_eq!(read.bot_id, *bot);
            read.notices.to_vec()
        }
        other => panic!("no notices: {other:?}"),
    }
}

/// Leaves more notices of a bot in the store of a stopped service, as moves to other folders would: no
/// command of this service moves a bot yet.
fn plant(world: &World, bot: &BotId, from: &str, folders: &[&str]) {
    let sql = rusqlite::Connection::open(world.path()).expect("the store");
    for folder in folders {
        sql.execute(
            "INSERT INTO notices (notice_id, bot_id, client_id, device_name, folder_name, at)
             VALUES ('ntc_' || ?3, ?1, 'client_' || ?2, ?2, ?3, '2026-12-21T09:00:00Z')",
            [&bot.0, from, folder],
        )
        .expect("a notice");
    }
}

const NOTHING: Reply = Reply::CommandAccepted(CommandAccepted {
    already_applied: true,
});

#[tokio::test]
async fn a_bot_in_a_folder_that_existed_says_so_on_every_device() {
    let (world, mut phone, bot, notice) = with_one().await;
    assert_eq!(notice.client_id.0, "client_phone");
    assert_eq!(notice.device_name.as_str(), "phone");
    // The last name of the folder, and no more of where it is.
    assert_eq!(notice.folder_name.0, "notas");
    assert_eq!(notice.at, timestamp(&world));
    assert_eq!(notice.waiting, 0);
    let mut web = world.client("web").await;
    assert_eq!(shown(&mut web, &bot).await, Some(notice.clone()));
    assert_eq!(all(&mut web, &bot).await, std::slice::from_ref(&notice));
    assert_eq!(all(&mut phone, &bot).await, [notice]);
    // One made for the bot leaves none.
    let fresh = makes(&mut phone, "Bento", "Projetos/novo", false).await;
    assert_eq!(shown(&mut web, &fresh).await, None);
    assert_eq!(all(&mut web, &fresh).await, []);
}

#[tokio::test]
async fn another_device_dismisses_it_and_the_one_that_left_it_cannot() {
    let (world, mut phone, bot, notice) = with_one().await;
    let dismiss = seen(&[(&bot, &notice.notice_id)]);
    assert_eq!(phone.ask(dismiss.clone()).await, rejected(Why::Invalid));
    let mut web = world.client("web").await;
    assert_eq!(shown(&mut web, &bot).await, Some(notice));
    assert_eq!(web.ask(dismiss.clone()).await, ACCEPTED);
    let changed = |e: &Event| match e {
        Event::BotChanged(e) => Some(e.bot.folder_notice.clone()),
        _ => None,
    };
    assert_eq!(phone.event(changed).await, None);
    assert_eq!(shown(&mut web, &bot).await, None);
    // Hours later, by any of them, it takes away nothing.
    assert_eq!(web.ask(dismiss.clone()).await, NOTHING);
    assert_eq!(phone.ask(dismiss).await, NOTHING);
}

#[tokio::test]
async fn a_newer_notice_waits_behind_and_only_the_one_shown_is_dismissed() {
    let (mut world, phone, bot, first) = with_one().await;
    drop(phone);
    world.stop().await;
    plant(&world, &bot, "phone", &["b", "c"]);
    world.start().await;
    let mut web = world.client("web").await;
    let oldest = shown(&mut web, &bot).await.expect("a notice");
    assert_eq!(
        (&oldest.notice_id, oldest.waiting),
        (&first.notice_id, 2),
        "the oldest is not the one shown"
    );
    let notices = all(&mut web, &bot).await;
    let folders: Vec<_> = notices.iter().map(|n| n.folder_name.0.as_str()).collect();
    assert_eq!(folders, ["notas", "b", "c"]);
    // To name one that waits dismisses nothing: the owner was not shown it.
    let behind = seen(&[(&bot, &notices[2].notice_id)]);
    assert_eq!(web.ask(behind).await, NOTHING);
    assert_eq!(all(&mut web, &bot).await.len(), 3);
    let dismiss = envelope(seen(&[(&bot, &first.notice_id)]));
    assert_eq!(web.ask_with(&dismiss).await, ACCEPTED);
    let next = shown(&mut web, &bot).await.expect("the next one");
    assert_eq!((next.folder_name.0.as_str(), next.waiting), ("b", 1));
    // Sent again after that, it does not take the next.
    assert_eq!(web.ask_with(&dismiss).await, NOTHING);
    let again = seen(&[(&bot, &first.notice_id)]);
    assert_eq!(web.ask(again).await, NOTHING);
    assert_eq!(all(&mut web, &bot).await.len(), 2);
}

#[tokio::test]
async fn a_dismissal_holds_whole_or_not_at_all() {
    let (world, mut phone, bot, notice) = with_one().await;
    let mut web = world.client("web").await;
    let own = makes(&mut web, "Bento", "Projetos/cartazes", true).await;
    let left = shown(&mut web, &own).await.expect("a notice");
    let none = BotId("none".into());
    let (one, other) = ((&bot, &notice.notice_id), (&own, &left.notice_id));
    for (notices, why) in [
        (vec![], Why::Invalid),
        (vec![one, one], Why::Invalid),
        (vec![one, other], Why::Invalid),
        (vec![one, (&none, &notice.notice_id)], Why::NotFound),
    ] {
        assert_eq!(web.ask(seen(&notices)).await, rejected(why));
        assert_eq!(shown(&mut web, &bot).await, Some(notice.clone()));
    }
    let read = ReadFolderNotices { bot_id: none };
    let read = Command::ReadFolderNotices(read);
    assert_eq!(web.ask(read).await, rejected(Why::NotFound));
    // A third dismisses both at once.
    let mut other_one = world.client("other").await;
    assert_eq!(other_one.ask(seen(&[one, other])).await, ACCEPTED);
    assert_eq!(shown(&mut phone, &bot).await, None);
    assert_eq!(shown(&mut phone, &own).await, None);
}

#[tokio::test]
async fn a_notice_outlives_the_device_that_left_it() {
    let (mut world, phone, bot, notice) = with_one().await;
    drop(phone);
    let mut web = world.client("web").await;
    let remove = Command::RemoveDevice(RemoveDevice {
        client_id: notice.client_id.clone(),
    });
    let gone = web.ask(remove).await;
    assert!(matches!(gone, Reply::DevicesRemoved(_)), "{gone:?}");
    assert_eq!(shown(&mut web, &bot).await, Some(notice.clone()));
    drop(web);
    world.stop().await;
    // The service forgets a removed device after a time, and then nothing of it is left but the notice.
    let sql = rusqlite::Connection::open(world.path()).expect("the store");
    sql.execute_batch(
        "PRAGMA foreign_keys = ON;
         DELETE FROM devices WHERE client_id = 'client_phone';",
    )
    .expect("the device goes");
    drop(sql);
    world.start().await;
    let mut web = world.client("web").await;
    assert_eq!(all(&mut web, &bot).await, std::slice::from_ref(&notice));
    let dismiss = seen(&[(&bot, &notice.notice_id)]);
    assert_eq!(web.ask(dismiss).await, ACCEPTED);
    assert_eq!(all(&mut web, &bot).await, []);
}

/// No command of this service removes a bot yet, so the test takes it out of the store by hand.
#[tokio::test]
async fn a_notice_outlives_its_bot() {
    let (mut world, phone, bot, notice) = with_one().await;
    drop(phone);
    world.stop().await;
    let sql = rusqlite::Connection::open(world.path()).expect("the store");
    sql.execute_batch(
        "PRAGMA foreign_keys = ON;
         DELETE FROM channel_bots; DELETE FROM channels; DELETE FROM bots;",
    )
    .expect("the bot goes");
    drop(sql);
    assert_eq!(world.count("SELECT count(*) FROM app_bots"), 0);
    // The computer still keeps it, and is told to stop it.
    world.start().await;
    let mut web = world.client("web").await;
    assert!(web.state().await.bots.is_empty());
    assert_eq!(all(&mut web, &bot).await, std::slice::from_ref(&notice));
    let mut phone = world.client("phone").await;
    let dismiss = seen(&[(&bot, &notice.notice_id)]);
    assert_eq!(phone.ask(dismiss.clone()).await, rejected(Why::Invalid));
    assert_eq!(web.ask(dismiss.clone()).await, ACCEPTED);
    // With its last notice gone, nothing is left that says there was such a bot.
    assert_eq!(web.ask(dismiss).await, rejected(Why::NotFound));
}

#[tokio::test]
async fn a_service_that_removes_no_bot_has_no_notice_of_a_removed_one() {
    let (world, _phone, ..) = with_one().await;
    let mut web = world.client("web").await;
    let state = web.state().await;
    let read = |before| Command::ReadRemovedBotNotices(ReadRemovedBotNotices { before });
    let none = Reply::RemovedBotNoticesRead(RemovedBotNoticesRead {
        position: state.position,
        notices: list(vec![]),
        has_older: false,
    });
    assert_eq!(web.ask(read(None)).await, none);
    let before = Some(BotId("none".into()));
    assert_eq!(web.ask(read(before)).await, rejected(Why::NotFound));
}
