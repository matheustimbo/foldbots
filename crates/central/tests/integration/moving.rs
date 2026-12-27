//! A bot of the app that the owner has work in another folder: all of the edit or none of it, what the bot is told
//! and what it is not, and what is left when the service stops at any step.

use crate::changing::*;
use crate::support;

use central::Step;
use central::computer::{NotChanged, State};
use central::engine::{Body, GoOn, Moved, Report, Seat, Turn};
use client_contract::CommandRejection as Why;
use client_contract::*;
use std::time::Duration;
use support::client::*;
use support::computer::{Question, Resident, Tower};
use support::*;

/// Another folder with a name of its own, in one edit.
fn goes(bot: &BotId, folder: FolderChoice) -> CommandEnvelope {
    envelope(Command::EditBot(EditBot {
        name: Some(text("Bia")),
        publishes: Some(Publishes::AsksAlways),
        folder: Some(folder),
        ..nothing(bot)
    }))
}

fn notas() -> FolderChoice {
    use_folder("Projetos/notas")
}

/// The bot as the computer has it.
fn resident(tower: &Tower, bot: &BotId) -> Resident {
    let mut bots = tower.bots().into_iter();
    bots.find(|has| has.at.bot == *bot).expect("a bot it has")
}

/// The generation and the folder the computer has a bot at.
fn place(tower: &Tower, bot: &BotId) -> (u64, String) {
    let bot = resident(tower, bot);
    (bot.at.generation, bot.folder)
}

fn at(generation: u64, folder: &str) -> (u64, String) {
    (generation, folder.to_owned())
}

/// All the owner sees of a bot.
async fn whole(client: &mut Client, bot: &BotId) -> (Bot, BotSettings) {
    (shown(client, bot).await, settings(client, bot).await)
}

#[tokio::test]
async fn a_bot_goes_to_another_folder_with_the_rest_of_the_edit() {
    let tower = Tower::whole();
    let mut world = world(&tower).await;
    let mut phone = world.client("phone").await;
    let mut client = world.client("web").await;
    let BotMade {
        bot_id: bot,
        channel_id,
        ..
    } = pipa(&mut client, &tower).await;
    phone.state().await;
    client.ask(post(&channel_id.0, "oi")).await;
    world.hand.wait(1).await;
    let before = settings(&mut client, &bot).await;

    let from = client.frames.len();
    let edit = goes(&bot, notas());
    assert_eq!(client.ask_with(&edit).await, ACCEPTED);
    assert_eq!(client.ask_with(&edit).await, ALREADY);
    until_state(&tower, &bot, Some(State::Kept)).await;
    assert_eq!(place(&tower, &bot), at(2, "Projetos/notas"));
    assert_eq!(
        resident(&tower, &bot).publishes,
        Some(Publishes::AsksAlways)
    );
    // The folder it left is the owner's, with all that is in it.
    assert!(tower.has_folder("FoldBots/convites"));

    let after = BotSettings {
        folder: FolderPath("Projetos/notas".into()),
        publishes: Publishes::AsksAlways,
        ..before
    };
    let (now, now_settings) = whole(&mut client, &bot).await;
    assert_eq!(now_settings, after);
    assert_eq!(now.name.as_str(), "Bia");
    let event = Event::BotChanged(BotChanged { bot: now.clone() });
    assert_eq!(events(&client, from), [event]);
    // Whoever holds another device learns that this one opened a folder that existed.
    let notice = now.folder_notice.expect("a notice");
    assert_eq!(notice.folder_name.0, "notas");
    let is = |e: &Event| match e {
        Event::BotChanged(changed) => Some(changed.bot.folder_notice.clone()),
        _ => None,
    };
    assert_eq!(phone.event(is).await, Some(notice));

    // The engine knows where the bot is before it is handed anything there.
    let moved = world.hand.wait(2).await.pop().expect("two").body;
    let Body::Moved(moved) = moved else {
        panic!("not the move: {moved:?}");
    };
    let own = Seat {
        channel: channel_id.clone(),
        name: None,
    };
    assert_eq!(
        moved,
        Moved {
            generation: 1,
            folder: FolderPath("FoldBots/convites".into()),
            channels: vec![own],
            left: vec![],
            since: START,
        }
    );
    let told = world.hand.told().into_iter();
    let (there, handed_before) = told
        .rev()
        .find(|(told, _)| told.bot == bot)
        .expect("it was told");
    assert_eq!((there.generation, there.folder), (2, after.folder.clone()));
    assert_eq!(handed_before, 1);

    // What was said stays to be read, and nothing changes with a restart.
    world.stop().await;
    world.start().await;
    let mut client = world.client("web").await;
    assert_eq!(settings(&mut client, &bot).await, after);
    let page = client.page(&channel_id.0, None).await;
    assert_eq!(page.messages[0].text.as_str(), "oi");
    assert_eq!(place(&tower, &bot), at(2, "Projetos/notas"));

    // From there it goes on to a new one, and out of the space.
    let on = goes(&bot, fresh("convites"));
    assert_eq!(client.ask_with(&on).await, ACCEPTED);
    until_state(&tower, &bot, Some(State::Kept)).await;
    assert_eq!(place(&tower, &bot), at(3, "FoldBots/convites-2"));
    assert_eq!(client.ask(remove(&bot)).await, ACCEPTED);
    until_state(&tower, &bot, None).await;
    for folder in ["FoldBots/convites", "Projetos/notas", "FoldBots/convites-2"] {
        assert!(tower.has_folder(folder), "{folder}");
    }
}

#[tokio::test]
async fn a_bot_that_cannot_go_stays_as_it_was_and_works() {
    let tower = Tower::whole();
    let world = World::with_tower(&tower, timing(SHORT)).await;
    let mut client = world.client("web").await;
    let BotMade {
        bot_id: bot,
        channel_id,
        ..
    } = pipa(&mut client, &tower).await;
    let lola = made(&mut client, &tower, "Lola", notas()).await.bot_id;
    let before = whole(&mut client, &bot).await;
    let folder = |problem, by: Option<&BotId>| {
        Reply::CommandRejected(CommandRejected {
            reason: Why::FolderRefused,
            folder_problem: Some(problem),
            bot_id: by.cloned(),
        })
    };
    let make = |path: &str| {
        FolderChoice::Make(MakeFolder {
            path: FolderPath(path.into()),
        })
    };
    let full = Some(NotChanged::Full);
    let login = Some(NotChanged::LoginMayNotPublish);
    for (choice, refuses, reply) in [
        (
            use_folder("Projetos/nada"),
            None,
            folder(FolderProblem::Missing, None),
        ),
        (
            notas(),
            None,
            folder(FolderProblem::TakenByBot, Some(&lola)),
        ),
        (
            make("Projetos/cartazes"),
            None,
            folder(FolderProblem::Exists, None),
        ),
        (fresh("b"), full, rejected(Why::ComputerFull)),
        (fresh("b"), login, rejected(Why::LoginMayNotPublish)),
    ] {
        if let Some(why) = refuses {
            tower.refuses_change(why);
        }
        let edit = goes(&bot, choice.clone()).command;
        assert_eq!(once_it_may(&mut client, edit).await, reply, "{choice:?}");
        until_state(&tower, &bot, Some(State::Kept)).await;
        assert_eq!(whole(&mut client, &bot).await, before, "{choice:?}");
        assert_eq!(place(&tower, &bot), at(1, "FoldBots/convites"));
    }

    // It goes, and the word of that is lost: it comes back, and what the owner wrote meanwhile reaches it there.
    // The folder that was made for it goes too.
    tower.mute(true);
    let edit = goes(&bot, fresh("b"));
    let lost = soon(async {
        loop {
            let edit = envelope(edit.command.clone());
            client.send(&edit).await;
            client.ask(post(&channel_id.0, "oi")).await;
            assert_eq!(
                client.reply_to(&edit.command_id).await,
                rejected(Why::ComputerUnreachable)
            );
            if tower.asked().last() == Some(&Question::TakeBack(bot.clone()))
                && place(&tower, &bot).0 == 1
            {
                return;
            }
        }
    });
    lost.await;
    tower.mute(false);
    until_state(&tower, &bot, Some(State::Kept)).await;
    assert_eq!(place(&tower, &bot), at(1, "FoldBots/convites"));
    assert!(!tower.has_folder("FoldBots/b"));
    let now = whole(&mut client, &bot).await;
    assert_eq!(now.1, before.1);
    soon(async {
        while !handed(&world).ends_with(&["oi".into()]) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
    assert!(!handed(&world).contains(&"moved".to_owned()));
}

#[tokio::test]
async fn what_the_service_refuses_by_itself_never_reaches_the_computer() {
    // One that lets nobody change a folder, and one that opens none that exists.
    let all = [Ability::MakeBots, Ability::EditBots, Ability::ChangeFolder];
    for (abilities, choice) in [(&all[..2], fresh("b")), (&all[..], notas())] {
        let tower = Tower::with(abilities);
        let world = world(&tower).await;
        let mut client = world.client("web").await;
        let bot = pipa(&mut client, &tower).await.bot_id;
        let refused = client.ask_with(&goes(&bot, choice)).await;
        assert_eq!(refused, rejected(Why::NotOffered));
    }

    let tower = Tower::whole();
    let mut world = world(&tower).await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    let went = |tower: &Tower| tower.asked().contains(&Question::GoTo(bot.clone()));
    let reports = world.reports();
    let is = |activity| soon(reports.report(&bot, Report::Activity(activity)));
    is(BotActivity::Working).await.expect("taken");
    let busy = client.ask_with(&goes(&bot, notas())).await;
    assert_eq!(busy, rejected(Why::BotWorking));
    is(BotActivity::Idle).await.expect("taken");
    // Where it is already is no other folder: it forgets nothing.
    let same = Command::EditBot(EditBot {
        folder: Some(use_folder("FoldBots/convites")),
        ..nothing(&bot)
    });
    assert_eq!(client.ask(same).await, ACCEPTED);
    assert!(!went(&tower));
    assert_eq!(handed(&world), [""; 0]);

    // The notices of a bot are 20 at most, and no device may push one out.
    world.stop().await;
    let sql = rusqlite::Connection::open(world.path()).expect("the store");
    for n in 0..20 {
        sql.execute(
            "INSERT INTO notices (notice_id, bot_id, client_id, device_name, folder_name, at)
             VALUES ('ntc_' || ?2, ?1, 'client_x', 'x', 'y', '2026-12-21T09:00:00Z')",
            rusqlite::params![bot.0, n],
        )
        .expect("a notice");
    }
    drop(sql);
    world.start().await;
    let mut client = world.client("web").await;
    let full = client.ask_with(&goes(&bot, notas())).await;
    assert_eq!(full, rejected(Why::NoticesFull));
    assert!(!went(&tower));
    // A new folder leaves none.
    assert_eq!(client.ask_with(&goes(&bot, fresh("b"))).await, ACCEPTED);
}

/// The other device takes the name while the computer is at it. The bot comes back, and nothing of the edit is
/// left.
#[tokio::test]
async fn what_became_wrong_meanwhile_takes_all_of_it_back() {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut phone = world.client("phone").await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    let lola = made(&mut client, &tower, "Lola", fresh("l")).await.bot_id;
    let before = whole(&mut client, &bot).await;
    tower.late(true);
    let edit = goes(&bot, fresh("b"));
    client.send(&edit).await;
    tower.until_asked(&Question::GoTo(bot.clone()), 1).await;
    let name = Command::EditBot(EditBot {
        name: Some(text("Bia")),
        ..nothing(&lola)
    });
    assert_eq!(phone.ask(name).await, ACCEPTED);
    tower.late(false);
    let taken = Reply::CommandRejected(CommandRejected {
        reason: Why::NameTaken,
        folder_problem: None,
        bot_id: Some(lola),
    });
    assert_eq!(client.reply_to(&edit.command_id).await, taken);
    until_state(&tower, &bot, Some(State::Kept)).await;
    assert_eq!(place(&tower, &bot), at(1, "FoldBots/convites"));
    assert_eq!(whole(&mut client, &bot).await, before);
}

/// Nothing goes to the bot while nobody knows yet in which of the two folders it is. What it was at ends there.
#[tokio::test]
async fn what_the_owner_writes_meanwhile_waits_for_it_in_the_new_folder() {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let BotMade {
        bot_id: bot,
        channel_id,
        ..
    } = pipa(&mut client, &tower).await;
    tower.late(true);
    let edit = goes(&bot, notas());
    client.send(&edit).await;
    tower.until_asked(&Question::GoTo(bot.clone()), 1).await;
    assert_eq!(client.ask(post(&channel_id.0, "oi")).await, ACCEPTED);
    // The old session says a last thing, and asks.
    let reports = world.reports();
    for report in [
        Report::Activity(BotActivity::Working),
        wrote_in(&channel_id, "m", "Quase"),
        asks_in(&channel_id, "push"),
    ] {
        soon(reports.report(&bot, report)).await.expect("taken");
    }
    assert_eq!(client.state().await.requests.len(), 1);
    assert_eq!(world.hand.tries(), [0; 0]);
    let from = client.frames.len();
    tower.late(false);
    assert_eq!(client.reply_to(&edit.command_id).await, ACCEPTED);
    world.hand.wait(2).await;
    assert_eq!(handed(&world), ["moved", "oi"]);
    let state = client.state().await;
    assert_eq!(state.requests.len(), 0);
    let ended = events(&client, from);
    let stopped = |e: &Event| matches!(e, Event::MessageFailed(failed) if failed.reason == Some(FailureReason::Stopped));
    assert!(ended.iter().any(stopped), "{ended:?}");
    let resolved = |e: &Event| matches!(e, Event::BotRequestResolved(r) if r.resolution == Resolution::TaskCancelled);
    assert!(ended.iter().any(resolved), "{ended:?}");
    assert_eq!(state.bots[0].activity, BotActivity::Idle);
}

#[tokio::test]
async fn a_paused_bot_goes_and_stays_paused() {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let BotMade {
        bot_id: bot,
        channel_id,
        ..
    } = pipa(&mut client, &tower).await;
    client.ask(pause(&bot)).await;
    until_state(&tower, &bot, Some(State::Leaving)).await;
    client.ask(post(&channel_id.0, "oi")).await;
    assert_eq!(client.ask_with(&goes(&bot, notas())).await, ACCEPTED);
    until_state(&tower, &bot, Some(State::Leaving)).await;
    assert_eq!(place(&tower, &bot), at(2, "Projetos/notas"));
    assert_eq!(shown(&mut client, &bot).await.paused, Some(true));
    assert_eq!(handed(&world), [""; 0]);
    client.ask(resume(&bot)).await;
    world.hand.wait(3).await;
    assert_eq!(handed(&world), ["moved", "resumed", "oi"]);
}

/// Where a kill comes in a move.
#[derive(Clone, Copy, Debug)]
enum Kill {
    /// A step of the unit that writes what the computer is asked.
    Asked(Step),
    /// The computer was asked, and did not do it, or did and could not say so.
    Going(bool),
    /// A step of the unit that has the bot in the other folder in the space.
    Gone(Step),
}

/// Plays one kill, and gives whether the bot was in its old folder in the store it left. The next process has it
/// all as before or all as edited, and the same edit, sent again, ends with both sides in the new one.
async fn killed_at(kill: Kill) -> bool {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let BotMade {
        bot_id: bot,
        channel_id,
        ..
    } = pipa(&mut client, &tower).await;
    let edit = goes(&bot, notas());
    let asked = Question::GoTo(bot.clone());
    let after = "SELECT count(*) FROM bots JOIN app_bots USING (bot_id)
                 WHERE name = 'Bia' AND folder = 'Projetos/notas' AND generation = 2";
    let mut next = match kill {
        Kill::Asked(step) => {
            world.gate.walk();
            client.send(&edit).await;
            world.killed_at(step, "SELECT count(*) FROM changes").await
        }
        Kill::Going(does) => {
            tower.settles(does);
            tower.mute(true);
            client.send(&edit).await;
            tower.until_asked(&asked, 1).await;
            client.state().await;
            world.as_killed()
        }
        Kill::Gone(step) => {
            tower.late(true);
            client.send(&edit).await;
            tower.until_asked(&asked, 1).await;
            client.state().await;
            world.gate.walk();
            tower.late(false);
            world.killed_at(step, after).await
        }
    };
    let before = "SELECT count(*) FROM bots JOIN app_bots USING (bot_id)
                  WHERE name = 'Pipa' AND folder = 'FoldBots/convites' AND generation = 1";
    let was_before = next.count(before) == 1;
    assert_eq!(next.count(after) == 1, !was_before, "{kill:?}");
    let notices = next.count("SELECT count(*) FROM notices");
    assert_eq!(notices == 1, !was_before, "{kill:?}");
    // What the dead one was still to do is never done.
    world.gate.freeze();
    tower.settles(true);
    tower.mute(false);
    next.start().await;
    let mut client = next.client("web").await;
    assert_eq!(client.ask(post(&channel_id.0, "oi")).await, ACCEPTED);
    let again = client.ask_with(&edit).await;
    assert!(again == ACCEPTED || again == ALREADY, "{kill:?}: {again:?}");
    until_state(&tower, &bot, Some(State::Kept)).await;
    assert_eq!(place(&tower, &bot), at(2, "Projetos/notas"), "{kill:?}");
    soon(async {
        while !["moved", "oi"]
            .iter()
            .all(|w| handed(&next).contains(&(*w).to_owned()))
        {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
    next.stop().await;
    assert_eq!(next.count(after), 1, "{kill:?}");
    assert_eq!(next.count("SELECT count(*) FROM changes"), 0, "{kill:?}");
    assert_eq!(next.count("SELECT count(*) FROM notices"), 1, "{kill:?}");
    world.gate.thaw();
    was_before
}

#[tokio::test]
async fn a_kill_at_any_step_leaves_the_bot_in_one_folder_or_the_other() {
    use Step::{Applied, Begun, Committed, Told};
    for (kill, before) in [
        (Kill::Asked(Begun), true),
        (Kill::Asked(Applied), true),
        (Kill::Asked(Committed), true),
        (Kill::Asked(Told), true),
        (Kill::Going(false), true),
        (Kill::Going(true), true),
        (Kill::Gone(Begun), true),
        (Kill::Gone(Applied), true),
        (Kill::Gone(Committed), false),
        (Kill::Gone(Told), false),
    ] {
        assert_eq!(killed_at(kill).await, before, "{kill:?}");
    }
}

/// An old copy of the store, or of the computer's records, came back. A bot works only where the owner sees it,
/// and what is in either folder stays.
#[tokio::test]
async fn a_bot_the_two_have_in_different_folders_does_not_work() {
    for (state, comes_back) in [
        (State::Kept, false),
        (State::Held, false),
        (State::Changing, true),
    ] {
        let tower = Tower::whole();
        let mut world = world(&tower).await;
        let mut client = world.client("web").await;
        let bot = pipa(&mut client, &tower).await.bot_id;
        world.stop().await;
        tower.alter(&bot, |has| {
            let before = has.clone();
            has.at.generation = 2;
            has.folder = "Projetos/notas".into();
            has.own = false;
            has.state = state;
            has.before = (state == State::Changing).then(|| before.into());
        });
        world.start().await;
        let (then, there) = if comes_back {
            (State::Kept, at(1, "FoldBots/convites"))
        } else {
            (State::Leaving, at(2, "Projetos/notas"))
        };
        until_state(&tower, &bot, Some(then)).await;
        assert_eq!(place(&tower, &bot), there, "{state:?}");
        assert!(!tower.asked().contains(&Question::Forget(bot.clone())));
        for folder in ["FoldBots/convites", "Projetos/notas"] {
            assert!(tower.has_folder(folder), "{folder}");
        }
    }
}

/// An edit that names the folder the bot has already holds back what waits for it as a move does, and it is no
/// move: nothing is told to the bot that would bring the rest along. What the owner wrote meanwhile goes to it at
/// the end all the same, and does not wait until they write again.
#[tokio::test]
async fn what_waited_for_an_edit_with_the_same_folder_goes_once_it_is_over() {
    for refused in [None, Some(NotChanged::LoginMayNotPublish)] {
        let tower = Tower::whole();
        let world = world(&tower).await;
        let mut client = world.client("web").await;
        let BotMade {
            bot_id: bot,
            channel_id,
            ..
        } = pipa(&mut client, &tower).await;
        let reply = match &refused {
            None => ACCEPTED,
            Some(why) => {
                tower.refuses_change(why.clone());
                rejected(Why::LoginMayNotPublish)
            }
        };
        tower.late(true);
        let edit = goes(&bot, use_folder("FoldBots/convites"));
        client.send(&edit).await;
        tower.until_asked(&Question::Change(bot.clone()), 1).await;
        assert_eq!(client.ask(post(&channel_id.0, "oi")).await, ACCEPTED);
        assert_eq!(world.hand.tries(), [0; 0]);
        tower.late(false);
        assert_eq!(client.reply_to(&edit.command_id).await, reply);
        let expected: &[&str] = match refused {
            None => &["oi"],
            // The computer may have stopped it to undo the change.
            Some(_) => &["resumed", "oi"],
        };
        world.hand.wait(expected.len()).await;
        assert_eq!(handed(&world), expected);
    }
}

/// The engine cannot take the word of the move yet. A turn to stop passes it, since the bot may be at work in just
/// that one, and a new try waits for it: it would begin beside what is still to go along.
#[tokio::test]
async fn a_stop_passes_the_move_and_a_new_try_waits_for_it() {
    let tower = Tower::whole();
    let mut world = world(&tower).await;
    let mut client = world.client("web").await;
    let BotMade {
        bot_id, channel_id, ..
    } = pipa(&mut client, &tower).await;
    world.hand.down(true);
    let went = client.ask_with(&goes(&bot_id, notas())).await;
    assert_eq!(went, ACCEPTED);
    world.hand.wait_tries(1).await;
    world.stop().await;
    let turn = |message: &str| Turn::first(MessageId(message.into()));
    let bodies = [
        Body::GoOn(GoOn {
            channel: channel_id.clone(),
            turn: Turn {
                attempt: 2,
                ..turn("one")
            },
            request: "tidy".into(),
            steps: vec![],
        }),
        Body::Stop {
            channel: channel_id.clone(),
            turn: turn("two"),
        },
    ];
    let sql = rusqlite::Connection::open(world.path()).expect("the store");
    for body in bodies {
        let body = serde_json::to_string(&body).expect("json");
        let into = "INSERT INTO deliveries (bot_id, body) VALUES (?1, ?2)";
        sql.execute(into, [&bot_id.0, &body]).expect("it waits");
    }
    drop(sql);
    world.hand.down(false);
    // The word of the move is of no channel.
    world.hand.busy_but_for(Some(channel_id));
    world.start().await;
    world.hand.wait(1).await;
    tokio::time::sleep(SHORT).await;
    assert_eq!(handed(&world), ["stop two"]);
    world.hand.busy_but_for(None);
    world.hand.wait(3).await;
    assert_eq!(handed(&world), ["stop two", "moved", "go on with one"]);
}
