//! A bot made from the app: the four steps between the service and the computer, what is left when either
//! stops at one of them, and what a client hears.

mod support;

use central::computer::{NotMade, State};
use central::engine::{AppBot, Report, Written};
use central::{Limits, Step, Timing};
use client_contract::CommandRejection as Why;
use client_contract::*;
use std::time::Duration;
use support::client::*;
use support::computer::{Makes, Question, Tower};
use support::*;

/// How long the computer has in a test that means it not to answer.
const SHORT: Duration = Duration::from_millis(400);

fn timing(computer: Duration) -> Timing {
    Timing {
        computer,
        retry: Duration::from_millis(5),
        ..Timing::default()
    }
}

/// A service with a computer to ask, whose time is longer than any test waits.
async fn world(tower: &Tower) -> World {
    World::with_tower(tower, timing(HANG * 2)).await
}

fn fresh(name: &str) -> FolderChoice {
    FolderChoice::Fresh(FreshFolder {
        name: NewFolderName(name.into()),
    })
}

fn uses(path: &str) -> FolderChoice {
    FolderChoice::Use(UseFolder {
        path: FolderPath(path.into()),
    })
}

fn made_at(path: &str) -> FolderChoice {
    FolderChoice::Make(MakeFolder {
        path: FolderPath(path.into()),
    })
}

/// A command to make a bot in the client's first space.
async fn asks_for(client: &mut Client, name: &str, folder: FolderChoice) -> MakeBot {
    let spaces = client.state().await.spaces.expect("spaces");
    MakeBot {
        space_id: spaces[0].space_id.clone(),
        name: text(name),
        job: text("Convites"),
        look: a_bot("b", "b", BotActivity::Idle).look,
        folder,
        acts: Acts::Directly,
        publishes: Publishes::AsksToSend,
        strength: Strength::Fastest,
        role: None,
    }
}

async fn make(client: &mut Client, name: &str, folder: FolderChoice) -> Reply {
    let make = asks_for(client, name, folder).await;
    client.ask(Command::MakeBot(make)).await
}

fn made(reply: Reply) -> BotMade {
    match reply {
        Reply::BotMade(made) => made,
        other => panic!("no bot: {other:?}"),
    }
}

fn refused(reason: Why, problem: Option<FolderProblem>, bot: Option<&BotId>) -> Reply {
    Reply::CommandRejected(CommandRejected {
        reason,
        folder_problem: problem,
        bot_id: bot.cloned(),
    })
}

fn states(tower: &Tower) -> Vec<(BotId, State)> {
    let bots = tower.bots().into_iter();
    bots.map(|bot| (bot.at.bot, bot.state)).collect()
}

fn times(tower: &Tower, question: &Question) -> usize {
    tower.asked().iter().filter(|q| *q == question).count()
}

// ---------- a bot is made ----------

#[tokio::test]
async fn the_owner_makes_a_bot_and_talks_to_it() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut phone = world.client("phone").await;
    phone.state().await;
    let mut client = world.client("web").await;
    let before = client.state().await;
    assert_eq!(before.had_bots, Some(false));
    assert_eq!(before.computer, Some(ComputerState::Reachable));
    let abilities = [Ability::MakeBots, Ability::ExistingFolders];
    assert_eq!(before.abilities, Some(list(abilities.into())));

    let at = client.frames.len();
    let BotMade {
        bot_id,
        channel_id,
        folder,
    } = made(make(&mut client, "Pipa", fresh("convites")).await);
    assert_eq!(folder.0, "FoldBots/convites");
    assert_eq!(bot_id.0.len(), 26);
    assert!(
        bot_id
            .0
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    );

    // The two events come before the reply, in this order, to every client.
    let new: Vec<_> = client.frames[at..]
        .iter()
        .filter_map(|frame| match frame {
            ServiceFrame::Event(e) => Some(e.event.clone()),
            ServiceFrame::Reply(_) => None,
        })
        .collect();
    let [
        Event::BotChanged(BotChanged { bot }),
        Event::ChannelChanged(ChannelChanged { channel }),
    ] = &new[..]
    else {
        panic!("other events: {new:?}");
    };
    assert_eq!((bot.name.as_str(), bot.role.as_str()), ("Pipa", "Convites"));
    assert_eq!(bot.job, Some(text("Convites")));
    assert_eq!((&bot.bot_id, bot.made_in_file), (&bot_id, Some(false)));
    assert_eq!(bot.folder_notice, None);
    assert_eq!(channel.channel_id, channel_id);
    assert_eq!(channel.bot_ids[..], *std::slice::from_ref(&bot_id));
    let heard = phone.event(|e| Some(e.clone())).await;
    assert_eq!(heard, new[0]);

    let state = client.state().await;
    assert_eq!((&state.bots[0], &state.channels[0]), (bot, channel));
    assert_eq!(state.had_bots, Some(true));
    let space = state.spaces.expect("spaces")[0].space_id.clone();
    assert_eq!(bot.space_id, Some(space.clone()));
    assert_eq!(channel.space_id, Some(space));

    // The computer is told to keep it, and the engine hears of it with no restart.
    tower.until_asked(&Question::Keep(bot_id.clone()), 1).await;
    assert_eq!(states(&tower), [(bot_id.clone(), State::Kept)]);
    assert_eq!(client.ask(post(&channel_id.0, "oi")).await, ACCEPTED);
    assert_eq!(world.hand.wait(1).await[0].bot, bot_id);
    let reports = world.reports();
    let wrote = Report::Wrote {
        channel: channel_id,
        message: key("m"),
        offset: 0,
        text: "Oi!".into(),
    };
    soon(reports.report(&bot_id, wrote)).await.expect("taken");
    let written = soon(reports.message(&bot_id, &key("m"))).await;
    assert!(
        matches!(written, Ok(Written::Writing { .. })),
        "{written:?}"
    );
}

/// The engine reads of a bot of the file by itself, and of one of the app nowhere but here: how it is to
/// run comes before the first word for it, when it is made and at each start.
#[tokio::test]
async fn the_engine_is_told_of_each_bot_of_the_app_before_its_first_message() {
    let can = [Ability::MakeBots, Ability::AsksFirst];
    let tower = Tower::with(&can);
    let mut world = world(&tower).await;
    let mut client = world.client("web").await;
    let mut asked = asks_for(&mut client, "Pipa", fresh("convites")).await;
    asked.acts = Acts::AsksFirst;
    let pipa = made(client.ask(Command::MakeBot(asked)).await);
    client.ask(post(&pipa.channel_id.0, "oi")).await;
    world.hand.wait(1).await;
    let of_pipa = AppBot {
        bot: pipa.bot_id,
        name: "Pipa".into(),
        channels: vec![pipa.channel_id.clone()],
        folder: FolderPath("FoldBots/convites".into()),
        generation: 1,
        strength: Strength::Fastest,
        acts: Acts::AsksFirst,
        paused: false,
    };
    assert_eq!(world.hand.told(), [(of_pipa.clone(), 0)]);

    // What is written while no engine takes it comes after the engine heard of the bot too.
    world.hand.down(true);
    client.ask(post(&pipa.channel_id.0, "de novo")).await;
    world.stop().await;
    world.hand.down(false);
    let before = world.hand.tries().len();
    world.start().await;
    world.hand.wait(2).await;
    let told = world.hand.told();
    assert_eq!(told[1..], [(of_pipa, before)]);
}

#[tokio::test]
async fn the_owners_words_are_the_role_and_without_them_the_job_is() {
    let world = world(&Tower::default()).await;
    let mut client = world.client("web").await;
    let mut asked = asks_for(&mut client, "Pipa", fresh("a")).await;
    asked.role = Some(text("Cuida dos convites da festa"));
    made(client.ask(Command::MakeBot(asked)).await);
    let bots = client.state().await.bots;
    assert_eq!(bots[0].role.as_str(), "Cuida dos convites da festa");
}

#[tokio::test]
async fn how_a_bot_works_is_read_from_the_service_alone() {
    let tower = Tower::default();
    let mut world = World::empty();
    world.timing = timing(HANG * 2);
    let lia = serde_json::json!([{
        "id": "lia", "name": "Lia", "role": "Lab",
        "look": a_bot("b", "b", BotActivity::Idle).look,
    }]);
    world.bots = Some(serde_json::from_value(lia).expect("bots"));
    world.tower = Some(tower.clone());
    world.start().await;
    let mut client = world.client("web").await;
    let bot = made(make(&mut client, "Pipa", made_at("Projetos/novo")).await).bot_id;
    tower.go();
    let read = |bot: &str| {
        Command::ReadBotSettings(ReadBotSettings {
            bot_id: BotId(bot.into()),
        })
    };
    let settings = Reply::BotSettingsRead(BotSettingsRead {
        bot_id: bot.clone(),
        settings: BotSettings {
            folder: FolderPath("Projetos/novo".into()),
            acts: Acts::Directly,
            publishes: Publishes::AsksToSend,
            strength: Strength::Fastest,
        },
    });
    assert_eq!(client.ask(read(&bot.0)).await, settings);
    assert_eq!(client.ask(read("lia")).await, rejected(Why::MadeInFile));
    assert_eq!(client.ask(read("max")).await, rejected(Why::NotFound));
}

// ---------- what the service refuses by itself ----------

#[tokio::test]
async fn a_name_a_bot_has_is_taken_whatever_its_capitals_accents_and_spaces() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let pipa = made(make(&mut client, "Pipa Luz", fresh("a")).await).bot_id;
    let taken = refused(Why::NameTaken, None, Some(&pipa));
    let mut asked = asks_for(&mut client, " PÍPA  luz", fresh("b")).await;
    let again = envelope(Command::MakeBot(asked.clone()));
    assert_eq!(client.ask_with(&again).await, taken);
    // Sent again, it is answered whole, the bot in the way included.
    assert_eq!(client.ask_with(&again).await, taken);
    asked.name = text("Bento");
    let bento = made(client.ask(Command::MakeBot(asked)).await).bot_id;
    let rename = |name: &str| {
        Command::RenameBot(RenameBot {
            bot_id: bento.clone(),
            name: text(name),
        })
    };
    assert_eq!(client.ask(rename("pipa luz")).await, taken);
    assert_eq!(client.ask(rename("BENTO")).await, ACCEPTED);
    assert_eq!(client.state().await.bots.len(), 2);
    assert_eq!(tower.bots().len(), 2);
}

#[tokio::test]
async fn what_a_bot_cannot_be_is_refused_and_the_computer_is_not_asked() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let good = asks_for(&mut client, "Pipa", fresh("a")).await;
    let unknown = || Text::new("shiny").expect("short");
    let folder = serde_json::from_value(serde_json::json!({ "kind": "cloud" }));
    let with = |change: &dyn Fn(&mut MakeBot)| {
        let mut bad = good.clone();
        change(&mut bad);
        bad
    };
    for (bad, why) in [
        (with(&|b| b.name = text(" \u{a0}")), Why::Invalid),
        (with(&|b| b.job = text(" ")), Why::Invalid),
        (with(&|b| b.job = text("two\nlines")), Why::Invalid),
        (with(&|b| b.role = Some(text("  "))), Why::Invalid),
        (
            with(&|b| b.space_id = SpaceId("sp_other".into())),
            Why::NotFound,
        ),
        (with(&|b| b.acts = Acts::AsksFirst), Why::NotOffered),
        (
            with(&|b| b.publishes = Publishes::OnItsOwn),
            Why::NotOffered,
        ),
        (
            with(&|b| b.acts = Acts::Unknown(unknown())),
            Why::UnknownCommand,
        ),
        (
            with(&|b| b.publishes = Publishes::Unknown(unknown())),
            Why::UnknownCommand,
        ),
        (
            with(&|b| b.strength = Strength::Unknown(unknown())),
            Why::UnknownCommand,
        ),
        (
            with(&|b| b.look.shape = Shape::Unknown(unknown())),
            Why::UnknownCommand,
        ),
        (
            with(&|b| b.folder = folder.as_ref().cloned().expect("a folder")),
            Why::UnknownCommand,
        ),
    ] {
        let shown = format!("{bad:?}");
        let answer = client.ask(Command::MakeBot(bad)).await;
        assert_eq!(answer, rejected(why), "{shown}");
    }
    assert_eq!(tower.asked(), [Question::List]);
}

#[tokio::test]
async fn a_folder_that_exists_takes_an_ability_of_its_own() {
    let tower = Tower::with(&[Ability::MakeBots]);
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let state = client.state().await;
    assert_eq!(state.abilities, Some(list(vec![Ability::MakeBots])));
    let refused = make(&mut client, "Pipa", uses("Projetos/cartazes")).await;
    assert_eq!(refused, rejected(Why::NotOffered));
    made(make(&mut client, "Pipa", fresh("a")).await);
}

/// The one of a folder that exists cannot be alone: the pages that use it begin with those of the other. Nor
/// does the service list what it does not do, whatever the computer can.
#[tokio::test]
async fn the_service_lists_only_what_works_whole() {
    for (can, lists) in [
        (&[Ability::ExistingFolders][..], vec![]),
        (
            &[
                Ability::PublishOnItsOwn,
                Ability::RemoveBots,
                Ability::MakeBots,
            ],
            vec![Ability::MakeBots, Ability::RemoveBots],
        ),
        (&[Ability::AsksFirst, Ability::ExistingFolders], vec![]),
    ] {
        let world = world(&Tower::with(can)).await;
        let mut client = world.client("web").await;
        assert_eq!(client.state().await.abilities, Some(list(lists)));
    }
}

#[tokio::test]
async fn the_fifty_first_bot_is_one_too_many_and_one_on_the_way_counts() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let mut asked = asks_for(&mut client, "Pipa", fresh("a")).await;
    for n in 1..bounds::BOTS_MAX {
        asked.name = text(&format!("Pipa {n}"));
        made(client.ask(Command::MakeBot(asked.clone())).await);
    }
    tower.makes(Makes::Mute);
    asked.name = text("the fiftieth");
    client
        .send(&envelope(Command::MakeBot(asked.clone())))
        .await;
    tower.until_made(bounds::BOTS_MAX).await;
    asked.name = text("one more");
    let answer = client.ask(Command::MakeBot(asked)).await;
    assert_eq!(answer, rejected(Why::TooMany));
}

/// A client whose memory is full could have made the bot before and be asking again: no bot is made that a
/// resend would make twice.
#[tokio::test]
async fn no_bot_is_made_that_the_service_could_not_remember() {
    let tower = Tower::default();
    let mut world = World::empty();
    world.limits = Limits {
        commands_remembered: 1,
        ..Limits::default()
    };
    world.tower = Some(tower.clone());
    world.start().await;
    let mut client = world.client("web").await;
    let first = made(make(&mut client, "Pipa", fresh("a")).await);
    let again = asks_for(&mut client, "Bento", fresh("b")).await;
    let again = envelope(Command::MakeBot(again));
    assert_eq!(client.ask_with(&again).await, rejected(Why::Busy));
    assert_eq!(states(&tower).len(), 1);
    assert_eq!(client.state().await.bots[0].bot_id, first.bot_id);
}

// ---------- what the computer refuses ----------

#[tokio::test]
async fn a_refusal_of_the_computer_is_told_whole_and_nothing_is_made() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let first = made(make(&mut client, "Bento", uses("Projetos/notas")).await).bot_id;
    let folder = |problem, bot| refused(Why::FolderRefused, Some(problem), bot);
    for (choice, answer) in [
        (uses("Projetos/none"), folder(FolderProblem::Missing, None)),
        (
            made_at("Projetos/cartazes"),
            folder(FolderProblem::Exists, None),
        ),
        (
            uses("Projetos/notas"),
            folder(FolderProblem::TakenByBot, Some(&first)),
        ),
    ] {
        let asked = asks_for(&mut client, "Pipa", choice).await;
        let asked = envelope(Command::MakeBot(asked));
        assert_eq!(client.ask_with(&asked).await, answer);
        // The same to a resend, and the computer is not asked again.
        let questions = tower.asked().len();
        assert_eq!(client.ask_with(&asked).await, answer);
        assert_eq!(tower.asked().len(), questions);
    }
    for (why, answer) in [
        (
            NotMade::LoginMayNotPublish,
            rejected(Why::LoginMayNotPublish),
        ),
        (NotMade::Full, rejected(Why::ComputerFull)),
    ] {
        tower.refuses(why);
        assert_eq!(make(&mut client, "Pipa", fresh("a")).await, answer);
    }
    // The name is free again, and so is its place among the bots.
    made(make(&mut client, "Pipa", fresh("a")).await);
    assert_eq!(client.state().await.bots.len(), 2);
}

/// A folder's real path in place of the one to show is no answer: no client could read it, and it says
/// where the owner has things.
#[tokio::test]
async fn an_answer_with_a_real_path_reaches_no_client() {
    let tower = Tower::default();
    let world = World::with_tower(&tower, timing(SHORT)).await;
    let mut client = world.client("web").await;
    tower.says_folder(&format!("/home/{}/FoldBots/a", SECRET));
    let unreachable = rejected(Why::ComputerUnreachable);
    assert_eq!(make(&mut client, "Pipa", fresh("a")).await, unreachable);
    let read = Command::ReadFolders(ReadFolders {
        path: None,
        after: None,
    });
    assert_eq!(client.ask(read).await, unreachable);
    assert!(client.state().await.bots.is_empty());
}

// ---------- two at once ----------

#[tokio::test]
async fn of_two_devices_that_make_a_bot_of_one_name_one_does() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let first = envelope(Command::MakeBot(
        asks_for(&mut web, "Pipa", fresh("a")).await,
    ));
    let second = asks_for(&mut phone, "pipa", fresh("b")).await;
    // Both are there before the service takes either.
    world.gate.freeze();
    web.send(&first).await;
    let second = envelope(Command::MakeBot(second));
    phone.send(&second).await;
    world.gate.thaw();
    let (one, other) = tokio::join!(
        web.reply_to(&first.command_id),
        phone.reply_to(&second.command_id)
    );
    let (won, lost) = match one {
        Reply::BotMade(_) => (made(one), other),
        _ => (made(other), one),
    };
    assert_eq!(lost, refused(Why::NameTaken, None, Some(&won.bot_id)));
    assert_eq!(web.state().await.bots.len(), 1);
    // The one that lost never came to the computer.
    let asks = tower.asked().into_iter();
    let makes = asks.filter(|q| matches!(q, Question::Make(_)));
    assert_eq!(makes.collect::<Vec<_>>(), [Question::Make(won.bot_id)]);
}

#[tokio::test]
async fn of_two_devices_that_give_a_bot_one_folder_one_does() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let folder = || uses("Projetos/cartazes");
    let first = envelope(Command::MakeBot(asks_for(&mut web, "Pipa", folder()).await));
    let second = asks_for(&mut phone, "Bento", folder()).await;
    let second = envelope(Command::MakeBot(second));
    world.gate.freeze();
    web.send(&first).await;
    phone.send(&second).await;
    world.gate.thaw();
    let (one, other) = tokio::join!(
        web.reply_to(&first.command_id),
        phone.reply_to(&second.command_id)
    );
    let (won, lost) = match one {
        Reply::BotMade(_) => (made(one), other),
        _ => (made(other), one),
    };
    let by = Some(&won.bot_id);
    let taken = refused(Why::FolderRefused, Some(FolderProblem::TakenByBot), by);
    assert_eq!(lost, taken);
    assert_eq!(web.state().await.bots.len(), 1);
}

/// The same command again while the first is under way, on the same connection and on another, makes one bot
/// and hears the same. The service serves its clients meanwhile.
#[tokio::test]
async fn one_command_sent_three_times_at_once_makes_one_bot() {
    let tower = Tower::default();
    let mut world = world(&tower).await;
    let mut client = world.client("web").await;
    let mut other = world.client("web").await;
    let asked = envelope(Command::MakeBot(
        asks_for(&mut client, "Pipa", fresh("a")).await,
    ));
    tower.makes(Makes::Mute);
    client.send(&asked).await;
    client.send(&asked).await;
    other.send(&asked).await;
    let bot = tower.until_made(1).await;
    // Everything else is answered, and the bot is not there yet.
    assert!(client.state().await.bots.is_empty());
    assert!(other.state().await.bots.is_empty());
    let mut reused = asked.clone();
    reused.command = Command::Ping;
    assert_eq!(client.ask_with(&reused).await, rejected(Why::IdReused));
    // The answer was lost on the way. The service asks again, and hears that it is done.
    tower.makes(Makes::Says);
    tower.go();
    tower.come();
    let first = client.reply_to(&asked.command_id).await;
    let answer = made(first.clone());
    assert_eq!(answer.bot_id, bot);
    assert_eq!(client.reply_to(&asked.command_id).await, first);
    assert_eq!(other.reply_to(&asked.command_id).await, first);
    assert_eq!(states(&tower).len(), 1);
    // And after all of it, also by a service that started again.
    world.stop().await;
    world.start().await;
    let mut client = world.client("web").await;
    assert_eq!(client.ask_with(&asked).await, first);
    assert_eq!(client.state().await.bots.len(), 1);
}

/// A connection that ended waits for no answer: what it asked goes on, and its place is free.
#[tokio::test]
async fn a_bot_is_made_after_its_client_left() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let asked = envelope(Command::MakeBot(
        asks_for(&mut client, "Pipa", fresh("a")).await,
    ));
    tower.makes(Makes::Mute);
    client.send(&asked).await;
    tower.until_made(1).await;
    drop(client);
    world.gone().await;
    tower.makes(Makes::Says);
    tower.go();
    tower.come();
    let mut client = world.client("web").await;
    let bot = made(client.ask_with(&asked).await).bot_id;
    assert_eq!(client.state().await.bots[0].bot_id, bot);
}

// ---------- what the service itself refuses once the computer made it ----------

/// The owner's file took the name while the computer was asked. The file wins, and the computer takes back
/// its half.
#[tokio::test]
async fn a_name_the_file_took_meanwhile_is_taken_and_the_computer_undoes_its_half() {
    let tower = Tower::default();
    tower.makes(Makes::Mute);
    let mut world = world(&tower).await;
    let (asked, bot) = asks_and_stops(&mut world, &tower, fresh("a")).await;
    let lia = serde_json::json!([{
        "id": "lia", "name": "PIPA", "role": "Lab",
        "look": a_bot("b", "b", BotActivity::Idle).look,
    }]);
    world.bots = Some(serde_json::from_value(lia).expect("bots"));
    let answer = refused(Why::NameTaken, None, Some(&BotId("lia".into())));
    refused_late(&mut world, &tower, &asked, bot, answer).await;
}

/// No command puts a bot that has notices in another folder yet, so the test leaves them by hand.
#[tokio::test]
async fn a_bot_with_all_its_notices_goes_to_no_other_folder_and_the_computer_undoes_its_half() {
    let tower = Tower::default();
    tower.makes(Makes::Mute);
    let mut world = world(&tower).await;
    let (asked, bot) = asks_and_stops(&mut world, &tower, uses("Projetos/notas")).await;
    let sql = rusqlite::Connection::open(world.path()).expect("the store");
    for n in 0..bounds::FOLDER_NOTICES_MAX {
        sql.execute(
            "INSERT INTO notices (notice_id, bot_id, client_id, device_name, folder_name, at)
             VALUES (?1, ?2, 'client_phone', 'phone', 'a', '2026-12-21T09:00:00Z')",
            [&n.to_string(), &bot.0],
        )
        .expect("a notice");
    }
    drop(sql);
    let full = rejected(Why::NoticesFull);
    refused_late(&mut world, &tower, &asked, bot, full).await;
    assert!(tower.has_folder("Projetos/notas"));
}

/// Asks for the bot `Pipa` of a computer that makes it and does not say so, and stops the service.
async fn asks_and_stops(
    world: &mut World,
    tower: &Tower,
    folder: FolderChoice,
) -> (CommandEnvelope, BotId) {
    let mut client = world.client("web").await;
    let asked = asks_for(&mut client, "Pipa", folder).await;
    let asked = envelope(Command::MakeBot(asked));
    client.send(&asked).await;
    let bot = tower.until_made(1).await;
    drop(client);
    world.stop().await;
    assert_eq!(states(tower), [(bot.clone(), State::Held)]);
    (asked, bot)
}

/// Starts the service. The computer says what comes of a bot only after the two compared what each has, which
/// would else hide what the answer itself leads to.
async fn starts_and_compares(world: &mut World, tower: &Tower) {
    let made = tower.asked().into_iter();
    let made = made.filter(|q| matches!(q, Question::Make(_))).count();
    tower.makes(Makes::Late);
    tower.put("stray", State::Held);
    world.start().await;
    let stray = Question::TakeBack(BotId("stray".into()));
    tower.until_asked(&stray, 1).await;
    tower.until_made(made + 1).await;
}

/// The next service hears that the bot is made, refuses it with `answer`, and has it taken back.
async fn refused_late(
    world: &mut World,
    tower: &Tower,
    asked: &CommandEnvelope,
    bot: BotId,
    answer: Reply,
) {
    starts_and_compares(world, tower).await;
    tower.makes(Makes::Says);
    let mut client = world.client("web").await;
    assert_eq!(client.ask_with(asked).await, answer);
    tower.until_asked(&Question::TakeBack(bot.clone()), 1).await;
    assert_eq!(states(tower), []);
    let state = client.state().await;
    assert!(state.bots.iter().all(|shown| shown.bot_id != bot));
}

/// Only the bots of the space are named to a client, and only the words of the contract come through: what
/// the computer says beside them could be anything of the owner's.
#[tokio::test]
async fn what_the_computer_says_beside_the_contract_reaches_no_client() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let there = made(make(&mut client, "Pipa", uses("Projetos/notas")).await).bot_id;
    let words = || Text::new(format!("/home/{SECRET}")).expect("short");
    let stranger = BotId(format!("of {SECRET}"));
    let folder = |problem, bot| refused(Why::FolderRefused, Some(problem), bot);
    for (problem, bot, answer) in [
        (
            FolderProblem::TakenByBot,
            &stranger,
            folder(FolderProblem::CannotWork, None),
        ),
        (
            FolderProblem::TakenByBot,
            &there,
            folder(FolderProblem::TakenByBot, Some(&there)),
        ),
        (
            FolderProblem::Unknown(words()),
            &there,
            folder(FolderProblem::CannotWork, None),
        ),
    ] {
        let bot = Some(bot.clone());
        tower.refuses(NotMade::Folder { problem, bot });
        assert_eq!(make(&mut client, "Bento", fresh("b")).await, answer);
    }
    for problem in [FolderProblem::Unknown(words()), FolderProblem::TakenByBot] {
        tower.says_read(Err(problem));
        let answer = client.ask(read_folders(None)).await;
        assert_eq!(answer, folder(FolderProblem::CannotWork, None));
    }
    let entry = |state, bot: &BotId| FolderEntry {
        name: FolderName("a".into()),
        state,
        git: false,
        bot_id: Some(bot.clone()),
    };
    tower.says_read(Ok(FoldersRead {
        folders: list(vec![
            entry(FolderState::TakenByBot, &stranger),
            entry(FolderState::TakenByBot, &there),
            entry(FolderState::Unknown(words()), &there),
        ]),
        more: false,
    }));
    let Reply::FoldersRead(read) = client.ask(read_folders(None)).await else {
        panic!("no folders");
    };
    let bots: Vec<_> = read.folders.iter().map(|f| f.bot_id.clone()).collect();
    assert_eq!(bots, [None, Some(there), None]);
    assert_eq!(read.folders[0].state, FolderState::OpenOnly);
    let unknown = FolderState::Unknown(text("unknown"));
    assert_eq!(read.folders[2].state, unknown);
}

// ---------- a computer that does not answer ----------

/// The wishes that are off wait for the computer to take back what it did, all at once when it comes. There
/// are at most as many as bots: past them a new one is told at once what it would hear in 20 seconds.
#[tokio::test]
async fn a_computer_that_has_fifty_bots_to_take_back_is_asked_for_no_other() {
    let tower = Tower::default();
    tower.go();
    let mut world = world(&tower).await;
    world.stop().await;
    let off = |world: &World, n: usize| {
        let sql = rusqlite::Connection::open(world.path()).expect("the store");
        sql.execute(
            "INSERT INTO wishes (bot_id, generation, client_id, device_name, command_id, command, off)
             VALUES (?1, 1, 'client_web', 'web', ?1, '{}', TRUE)",
            [format!("off{n}")],
        )
        .expect("a wish");
    };
    (1..bounds::BOTS_MAX).for_each(|n| off(&world, n));
    world.start().await;
    let mut client = world.client("web").await;
    let first = asks_for(&mut client, "Pipa", fresh("a")).await;
    client.send(&envelope(Command::MakeBot(first))).await;
    // That one waits for the computer, as any.
    client.state().await;
    let open = "SELECT count(*) FROM wishes WHERE NOT off";
    assert_eq!(as_killed(&world).count(open), 1);
    drop(client);
    world.stop().await;
    off(&world, 0);
    world.start().await;
    let mut client = world.client("web").await;
    let answer = make(&mut client, "Bento", fresh("b")).await;
    assert_eq!(answer, rejected(Why::ComputerUnreachable));
    tower.come();
    let undone = |asked: &[Question]| {
        let undo = asked.iter().filter(|q| matches!(q, Question::TakeBack(_)));
        undo.count() >= bounds::BOTS_MAX
    };
    tower.until(undone).await;
    no_wish_is_left(&world).await;
    made(make(&mut client, "Bento", fresh("b")).await);
}

/// What was asked in one meeting ends with it: the next one starts over, by what each has then.
#[tokio::test]
async fn nothing_goes_on_asking_a_computer_that_left() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    tower.settles(false);
    let bot = made(make(&mut client, "Pipa", fresh("a")).await).bot_id;
    tower.until_asked(&Question::Keep(bot), 1).await;
    assert_eq!(tower.open(), 1);
    tower.go();
    soon(async {
        while tower.open() > 0 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
}

#[tokio::test]
async fn a_computer_that_does_not_answer_in_its_time_is_unreachable_and_undoes_its_half() {
    // The contract's 20 seconds. This test waits for less.
    assert_eq!(Timing::default().computer, Duration::from_secs(20));
    let tower = Tower::default();
    let mut world = World::with_tower(&tower, timing(SHORT)).await;
    let mut client = world.client("web").await;
    tower.makes(Makes::Mute);
    tower.settles(false);
    let asked = asks_for(&mut client, "Pipa", fresh("a")).await;
    let asked = envelope(Command::MakeBot(asked));
    let unreachable = rejected(Why::ComputerUnreachable);
    let before = std::time::Instant::now();
    assert_eq!(client.ask_with(&asked).await, unreachable);
    assert!(before.elapsed() >= SHORT, "it did not have its time");
    let bot = tower.until_made(1).await;
    // It has the bot, and the owner was told that nothing changed.
    assert_eq!(states(&tower), [(bot.clone(), State::Held)]);
    assert!(client.state().await.bots.is_empty());
    let undo = Question::TakeBack(bot.clone());
    tower.until_asked(&undo, 1).await;
    // It never answered that either, and left. The service stops too, and still knows.
    tower.go();
    world.stop().await;
    tower.settles(true);
    world.start().await;
    let mut client = world.client("web").await;
    assert_eq!(client.ask_with(&asked).await, unreachable);
    let undone = times(&tower, &undo);
    tower.come();
    tower.until_asked(&undo, undone + 1).await;
    assert_eq!(states(&tower), []);
    assert!(!tower.has_folder("FoldBots/a"), "a folder was left");
    // The answer stands, and the name is free.
    assert_eq!(client.ask_with(&asked).await, unreachable);
    tower.makes(Makes::Says);
    let new = made(make(&mut client, "Pipa", fresh("a")).await);
    assert_ne!(new.bot_id, bot);
    assert_eq!(new.folder.0, "FoldBots/a");
    // Once taken back, it is not asked about again.
    let undone = times(&tower, &undo);
    let lists = times(&tower, &Question::List);
    tower.go();
    tower.come();
    tower.until_asked(&Question::List, lists + 1).await;
    made(make(&mut client, "Bento", fresh("b")).await);
    assert_eq!(times(&tower, &undo), undone);
}

/// A computer that is out of reach when it is asked has the same time to come.
#[tokio::test]
async fn a_computer_that_comes_in_time_makes_the_bot() {
    let tower = Tower::default();
    tower.go();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let state = client.state().await;
    assert_eq!(state.computer, Some(ComputerState::Unreachable));
    let asked = asks_for(&mut client, "Pipa", fresh("a")).await;
    let asked = envelope(Command::MakeBot(asked));
    client.send(&asked).await;
    assert!(client.state().await.bots.is_empty());
    tower.come();
    made(client.reply_to(&asked.command_id).await);
    let state = client.state().await;
    assert_eq!(state.computer, Some(ComputerState::Reachable));
}

#[tokio::test]
async fn every_client_hears_that_the_computer_came_and_went() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let heard = async |client: &mut Client| {
        let computer = |e: &Event| match e {
            Event::ComputerChanged(e) => Some(e.computer.clone()),
            _ => None,
        };
        client.event(computer).await
    };
    tower.go();
    assert_eq!(heard(&mut client).await, ComputerState::Unreachable);
    let state = client.state().await;
    assert_eq!(state.computer, Some(ComputerState::Unreachable));
    tower.come();
    assert_eq!(heard(&mut client).await, ComputerState::Reachable);
}

// ---------- a store that fails ----------

/// Has the store refuse, from its next start on, what `on` says.
fn fails(world: &World, on: &str) {
    let sql = rusqlite::Connection::open(world.path()).expect("the store");
    let trigger = format!("CREATE TRIGGER fails {on} BEGIN SELECT RAISE(ABORT, 'no'); END;");
    sql.execute_batch(&trigger).expect("a trigger");
}

/// Each write of the bot fails. The computer is asked again, ever later, about that bot alone, and in the
/// time a computer has the wish ends as if it had not answered.
#[tokio::test]
async fn a_bot_the_store_does_not_take_is_asked_for_again_ever_later_and_then_undone() {
    let tower = Tower::default();
    let mut world = World::empty();
    world.timing = Timing {
        computer: Duration::from_millis(1500),
        retry: Duration::from_millis(50),
        ..Timing::default()
    };
    world.tower = Some(tower.clone());
    fails(&world, "BEFORE INSERT ON app_bots");
    world.start().await;
    let mut client = world.client("web").await;
    // Another wish is open meanwhile, and the failures of the first ask nothing about it.
    tower.makes(Makes::Mute);
    let other = asks_for(&mut client, "Bento", fresh("b")).await;
    client.send(&envelope(Command::MakeBot(other))).await;
    let other = tower.until_made(1).await;
    tower.makes(Makes::Says);
    let asked = asks_for(&mut client, "Pipa", fresh("a")).await;
    let asked = envelope(Command::MakeBot(asked));
    let began = std::time::Instant::now();
    assert_eq!(client.ask_with(&asked).await, rejected(Why::Busy));
    let bot = tower.until_made(2).await;
    let undo = Question::TakeBack(bot.clone());
    tower.until_asked(&undo, 1).await;
    assert!(began.elapsed() >= Duration::from_millis(1400), "too early");
    // After 50 ms, 100, 200, 400, and 800 at the most.
    let asks = times(&tower, &Question::Make(bot));
    assert!((3..=6).contains(&asks), "asked {asks} times");
    assert_eq!(times(&tower, &Question::Make(other)), 1);
    let unreachable = rejected(Why::ComputerUnreachable);
    assert_eq!(client.ask_with(&asked).await, unreachable);
    assert!(client.state().await.bots.is_empty());
    assert!(!tower.has_folder("FoldBots/a"));
}

/// The store fails once, and the next answer of the computer is written.
#[tokio::test]
async fn a_bot_the_store_takes_the_second_time_is_made() {
    let tower = Tower::default();
    let mut world = World::empty();
    world.timing = timing(HANG * 2);
    world.tower = Some(tower.clone());
    fails(
        &world,
        "BEFORE INSERT ON app_bots WHEN NEW.folder = 'FoldBots/bad'",
    );
    world.start().await;
    let mut client = world.client("web").await;
    tower.says_folder("FoldBots/bad");
    let asked = asks_for(&mut client, "Pipa", fresh("a")).await;
    let asked = envelope(Command::MakeBot(asked));
    assert_eq!(client.ask_with(&asked).await, rejected(Why::Busy));
    tower.says_folder("FoldBots/good");
    // Nobody but the service asks again.
    let shown = client.event(|e| match e {
        Event::BotChanged(e) => Some(e.bot.bot_id.clone()),
        _ => None,
    });
    let bot = shown.await;
    let made = made(client.ask_with(&asked).await);
    assert_eq!((made.bot_id, &made.folder.0[..]), (bot, "FoldBots/good"));
    assert_eq!(states(&tower).len(), 1);
}

// ---------- killed at each step ----------

/// Where the service is killed.
#[derive(Clone, Copy, Debug)]
enum Kill {
    /// At this step of the unit of work that writes the wish.
    Wish(Step),
    /// The computer did not do its part, or did it and its answer is lost.
    Asked(Makes),
    /// At this step of the unit of work that writes the bot.
    Bot(Step),
    /// The bot is there. The computer did not keep it yet, or did.
    Keep(bool),
}

/// A service that has not started, over a copy of the store as it is on the disk now: what a process killed
/// now leaves.
fn as_killed(world: &World) -> World {
    let mut new = World::empty();
    for end in ["", "-wal", "-shm"] {
        let named = |world: &World| {
            let mut name = world.path().into_os_string();
            name.push(end);
            std::path::PathBuf::from(name)
        };
        std::fs::remove_file(named(&new)).ok();
        // The index of the log is made again from the log.
        if end != "-shm" && named(world).exists() {
            std::fs::copy(named(world), named(&new)).expect("copied");
        }
    }
    new.timing = world.timing.clone();
    new.tower = world.tower.clone();
    new
}

/// Plays one kill, and gives what the next process finds of the wish and of the bot.
async fn killed_at(kill: Kill) -> (i64, i64) {
    let tower = Tower::default();
    // Once the service asked for this one to stop, it has nothing left to do of its start.
    tower.put("stray", State::Changing);
    let world = world(&tower).await;
    let stray = BotId("stray".into());
    tower.until_asked(&Question::Stop(stray.clone()), 1).await;
    tower.lose(&stray);
    let mut client = world.client("web").await;
    let asked = asks_for(&mut client, "Pipa", uses("Projetos/cartazes")).await;
    let asked = envelope(Command::MakeBot(asked));
    let held = async || {
        soon(async {
            while !world.gate.holds() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
    };
    match kill {
        Kill::Wish(step) => {
            world.gate.freeze_at(step);
            client.send(&asked).await;
            held().await;
        }
        Kill::Asked(makes) => {
            tower.makes(makes);
            client.send(&asked).await;
            tower.until_made(1).await;
            client.state().await;
        }
        Kill::Bot(step) => {
            tower.makes(Makes::Late);
            client.send(&asked).await;
            tower.until_made(1).await;
            client.state().await;
            world.gate.freeze_at(step);
            tower.makes(Makes::Says);
            held().await;
        }
        Kill::Keep(kept) => {
            tower.settles(kept);
            let bot = made(client.ask_with(&asked).await).bot_id;
            tower.until_asked(&Question::Keep(bot), 1).await;
            client.state().await;
        }
    }
    let mut next = as_killed(&world);
    let left = (
        next.count("SELECT count(*) FROM wishes"),
        next.count("SELECT count(*) FROM app_bots"),
    );
    // What the dead one was still to do is never done.
    world.gate.freeze();
    tower.makes(Makes::Says);
    tower.settles(true);
    next.start().await;
    let mut client = next.client("web").await;
    let answer = client.ask_with(&asked).await;
    let bot = made(answer.clone()).bot_id;
    assert_eq!(client.ask_with(&asked).await, answer, "{kill:?}");
    let kept = [(bot.clone(), State::Kept)];
    tower.until(|_| states(&tower) == kept).await;
    let state = client.state().await;
    assert_eq!(state.bots.len(), 1, "{kill:?}");
    assert_eq!(state.bots[0].bot_id, bot, "{kill:?}");
    let notice = state.bots[0].folder_notice.as_ref();
    assert_eq!(notice.map(|n| n.waiting), Some(0), "{kill:?}");
    assert_eq!(state.channels.len(), 1, "{kill:?}");
    world.gate.thaw();
    left
}

/// The outcome of each kill, by the table of what each side has. In every one the same command, sent again
/// to the next process, is answered with one bot, and the computer keeps that one alone.
#[tokio::test]
async fn a_kill_at_any_step_of_making_a_bot_leaves_one_bot() {
    use Step::{Applied, Begun, Committed, Told};
    let (nothing, a_wish, a_bot) = ((0, 0), (1, 0), (0, 1));
    for (kill, left) in [
        (Kill::Wish(Begun), nothing),
        (Kill::Wish(Applied), nothing),
        (Kill::Wish(Committed), a_wish),
        (Kill::Wish(Told), a_wish),
        (Kill::Asked(Makes::Deaf), a_wish),
        (Kill::Asked(Makes::Mute), a_wish),
        (Kill::Bot(Begun), a_wish),
        (Kill::Bot(Applied), a_wish),
        (Kill::Bot(Committed), a_bot),
        (Kill::Bot(Told), a_bot),
        (Kill::Keep(false), a_bot),
        (Kill::Keep(true), a_bot),
    ] {
        assert_eq!(killed_at(kill).await, left, "{kill:?}");
    }
}

// ---------- a device that is removed ----------

/// Orders the removal of the guest `phone`, as the computer's own command does.
fn removes_phone(world: &World) -> tokio::task::JoinHandle<serde_json::Value> {
    let one = serde_json::json!({ "order": "remove", "clientId": "client_phone" });
    let socket = world.socket();
    tokio::spawn(async move { support::device::order(&socket, one).await })
}

async fn until_waiting(world: &World, behind: usize) {
    soon(async {
        while !(world.gate.holds() && world.queued().1 == behind) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
}

async fn assert_removed(client: &mut Client) {
    let why = (1008, "deviceRemoved".to_owned());
    assert_eq!(client.closed().await, Some(why));
}

/// Whatever a removed device sent that the service had not come to does nothing: no bot, no question to the
/// computer, no notice dismissed or read. It is so for a connection the core knows, and for one whose `hello`
/// came behind the removal too.
#[tokio::test]
async fn what_a_removed_device_had_on_its_way_makes_nothing_and_dismisses_nothing() {
    let tower = Tower::default();
    let mut timing = timing(HANG * 2);
    timing.tick = HANG * 2;
    let world = World::with_tower(&tower, timing).await;
    let mut web = world.client("web").await;
    let bot = made(make(&mut web, "Pipa", uses("Projetos/notas")).await).bot_id;
    tower.until_asked(&Question::Keep(bot.clone()), 1).await;
    let mut phone = world.client("phone").await;
    let mut early = world.stranger("phone").await;
    let makes = asks_for(&mut phone, "Bento", uses("Projetos/cartazes")).await;
    let notice = phone.state().await.bots[0].folder_notice.clone();
    let notice_id = notice.clone().expect("a notice").notice_id;
    web.state().await;
    let asked = tower.asked();

    world.gate.freeze();
    let removal = removes_phone(&world);
    until_waiting(&world, 0).await;
    let greeted = phone.frames.len();
    let hello = Command::Hello(Hello {
        contract_version: CONTRACT_VERSION,
    });
    early.send(&envelope(hello)).await;
    let read = ReadFolderNotices {
        bot_id: bot.clone(),
    };
    let seen = SeenNotice {
        bot_id: bot,
        notice_id,
    };
    let late = [
        Command::MakeBot(makes),
        read_folders(None),
        Command::ReadFolderNotices(read),
        Command::NoticeBots(NoticeBots {
            notices: list(vec![seen]),
        }),
    ];
    for command in late {
        phone.send(&envelope(command.clone())).await;
        early.send(&envelope(command)).await;
    }
    until_waiting(&world, 9).await;
    world.gate.thaw();
    // The connections share this thread, so none of them cuts itself before the core did all of it.
    let began = std::time::Instant::now();
    while world.queued() != (0, 0) {
        assert!(began.elapsed() < HANG, "the core has not come to them");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(removal.await.expect("answered")["told"], "removed");
    assert_removed(&mut phone).await;
    assert_removed(&mut early).await;
    let heard = |client: &Client, from: usize| {
        let frames = client.frames[from..].iter();
        frames
            .filter(|f| matches!(f, ServiceFrame::Reply(_)))
            .count()
    };
    assert_eq!((heard(&phone, greeted), heard(&early, 0)), (0, 0));
    let state = web.state().await;
    assert_eq!(state.bots.len(), 1);
    assert_eq!(state.bots[0].folder_notice, notice);
    assert_eq!(tower.asked(), asked);
}

/// No bot is born of a removed device. What the computer did for it is taken back, also when its answer is on
/// the way, and it is not asked again. The folder was there before, so it stays. Nobody else's bot is
/// touched.
#[tokio::test]
async fn a_bot_asked_for_by_a_device_that_is_then_removed_is_taken_back() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    tower.makes(Makes::Late);
    let others = asks_for(&mut web, "Bento", uses("Projetos/notas")).await;
    let others = envelope(Command::MakeBot(others));
    web.send(&others).await;
    let other = tower.until_made(1).await;
    let asked = asks_for(&mut phone, "Pipa", uses("Projetos/cartazes")).await;
    phone.send(&envelope(Command::MakeBot(asked))).await;
    let bot = tower.until_made(2).await;
    let told = removes_phone(&world).await.expect("answered");
    assert_eq!(told["told"], "removed");
    assert_removed(&mut phone).await;
    tower.until_asked(&Question::TakeBack(bot.clone()), 1).await;
    // Nobody waits for its answer any more. The other's is awaited still.
    soon(async {
        while tower.open() > 1 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;

    // The answers come now. The computer goes and comes too, after which what is still wished is asked again.
    tower.makes(Makes::Says);
    let before = times(&tower, &Question::List);
    tower.go();
    tower.come();
    tower.until_asked(&Question::List, before + 1).await;
    assert_eq!(made(web.reply_to(&others.command_id).await).bot_id, other);
    tower.until_asked(&Question::Keep(other.clone()), 1).await;
    // The name is free, and so is the folder.
    let mine = made(make(&mut web, "Pipa", uses("Projetos/cartazes")).await).bot_id;
    tower.until_asked(&Question::Keep(mine.clone()), 1).await;
    assert_eq!(times(&tower, &Question::Make(bot)), 1);
    let mut left = states(&tower);
    left.sort_by_key(|(bot, _)| *bot != other);
    assert_eq!(left, [(other, State::Kept), (mine, State::Kept)]);
    assert!(tower.has_folder("Projetos/cartazes"));
    assert_eq!(web.state().await.bots.len(), 2);
}

/// The same over a restart: whether the device left before the service stopped, with the computer out of
/// reach, or the next one finds a wish of a device that is no longer authorised.
#[tokio::test]
async fn a_wish_of_a_device_that_left_is_undone_and_never_asked_again_by_the_next_service() {
    for by_hand in [None, Some("removed"), Some("expired")] {
        let tower = Tower::default();
        tower.makes(Makes::Mute);
        let mut world = world(&tower).await;
        let mut phone = world.client("phone").await;
        let asked = asks_for(&mut phone, "Pipa", fresh("a")).await;
        phone.send(&envelope(Command::MakeBot(asked))).await;
        let bot = tower.until_made(1).await;
        phone.state().await;
        tower.go();
        if by_hand.is_none() {
            removes_phone(&world).await.expect("answered");
            assert_removed(&mut phone).await;
        }
        drop(phone);
        world.stop().await;
        let undo = Question::TakeBack(bot.clone());
        assert_eq!(times(&tower, &undo), 0, "it was out of reach");
        if let Some(why) = by_hand {
            let sql = rusqlite::Connection::open(world.path()).expect("the store");
            let leaves =
                "UPDATE devices SET gone = ?1, gone_age = 0 WHERE client_id = 'client_phone'";
            assert_eq!(sql.execute(leaves, [why]).expect("it leaves"), 1);
        }
        tower.makes(Makes::Says);
        world.start().await;
        let mut web = world.client("web").await;
        tower.come();
        tower.until_asked(&undo, 1).await;
        assert_eq!(states(&tower), [], "{by_hand:?}");
        assert!(!tower.has_folder("FoldBots/a"));
        assert!(web.state().await.bots.is_empty());
        no_wish_is_left(&world).await;
        assert_eq!(times(&tower, &Question::Make(bot)), 1, "{by_hand:?}");
    }
}

// ---------- when the two meet again ----------

/// The rows of the table with a bot in the space. A bot on the way out comes back by `take back`: the
/// computer refuses to keep that one.
#[tokio::test]
async fn a_bot_of_the_space_is_kept_whatever_state_the_computer_has_it_in() {
    let (keep, back) = (
        Question::Keep as fn(_) -> _,
        Question::TakeBack as fn(_) -> _,
    );
    for (state, asks) in [
        (State::Held, keep),
        (State::Changing, keep),
        (State::Leaving, back),
    ] {
        let tower = Tower::default();
        let world = world(&tower).await;
        let mut client = world.client("web").await;
        let bot = made(make(&mut client, "Pipa", fresh("a")).await).bot_id;
        tower.until_asked(&keep(bot.clone()), 1).await;
        tower.go();
        tower.put(&bot.0, state);
        let before = tower.asked().len();
        tower.come();
        let asked = tower.until(|asked| asked.len() >= before + 2).await;
        assert_eq!(asked[before..], [Question::List, asks(bot.clone())]);
        assert_eq!(states(&tower), [(bot, State::Kept)], "{state:?}");
    }
}

/// The computer is undoing the bot, or removes it for good, and brings it back for nobody. The space keeps
/// it, and the owner decides.
#[tokio::test]
async fn a_bot_the_computer_does_not_bring_back_stays_in_the_space() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let undoing = made(make(&mut client, "Pipa", fresh("a")).await).bot_id;
    let removed = made(make(&mut client, "Bento", fresh("b")).await).bot_id;
    for bot in [&undoing, &removed] {
        tower.until_asked(&Question::Keep(bot.clone()), 1).await;
    }
    tower.go();
    tower.alter(&undoing, |bot| bot.state = State::Undoing);
    tower.alter(&removed, |bot| {
        (bot.state, bot.forgetting) = (State::Leaving, true);
    });
    let before = tower.asked().len();
    tower.come();
    let asked = tower.until(|asked| asked.len() >= before + 2).await;
    let back = Question::TakeBack(removed.clone());
    assert_eq!(asked[before..], [Question::List, back]);
    let mut left = states(&tower);
    left.sort_by_key(|(bot, _)| *bot != undoing);
    let stays = [(undoing, State::Undoing), (removed, State::Leaving)];
    assert_eq!(left, stays);
    assert_eq!(client.state().await.bots.len(), 2);
}

/// The rows with nothing in the space. What the computer keeps is stopped, and nobody deletes it. One on
/// the way to other places is kept first: the computer does not stop it before that.
#[tokio::test]
async fn a_bot_the_space_does_not_have_is_taken_back_or_stopped_and_never_deleted() {
    let tower = Tower::default();
    for (bot, state) in [
        ("held", State::Held),
        ("kept", State::Kept),
        ("changing", State::Changing),
        ("leaving", State::Leaving),
        ("undoing", State::Undoing),
    ] {
        tower.put(bot, state);
    }
    let world = world(&tower).await;
    let named = |bot: &str| BotId(bot.into());
    for bot in ["kept", "changing", "leaving"] {
        tower.until_asked(&Question::Stop(named(bot)), 1).await;
    }
    for bot in ["held", "undoing"] {
        let undo = Question::TakeBack(named(bot));
        tower.until_asked(&undo, 1).await;
    }
    let left = [
        ("changing", State::Leaving),
        ("kept", State::Leaving),
        ("leaving", State::Leaving),
    ];
    assert_eq!(states(&tower), left.map(|(bot, state)| (named(bot), state)));
    let asked = tower.asked();
    assert_eq!(asked.len(), 7, "{asked:?}");
    let place = |question| asked.iter().position(|q| *q == question);
    let changing = named("changing");
    let keep = place(Question::Keep(changing.clone()));
    assert!(keep.is_some() && keep < place(Question::Stop(changing)));
    let mut client = world.client("web").await;
    assert!(client.state().await.bots.is_empty());
}

/// An old copy of the store came back with a wish in it, and the computer has long kept that bot. When it
/// does not make it again it is as any other the space does not have: stopped at once if it was kept.
#[tokio::test]
async fn a_wish_for_a_bot_the_computer_has_and_does_not_make_ends_and_the_bot_is_stopped() {
    let unreachable = rejected(Why::ComputerUnreachable);
    let cannot = refused(Why::FolderRefused, Some(FolderProblem::CannotWork), None);
    for (had, answer, left) in [
        (State::Held, cannot.clone(), None),
        (State::Kept, cannot, Some(State::Leaving)),
        (State::Changing, unreachable.clone(), Some(State::Leaving)),
        (State::Leaving, unreachable.clone(), Some(State::Leaving)),
        (State::Undoing, unreachable, None),
    ] {
        let tower = Tower::default();
        tower.makes(Makes::Mute);
        let mut world = world(&tower).await;
        let mut client = world.client("web").await;
        let asked = asks_for(&mut client, "Pipa", uses("Projetos/notas")).await;
        let asked = envelope(Command::MakeBot(asked));
        client.send(&asked).await;
        let bot = tower.until_made(1).await;
        client.state().await;
        drop(client);
        world.stop().await;
        tower.alter(&bot, |bot| {
            (bot.state, bot.runs) = (had, false);
            if had == State::Held {
                // Made for another question, so it is not the bot this one asks for.
                bot.with = Some((uses("Projetos/notas"), Publishes::OnItsOwn));
            }
        });
        let before = tower.asked().len();
        starts_and_compares(&mut world, &tower).await;
        tower.makes(Makes::Says);
        let mut client = world.client("web").await;
        assert_eq!(client.ask_with(&asked).await, answer, "{had:?}");
        let (stop, undo) = (Question::Stop(bot.clone()), Question::TakeBack(bot.clone()));
        let (asks, never) = match left {
            Some(_) => (stop, undo),
            None => (undo, stop),
        };
        tower.until_asked(&asks, 1).await;
        let left: Vec<_> = left.map(|left| (bot, left)).into_iter().collect();
        assert_eq!(states(&tower), left, "{had:?}");
        assert!(!tower.asked()[before..].contains(&never), "{had:?}");
        assert!(client.state().await.bots.is_empty());
        assert!(tower.has_folder("Projetos/notas"));
    }
}

/// The computer could not undo what it did for a bot, and holds the folder. It goes on with that only when it
/// is asked, so it is asked at each meeting until the bot is gone, and the folder is free.
#[tokio::test]
async fn what_the_computer_could_not_undo_is_taken_back_when_the_two_meet_again() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let folder = || uses("Projetos/cartazes");
    tower.sticks(true);
    tower.refuses(NotMade::Full);
    let full = make(&mut client, "Pipa", folder()).await;
    assert_eq!(full, rejected(Why::ComputerFull));
    let bot = tower.until_made(1).await;
    assert_eq!(states(&tower), [(bot.clone(), State::Undoing)]);
    let cannot = refused(Why::FolderRefused, Some(FolderProblem::CannotWork), None);
    assert_eq!(make(&mut client, "Pipa", folder()).await, cannot);
    let undo = Question::TakeBack(bot);
    for (times, sticks) in [(1, true), (2, false)] {
        tower.sticks(sticks);
        tower.go();
        tower.come();
        tower.until_asked(&undo, times).await;
        assert_eq!(states(&tower).len(), usize::from(sticks));
    }
    made(make(&mut client, "Pipa", folder()).await);
    assert!(tower.has_folder("Projetos/cartazes"));
}

/// A refusal ends the wish as a yes does: what is left is the computer's to say, by the state it then has the
/// bot in, and takes no place among the wishes. The next meeting asks again.
#[tokio::test]
async fn a_take_back_that_is_refused_ends_the_wish_and_is_asked_again_at_the_next_meeting() {
    let tower = Tower::default();
    tower.makes(Makes::Mute);
    tower.sticks(true);
    let world = World::with_tower(&tower, timing(SHORT)).await;
    let mut client = world.client("web").await;
    let answer = make(&mut client, "Pipa", uses("Projetos/cartazes")).await;
    assert_eq!(answer, rejected(Why::ComputerUnreachable));
    let bot = tower.until_made(1).await;
    let undo = Question::TakeBack(bot.clone());
    tower.until_asked(&undo, 1).await;
    no_wish_is_left(&world).await;
    assert_eq!(times(&tower, &undo), 1);
    assert_eq!(states(&tower), [(bot, State::Undoing)]);
    tower.sticks(false);
    tower.go();
    tower.come();
    tower.until_asked(&undo, 2).await;
    assert_eq!(states(&tower), []);
}

/// A change with no way back is refused too, in a state that was kept once. The rows of "nothing" hold then.
#[tokio::test]
async fn a_change_that_cannot_go_back_ends_the_wish_and_the_next_meeting_stops_the_bot() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut phone = world.client("phone").await;
    let asked = asks_for(&mut phone, "Pipa", uses("Projetos/notas")).await;
    tower.makes(Makes::Mute);
    phone.send(&envelope(Command::MakeBot(asked))).await;
    let bot = tower.until_made(1).await;
    tower.alter(&bot, |bot| {
        (bot.state, bot.no_way_back) = (State::Changing, true);
    });
    removes_phone(&world).await.expect("removed");
    tower.until_asked(&Question::TakeBack(bot.clone()), 1).await;
    no_wish_is_left(&world).await;
    assert_eq!(states(&tower), [(bot.clone(), State::Changing)]);
    tower.go();
    tower.come();
    tower.until_asked(&Question::Stop(bot.clone()), 1).await;
    assert_eq!(states(&tower), [(bot, State::Leaving)]);
}

async fn no_wish_is_left(world: &World) {
    soon(async {
        while as_killed(world).count("SELECT count(*) FROM wishes") > 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

/// The computer lost the bot, as when its disk was put back. The space keeps it, and takes it out by itself
/// for no reason.
#[tokio::test]
async fn a_bot_the_computer_does_not_have_stays_in_the_space() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let bot = made(make(&mut client, "Pipa", fresh("a")).await).bot_id;
    tower.until_asked(&Question::Keep(bot.clone()), 1).await;
    tower.go();
    tower.lose(&bot);
    let lists = times(&tower, &Question::List);
    tower.come();
    tower.until_asked(&Question::List, lists + 1).await;
    assert_eq!(client.state().await.bots[0].bot_id, bot);
}

// ---------- beside the bots of the file ----------

#[tokio::test]
async fn a_bot_of_the_app_stays_beside_those_of_the_file_which_win_its_name_and_its_id() {
    let tower = Tower::default();
    let mut world = world(&tower).await;
    let mut client = world.client("web").await;
    let first = made(make(&mut client, "Pipa", fresh("a")).await);
    let second = made(make(&mut client, "Bento", fresh("b")).await).bot_id;
    drop(client);
    world.stop().await;
    let look = a_bot("b", "b", BotActivity::Idle).look;
    let of_file = |id: &str, name: &str| {
        let bot = serde_json::json!([{ "id": id, "name": name, "role": "Lab", "look": look }]);
        Some(serde_json::from_value(bot).expect("bots"))
    };
    // The file brings a bot of the first one's name.
    world.bots = of_file("lia", "PIPA");
    world.start().await;
    let mut client = world.client("web").await;
    let named = |state: &StateRead| -> Vec<_> {
        let bots = state.bots.iter();
        bots.map(|b| (b.name.as_str().to_owned(), b.made_in_file))
            .collect()
    };
    let shown = |name: &str, in_file| (name.to_owned(), Some(in_file));
    let state = client.state().await;
    let all = [
        shown("Pipa 2", false),
        shown("Bento", false),
        shown("PIPA", true),
    ];
    assert_eq!(named(&state), all);
    // Both still work, with no pause for not being in the file.
    assert!(state.bots.iter().all(|b| b.activity == BotActivity::Idle));
    assert_eq!(client.ask(post(&first.channel_id.0, "oi")).await, ACCEPTED);
    assert_eq!(world.hand.wait(1).await[0].bot, first.bot_id);
    drop(client);
    world.stop().await;
    // It takes the second one's id.
    world.bots = of_file(&second.0, "Lia");
    world.start().await;
    let mut client = world.client("web").await;
    let state = client.state().await;
    let of = |id: &BotId| state.bots.iter().find(|b| b.bot_id == *id).expect("there");
    assert_eq!(of(&second).name.as_str(), "Lia");
    assert_eq!(of(&second).made_in_file, Some(true));
    let read = Command::ReadBotSettings(ReadBotSettings { bot_id: second });
    assert_eq!(client.ask(read).await, rejected(Why::MadeInFile));
}

// ---------- folders ----------

fn read_folders(path: Option<&str>) -> Command {
    Command::ReadFolders(ReadFolders {
        path: path.map(|path| FolderPath(path.into())),
        after: None,
    })
}

#[tokio::test]
async fn the_owner_looks_at_the_folders_of_the_computer() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let bot = made(make(&mut client, "Pipa", uses("Projetos/notas")).await).bot_id;
    let answer = client.ask(read_folders(Some("Projetos"))).await;
    let Reply::FoldersRead(FoldersRead { folders, more }) = answer else {
        panic!("no folders: {answer:?}");
    };
    let seen: Vec<_> = folders
        .iter()
        .map(|f| (f.name.0.as_str(), f.state.clone(), f.bot_id.clone()))
        .collect();
    let cartazes = ("cartazes", FolderState::Free, None);
    let notas = ("notas", FolderState::TakenByBot, Some(bot));
    assert_eq!((seen, more), (vec![cartazes, notas], false));
    let none = refused(Why::FolderRefused, Some(FolderProblem::Missing), None);
    assert_eq!(client.ask(read_folders(Some("none"))).await, none);
}

/// The bot is not in the space yet, and its folder is taken all the same, by the id it is to have. So it is
/// in the refusal of a second bot for that folder.
#[tokio::test]
async fn a_folder_of_a_bot_on_its_way_is_taken_by_that_bot() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut phone = world.client("phone").await;
    let mut web = world.client("web").await;
    let folder = || uses("Projetos/cartazes");
    let asked = asks_for(&mut phone, "Pipa", folder()).await;
    tower.makes(Makes::Late);
    phone.send(&envelope(Command::MakeBot(asked))).await;
    let bot = tower.until_made(1).await;
    let answer = web.ask(read_folders(Some("Projetos"))).await;
    let Reply::FoldersRead(read) = answer else {
        panic!("no folders: {answer:?}");
    };
    let cartazes = read.folders.iter().find(|f| f.name.0 == "cartazes");
    let cartazes = cartazes.expect("listed");
    let taken = (&FolderState::TakenByBot, Some(&bot));
    assert_eq!((&cartazes.state, cartazes.bot_id.as_ref()), taken);
    let second = asks_for(&mut web, "Bento", folder()).await;
    let second = envelope(Command::MakeBot(second));
    tower.refuses(NotMade::Folder {
        problem: FolderProblem::TakenByBot,
        bot: Some(bot.clone()),
    });
    web.send(&second).await;
    tower.until_made(2).await;
    let begun = web.state().await;
    assert!(begun.bots.is_empty());
    tower.makes(Makes::Says);
    let taken = Some(FolderProblem::TakenByBot);
    let answer = web.reply_to(&second.command_id).await;
    assert_eq!(answer, refused(Why::FolderRefused, taken, Some(&bot)));
}

/// The wish is over and the computer has not taken the bot back, so no client is to hear of that bot.
#[tokio::test]
async fn a_folder_of_a_bot_that_is_yet_to_be_taken_back_is_open_only() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut phone = world.client("phone").await;
    let mut web = world.client("web").await;
    let asked = asks_for(&mut phone, "Pipa", uses("Projetos/cartazes")).await;
    tower.makes(Makes::Late);
    tower.settles(false);
    phone.send(&envelope(Command::MakeBot(asked))).await;
    let bot = tower.until_made(1).await;
    removes_phone(&world).await.expect("removed");
    tower.until_asked(&Question::TakeBack(bot), 1).await;
    let answer = web.ask(read_folders(Some("Projetos"))).await;
    let Reply::FoldersRead(read) = answer else {
        panic!("no folders: {answer:?}");
    };
    let cartazes = read.folders.iter().find(|f| f.name.0 == "cartazes");
    let cartazes = cartazes.expect("listed");
    let open = (&FolderState::OpenOnly, None);
    assert_eq!((&cartazes.state, cartazes.bot_id.as_ref()), open);
}

/// A read holds a place until it is answered, and those of one client hold no more than there are.
#[tokio::test]
async fn reads_of_folders_wait_their_time_and_a_client_past_them_is_told_to_try_later() {
    let tower = Tower::default();
    tower.makes(Makes::Deaf);
    let mut world = World::empty();
    world.timing = timing(SHORT);
    world.limits.folder_reads = 1;
    world.tower = Some(tower);
    world.start().await;
    let mut client = world.client("web").await;
    let first = envelope(read_folders(None));
    client.send(&first).await;
    let second = client.ask(read_folders(None)).await;
    assert_eq!(second, rejected(Why::Busy));
    let unreachable = rejected(Why::ComputerUnreachable);
    assert_eq!(client.reply_to(&first.command_id).await, unreachable);
    // Its place is free again.
    assert_eq!(client.ask(read_folders(None)).await, unreachable);
}

/// What counts is the reads the computer was asked, not who still waits: a device that leaves and comes back
/// has those it asked before. It has a share of them all, so another is served, and so is all else it asks.
#[tokio::test]
async fn a_device_that_leaves_its_reads_behind_takes_no_more_than_its_share() {
    let tower = Tower::default();
    tower.makes(Makes::Deaf);
    let world = world(&tower).await;
    let share = Limits::default().folder_reads_per_device;
    assert!(share < Limits::default().commands_in_flight);
    for round in 0..5 {
        let mut phone = world.client("phone").await;
        for _ in 0..share {
            phone.send(&envelope(read_folders(None))).await;
        }
        let past = phone.ask(read_folders(None)).await;
        assert_eq!(past, rejected(Why::Busy), "round {round}");
        assert_eq!(phone.ask(Command::Ping).await, ACCEPTED);
        assert_eq!(times(&tower, &Question::Folders), share, "round {round}");
        drop(phone);
        world.gone().await;
    }
    let mut web = world.client("web").await;
    web.send(&envelope(read_folders(None))).await;
    tower.until_asked(&Question::Folders, share + 1).await;
    assert_eq!(tower.open(), share + 1);
}

/// What a connection waited for keeps no place of it once it ended.
#[tokio::test]
async fn a_connection_that_ended_leaves_its_seat_whatever_it_waited_for() {
    let tower = Tower::default();
    tower.makes(Makes::Deaf);
    let mut world = World::empty();
    world.timing = timing(HANG * 2);
    world.limits.connections_per_client = 1;
    world.tower = Some(tower.clone());
    world.start().await;
    let mut phone = world.client("phone").await;
    let bot = asks_for(&mut phone, "Pipa", fresh("a")).await;
    phone.send(&envelope(Command::MakeBot(bot))).await;
    phone.send(&envelope(read_folders(None))).await;
    tower.until(|asked| asked.len() >= 3).await;
    drop(phone);
    soon(async {
        loop {
            let mut again = world.stranger("phone").await;
            let hello = Command::Hello(Hello {
                contract_version: CONTRACT_VERSION,
            });
            again.send(&envelope(hello)).await;
            if again.next().await.is_ok() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

// ---------- versions ----------

/// What the program is today: it has no computer to ask, so it says nothing it cannot keep.
#[tokio::test]
async fn a_service_with_no_computer_offers_none_of_it() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    let state = client.state().await;
    assert_eq!(state.abilities, Some(list(vec![])));
    assert_eq!(state.computer, None);
    let no = rejected(Why::NotOffered);
    assert_eq!(make(&mut client, "Pipa", fresh("a")).await, no);
    assert_eq!(client.ask(read_folders(None)).await, no);
    let settings = ReadBotSettings { bot_id: bento() };
    assert_eq!(client.ask(Command::ReadBotSettings(settings)).await, no);
}

/// An older client keeps what it does not know as unknown, up to 40,000 characters. Everything else it is
/// sent is of a kind it has.
#[tokio::test]
async fn a_client_of_version_four_sees_the_bot_a_newer_one_made() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut old = world.stranger("old").await;
    let hello = Hello {
        contract_version: 4,
    };
    let welcome = old.ask(Command::Hello(hello)).await;
    assert!(matches!(welcome, Reply::Welcome(_)), "{welcome:?}");
    old.state().await;
    let mut new = world.client("new").await;
    let bot = made(make(&mut new, "Pipa", uses("Projetos/notas")).await);
    tower.go();
    // Its message says nothing of who answers, and reaches the bot.
    let state = old.state().await;
    assert_eq!(state.bots[0].name.as_str(), "Pipa");
    assert_eq!(state.channels[0].channel_id, bot.channel_id);
    assert_eq!(old.ask(post(&bot.channel_id.0, "oi")).await, ACCEPTED);
    assert_eq!(world.hand.wait(1).await[0].bot, bot.bot_id);
    let gone = |e: &Event| matches!(e, Event::ComputerChanged(_)).then_some(());
    if !old.frames.iter().any(|frame| match frame {
        ServiceFrame::Event(e) => gone(&e.event).is_some(),
        ServiceFrame::Reply(_) => false,
    }) {
        old.event(gone).await;
    }
    let golden = concat!(env!("CARGO_MANIFEST_DIR"), "/../client-contract/golden/v4");
    let kinds: std::collections::BTreeSet<String> = std::fs::read_dir(golden)
        .expect("the fixtures")
        .filter_map(|file| {
            let text = std::fs::read_to_string(file.expect("a fixture").path()).ok()?;
            let frame: serde_json::Value = serde_json::from_str(&text).ok()?;
            Some(frame["event"]["type"].as_str()?.to_owned())
        })
        .collect();
    let mut unknown = std::collections::BTreeSet::new();
    for frame in &old.frames {
        let ServiceFrame::Event(event) = frame else {
            continue;
        };
        let frame = serde_json::to_value(&event.event).expect("json");
        let kind = frame["type"].as_str().expect("a kind").to_owned();
        if !kinds.contains(&kind) {
            assert!(frame.to_string().len() < 40_000);
            unknown.insert(kind);
        }
    }
    let new = ["channelChanged", "computerChanged"].map(str::to_owned);
    assert_eq!(unknown, new.into());
}
