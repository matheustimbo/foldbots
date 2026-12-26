//! The owner's spaces: making, renaming and removing one, what is in each, and what clients of two versions
//! hear of it.

use crate::support;

use central::computer::State;
use central::{Limits, Seed, Step, Timing};
use client_contract::CommandRejection as Why;
use client_contract::*;
use std::time::Duration;
use support::client::*;
use support::computer::{Makes, Question, Tower};
use support::*;
use tokio_tungstenite::tungstenite::Message as Ws;

fn timing() -> Timing {
    Timing {
        computer: HANG * 2,
        retry: Duration::from_millis(5),
        ..Timing::default()
    }
}

/// A service with a computer to ask, over a space called `Casa` with no bots.
async fn world(tower: &Tower) -> World {
    World::with_tower(tower, timing()).await
}

fn make(name: &str) -> Command {
    Command::MakeSpace(MakeSpace { name: text(name) })
}

fn rename(space: &SpaceId, name: &str) -> Command {
    Command::RenameSpace(RenameSpace {
        space_id: space.clone(),
        name: text(name),
    })
}

fn remove(space: &SpaceId) -> Command {
    Command::RemoveSpace(RemoveSpace {
        space_id: space.clone(),
    })
}

fn made(reply: Reply) -> SpaceId {
    match reply {
        Reply::SpaceMade(made) => made.space_id,
        other => panic!("no space: {other:?}"),
    }
}

fn a_bot_in(space: &SpaceId, name: &str) -> Command {
    Command::MakeBot(MakeBot {
        space_id: space.clone(),
        name: text(name),
        job: text("Convites"),
        look: a_bot("b", "b", BotActivity::Idle).look,
        folder: FolderChoice::Fresh(FreshFolder {
            name: NewFolderName(name.into()),
        }),
        acts: Acts::Directly,
        publishes: Publishes::AsksToSend,
        strength: Strength::Fastest,
        role: None,
    })
}

async fn makes_bot(client: &mut Client, space: &SpaceId, name: &str) -> BotMade {
    match client.ask(a_bot_in(space, name)).await {
        Reply::BotMade(made) => made,
        other => panic!("no bot: {other:?}"),
    }
}

async fn spaces(client: &mut Client) -> Vec<Space> {
    client.state().await.spaces.expect("spaces").to_vec()
}

fn names(spaces: &[Space]) -> Vec<&str> {
    spaces.iter().map(|space| space.name.as_str()).collect()
}

async fn first(client: &mut Client) -> SpaceId {
    spaces(client).await[0].space_id.clone()
}

/// The lists of spaces that came in these frames, by their names.
fn told(frames: &[ServiceFrame]) -> Vec<Vec<String>> {
    let list = |frame: &ServiceFrame| match frame {
        ServiceFrame::Event(EventEnvelope {
            event: Event::SpacesChanged(e),
            ..
        }) => Some(e.spaces.iter().map(|s| s.name.to_string()).collect()),
        _ => None,
    };
    frames.iter().filter_map(list).collect()
}

/// Hears events until one brings the spaces of these names.
async fn hears(client: &mut Client, expected: &[&str]) {
    let spaces = |e: &Event| match e {
        Event::SpacesChanged(e) => Some(e.spaces.to_vec()),
        _ => None,
    };
    let heard = client.event(spaces).await;
    assert_eq!(names(&heard), expected);
}

// ---------- the three commands ----------

#[tokio::test]
async fn the_owner_makes_renames_and_removes_a_space() {
    let mut world = world(&Tower::default()).await;
    let mut phone = world.client("phone").await;
    phone.state().await;
    let mut client = world.client("web").await;
    let state = client.state().await;
    assert_eq!(
        state.abilities.expect("a list").last(),
        Some(&Ability::Spaces)
    );
    let casa = state.spaces.expect("spaces")[0].space_id.clone();

    // The list comes before the answer, to every client.
    let at = client.frames.len();
    let asked = envelope(make("Trabalho"));
    let answer = client.ask_with(&asked).await;
    let work = made(answer.clone());
    assert_eq!(told(&client.frames[at..]), [["Casa", "Trabalho"]]);
    assert!(matches!(client.frames.last(), Some(ServiceFrame::Reply(_))));
    hears(&mut phone, &["Casa", "Trabalho"]).await;
    let listed = spaces(&mut client).await;
    assert_eq!((&listed[0].space_id, &listed[1].space_id), (&casa, &work));
    assert_ne!(casa, work);

    assert_eq!(client.ask(rename(&work, "Loja")).await, ACCEPTED);
    hears(&mut phone, &["Casa", "Loja"]).await;
    // Of the first, the name that older clients read goes with it.
    assert_eq!(client.ask(rename(&casa, "Lar")).await, ACCEPTED);
    hears(&mut phone, &["Lar", "Loja"]).await;
    assert_eq!(client.state().await.space.name.as_str(), "Lar");

    // The answer is whole again, after a restart too, and makes no other.
    world.stop().await;
    world.start().await;
    let mut client = world.client("web").await;
    let position = client.state().await.position;
    assert_eq!(client.ask_with(&asked).await, answer);
    let state = client.state().await;
    assert_eq!(state.position, position);
    // The name in the configuration is that of a new store alone.
    assert_eq!(names(&state.spaces.expect("spaces")), ["Lar", "Loja"]);

    let gone = envelope(remove(&work));
    assert_eq!(client.ask_with(&gone).await, ACCEPTED);
    assert_eq!(client.ask_with(&gone).await, ALREADY);
    assert_eq!(told(&client.frames), [["Lar"]]);
    assert_eq!(names(&spaces(&mut client).await), ["Lar"]);
    // Its answer is remembered, and a new command does not find it.
    assert_eq!(client.ask_with(&asked).await, answer);
    let not_found = rejected(Why::NotFound);
    assert_eq!(client.ask(remove(&work)).await, not_found);
    for name in ["Outro", "Lar", ""] {
        assert_eq!(client.ask(rename(&work, name)).await, not_found, "{name:?}");
    }
}

#[tokio::test]
async fn a_name_another_space_has_and_a_blank_one_are_refused() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let casa = first(&mut client).await;
    makes_bot(&mut client, &casa, "Pipa").await;
    let shop = made(client.ask(make("Ateliê da Bia")).await);
    let position = client.state().await.position;
    // No bot is in the way, so none is named.
    let taken = rejected(Why::NameTaken);
    for name in ["Ateliê da Bia", " ATELIE  da bia "] {
        assert_eq!(client.ask(make(name)).await, taken, "{name}");
        assert_eq!(client.ask(rename(&casa, name)).await, taken, "{name}");
    }
    for name in ["", " \u{a0}\u{feff}"] {
        let invalid = rejected(Why::Invalid);
        assert_eq!(client.ask(make(name)).await, invalid, "{name:?}");
        assert_eq!(client.ask(rename(&casa, name)).await, invalid, "{name:?}");
    }
    // To the name it has: nothing changed, so nobody is told.
    assert_eq!(client.ask(rename(&shop, "Ateliê da Bia")).await, ACCEPTED);
    assert_eq!(client.state().await.position, position);
    // Its own name with other capitals is another writing of it, and a bot's name is free for a space.
    assert_eq!(client.ask(rename(&shop, "ATELIÊ da Bia")).await, ACCEPTED);
    made(client.ask(make("Pipa")).await);
    let listed = spaces(&mut client).await;
    assert_eq!(names(&listed), ["Casa", "ATELIÊ da Bia", "Pipa"]);
    // The name of one that was removed is free.
    assert_eq!(client.ask(remove(&shop)).await, ACCEPTED);
    made(client.ask(make("Ateliê da Bia")).await);
}

#[tokio::test]
async fn a_name_holds_sixty_characters_and_no_more() {
    let world = world(&Tower::default()).await;
    let mut client = world.client("web").await;
    let long = "ç".repeat(bounds::SPACE_NAME_MAX);
    made(client.ask(make(&long)).await);
    assert_eq!(spaces(&mut client).await[1].name.as_str(), long);
    let one_more = serde_json::json!({
        "commandId": new_id(),
        "command": { "type": "makeSpace", "name": format!("{long}ç") },
    });
    client.send_frame(Ws::text(one_more.to_string())).await;
    let (code, why) = client.closed().await.expect("closed with a reason");
    assert_eq!((code, &why[..]), (1007, "undecodableFrame"));
}

#[tokio::test]
async fn the_twenty_first_space_is_one_too_many() {
    let world = world(&Tower::default()).await;
    let mut client = world.client("web").await;
    let mut last = None;
    for n in 2..=bounds::SPACES_MAX {
        last = Some(made(client.ask(make(&format!("Espaço {n}"))).await));
    }
    assert_eq!(client.ask(make("mais um")).await, rejected(Why::TooMany));
    // A name that is taken is told first: it is what the owner can change.
    assert_eq!(client.ask(make("casa")).await, rejected(Why::NameTaken));
    assert_eq!(spaces(&mut client).await.len(), bounds::SPACES_MAX);
    let last = last.expect("a space");
    assert_eq!(client.ask(rename(&last, "outro nome")).await, ACCEPTED);
    assert_eq!(client.ask(remove(&last)).await, ACCEPTED);
    made(client.ask(make("mais um")).await);
}

/// A client whose memory is full could have made the space before and be asking again.
#[tokio::test]
async fn no_space_is_made_or_renamed_that_the_service_could_not_remember() {
    let mut world = World::empty();
    world.limits = Limits {
        commands_remembered: 1,
        ..Limits::default()
    };
    world.tower = Some(Tower::default());
    world.start().await;
    let mut client = world.client("web").await;
    let casa = first(&mut client).await;
    let work = made(client.ask(make("Trabalho")).await);
    let busy = rejected(Why::Busy);
    assert_eq!(client.ask(make("Loja")).await, busy);
    assert_eq!(client.ask(rename(&casa, "Lar")).await, busy);
    assert_eq!(told(&client.frames), [["Casa", "Trabalho"]]);
    assert_eq!(names(&spaces(&mut client).await), ["Casa", "Trabalho"]);
    // An id is never given twice, so to remove one a second time does nothing.
    let gone = envelope(remove(&work));
    assert_eq!(client.ask_with(&gone).await, ACCEPTED);
    assert_eq!(client.ask_with(&gone).await, rejected(Why::NotFound));
}

/// Without a computer that makes bots nothing could be put in another space.
#[tokio::test]
async fn a_service_that_makes_no_bots_offers_no_spaces() {
    for tower in [None, Some(Tower::with(&[Ability::Spaces]))] {
        let mut world = World::empty();
        world.tower = tower;
        world.start().await;
        let mut client = world.client("web").await;
        let state = client.state().await;
        assert_eq!(state.abilities, Some(list(vec![])));
        let casa = &state.spaces.expect("spaces")[0].space_id;
        for command in [make("Trabalho"), rename(casa, "Lar"), remove(casa)] {
            assert_eq!(client.ask(command).await, rejected(Why::NotOffered));
        }
        assert_eq!(names(&spaces(&mut client).await), ["Casa"]);
    }
}

// ---------- two at once ----------

#[tokio::test]
async fn of_two_devices_that_make_a_space_of_one_name_one_does() {
    let world = world(&Tower::default()).await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let (first, second) = (envelope(make("Trabalho")), envelope(make("TRABALHO ")));
    // Both are there before the service takes either.
    world.gate.freeze();
    web.send(&first).await;
    phone.send(&second).await;
    world.gate.thaw();
    let (one, other) = tokio::join!(
        web.reply_to(&first.command_id),
        phone.reply_to(&second.command_id)
    );
    let lost = match one {
        Reply::SpaceMade(_) => other,
        _ => {
            made(other);
            one
        }
    };
    assert_eq!(lost, rejected(Why::NameTaken));
    assert_eq!(spaces(&mut web).await.len(), 2);
}

#[tokio::test]
async fn one_command_sent_twice_at_once_makes_one_space() {
    let world = world(&Tower::default()).await;
    let mut client = world.client("web").await;
    let mut other = world.client("web").await;
    let asked = envelope(make("Trabalho"));
    world.gate.freeze();
    client.send(&asked).await;
    client.send(&asked).await;
    other.send(&asked).await;
    world.gate.thaw();
    let answer = client.reply_to(&asked.command_id).await;
    made(answer.clone());
    assert_eq!(client.reply_to(&asked.command_id).await, answer);
    assert_eq!(other.reply_to(&asked.command_id).await, answer);
    assert_eq!(names(&spaces(&mut client).await), ["Casa", "Trabalho"]);
    assert_eq!(told(&client.frames).len(), 1);
}

// ---------- what is in a space ----------

#[tokio::test]
async fn a_space_with_a_bot_and_the_last_one_are_not_removed() {
    let world = world(&Tower::default()).await;
    let mut client = world.client("web").await;
    let casa = first(&mut client).await;
    let not_empty = rejected(Why::SpaceNotEmpty);
    assert_eq!(client.ask(remove(&casa)).await, not_empty);
    let work = made(client.ask(make("Trabalho")).await);
    let pipa = makes_bot(&mut client, &work, "Pipa").await;
    assert_eq!(client.ask(remove(&work)).await, not_empty);
    let state = client.state().await;
    assert_eq!(state.bots[0].space_id, Some(work.clone()));
    assert_eq!(state.channels[0].channel_id, pipa.channel_id);
    assert_eq!(state.channels[0].space_id, Some(work.clone()));
    assert_eq!(names(&state.spaces.expect("spaces")), ["Casa", "Trabalho"]);
    // The first one is as any other. The next is then the first, and its name the one older clients read.
    assert_eq!(client.ask(remove(&casa)).await, ACCEPTED);
    let state = client.state().await;
    assert_eq!(state.space.name.as_str(), "Trabalho");
    assert_eq!(client.ask(remove(&work)).await, not_empty);
    assert_eq!(state.spaces.expect("spaces")[0].space_id, work);
}

/// A store can be filled with a bot that has no conversation. It is there all the same.
#[tokio::test]
async fn a_bot_with_no_conversation_holds_its_space() {
    let bots_alone = Seed {
        channels: vec![],
        ..seed()
    };
    let mut world = World::with(bots_alone, Limits::default(), timing()).await;
    world.stop().await;
    world.tower = Some(Tower::default());
    world.start().await;
    let mut client = world.client("web").await;
    let state = client.state().await;
    assert!(!state.bots.is_empty() && state.channels.is_empty());
    let of_the_bots = first(&mut client).await;
    made(client.ask(make("Trabalho")).await);
    let answer = client.ask(remove(&of_the_bots)).await;
    assert_eq!(answer, rejected(Why::SpaceNotEmpty));
    assert_eq!(client.state().await.bots, state.bots);
}

/// What a bot that is there or a channel does to the space it is in, once the owner removed the bot. No
/// command removes one yet, so the store is told.
#[tokio::test]
async fn a_space_with_a_removed_bot_goes_and_its_conversation_is_read_in_the_first() {
    let tower = Tower::default();
    let mut world = world(&tower).await;
    let mut client = world.client("web").await;
    let casa = first(&mut client).await;
    let work = made(client.ask(make("Trabalho")).await);
    let shop = made(client.ask(make("Loja")).await);
    let pipa = makes_bot(&mut client, &work, "Pipa").await;
    let bento = makes_bot(&mut client, &shop, "Bento").await;
    for channel in [&pipa.channel_id, &bento.channel_id] {
        assert_eq!(client.ask(post(&channel.0, "oi")).await, ACCEPTED);
    }
    world.hand.wait(2).await;
    drop(client);
    world.stop().await;
    let sql = rusqlite::Connection::open(world.path()).expect("the store");
    let at = timestamp(&world);
    sql.execute(
        "UPDATE bots SET removed_seq = ord, removed_at = ?1",
        [&at.0],
    )
    .expect("both removed");
    // One leaves a channel behind, which the owner made and which has no bot any more.
    sql.execute(
        "INSERT INTO channels (channel_id, name, space_id) VALUES ('ch_team', 'Equipe', ?1)",
        [&shop.0],
    )
    .expect("a channel");
    drop(sql);
    world.start().await;
    let mut client = world.client("web").await;
    let state = client.state().await;
    assert!(state.bots.is_empty());
    let channels: Vec<_> = state.channels.iter().map(|c| &c.channel_id.0[..]).collect();
    assert_eq!(channels, ["ch_team"]);
    let removed = |state: &StateRead| -> Vec<(BotId, SpaceId, ChannelId)> {
        let removed = state.removed_bots.as_ref().expect("a list").iter();
        removed
            .map(|b| (b.bot_id.clone(), b.space_id.clone(), b.channel_id.clone()))
            .collect()
    };
    let in_the = |space: &SpaceId, bot: &BotMade| {
        (bot.bot_id.clone(), space.clone(), bot.channel_id.clone())
    };
    assert_eq!(
        removed(&state),
        [in_the(&work, &pipa), in_the(&shop, &bento)]
    );
    let shown = &state.removed_bots.as_ref().expect("a list")[0];
    assert_eq!((shown.name.as_str(), &shown.removed_at), ("Pipa", &at));
    let last = shown.last_message.as_ref().expect("a message");
    assert_eq!(last.text.as_str(), "oi");

    // The channel without a bot is still the owner's.
    assert_eq!(
        client.ask(remove(&shop)).await,
        rejected(Why::SpaceNotEmpty)
    );
    assert_eq!(client.ask(remove(&work)).await, ACCEPTED);
    let state = client.state().await;
    assert_eq!(
        removed(&state),
        [in_the(&casa, &pipa), in_the(&shop, &bento)]
    );
    assert_eq!(names(&state.spaces.expect("spaces")), ["Casa", "Loja"]);
    let page = client.page(&pipa.channel_id.0, None).await;
    assert_eq!(page.messages[0].text.as_str(), "oi");
    // Once the first goes too, it is in the one that is the first then.
    assert_eq!(client.ask(remove(&casa)).await, ACCEPTED);
    let state = client.state().await;
    assert_eq!(
        removed(&state),
        [in_the(&shop, &pipa), in_the(&shop, &bento)]
    );
    drop(client);
    world.stop().await;
    assert_eq!(
        world.count("SELECT count(*) FROM pragma_foreign_key_check"),
        0
    );
}

/// The owner removes the only bot of a space. Until it is gone it holds the space, and from then on it does not.
#[tokio::test]
async fn a_bot_the_owner_removes_is_told_of_in_its_own_space_and_frees_it() {
    let tower = Tower::whole();
    let mut world = world(&tower).await;
    let mut client = world.client("web").await;
    let casa = first(&mut client).await;
    let work = made(client.ask(make("Trabalho")).await);
    let pipa = makes_bot(&mut client, &casa, "Pipa").await;
    let bento = makes_bot(&mut client, &work, "Bento").await;
    let channel = &bento.channel_id;
    assert_eq!(client.ask(post(&channel.0, "oi")).await, ACCEPTED);
    let is_kept = |bot: &BotId| {
        let is = |has: &support::computer::Resident| has.at.bot == *bot && has.state == State::Kept;
        tower.bots().iter().any(is)
    };
    soon(async {
        while !is_kept(&bento.bot_id) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;

    // The computer stops it, and its word comes later.
    tower.settles(false);
    let mut phone = world.client("phone").await;
    let gone = envelope(Command::RemoveBot(RemoveBot {
        bot_id: bento.bot_id.clone(),
    }));
    phone.send(&gone).await;
    let stop = Question::Stop(bento.bot_id.clone());
    tower.until_asked(&stop, 1).await;
    let holds = client.ask(remove(&work)).await;
    assert_eq!(holds, rejected(Why::SpaceNotEmpty));
    tower.settles(true);
    tower.go();
    tower.come();
    assert_eq!(phone.reply_to(&gone.command_id).await, ACCEPTED);

    let state = client.state().await;
    let left = client.frames.iter().find_map(|frame| match frame {
        ServiceFrame::Event(EventEnvelope {
            seq,
            event: Event::BotRemoved(e),
            ..
        }) => Some((seq.0, e.bot.clone())),
        _ => None,
    });
    let (seq, bot) = left.expect("the event");
    assert_eq!((&bot.bot_id, &bot.space_id), (&bento.bot_id, &work));
    assert_eq!(state.removed_bots, Some(list(vec![bot.clone()])));
    let there: Vec<_> = state.bots.iter().map(|b| &b.bot_id).collect();
    assert_eq!(there, [&pipa.bot_id]);

    // The space goes, and what is left of the bot is read in the first one.
    assert_eq!(client.ask(remove(&work)).await, ACCEPTED);
    let in_the_first = RemovedBot {
        space_id: casa,
        ..bot.clone()
    };
    let removed = Some(list(vec![in_the_first]));
    assert_eq!(client.state().await.removed_bots, removed);
    drop((client, phone));
    world.stop().await;
    let sql = rusqlite::Connection::open(world.path()).expect("the store");
    let wrote = "SELECT removed_seq, removed_at FROM bots WHERE removed_at IS NOT NULL";
    let wrote: (u64, String) = sql
        .query_row(wrote, [], |r| Ok((r.get::<_, i64>(0)? as u64, r.get(1)?)))
        .expect("one row");
    assert_eq!(wrote, (seq, bot.removed_at.0));
    drop(sql);
    world.start().await;
    let mut client = world.client("web").await;
    assert_eq!(client.state().await.removed_bots, removed);
    let page = client.page(&channel.0, None).await;
    assert_eq!(page.messages[0].text.as_str(), "oi");
}

/// The ones removed first are left out, and the state says that there are others. All leave within one second:
/// the service writes no zero at the end of a fraction, so their times as text are in another order.
#[tokio::test]
async fn the_state_has_the_thirty_bots_removed_last_in_the_order_they_left() {
    for (count, others) in [(30, false), (32, true)] {
        let mut world = world(&Tower::default()).await;
        let mut client = world.client("web").await;
        let state = client.state().await;
        assert_eq!(state.had_bots, Some(false));
        assert_eq!(state.older_removed_bots, Some(false));
        let casa = first(&mut client).await;
        drop(client);
        world.stop().await;
        let sql = rusqlite::Connection::open(world.path()).expect("the store");
        let look = serde_json::to_string(&a_bot("b", "b", BotActivity::Idle).look).expect("json");
        // The one made last is removed first.
        for n in (0..count).rev() {
            let (bot, channel) = (format!("bot_{n}"), format!("ch_{n}"));
            let fraction = format!(".{:03}", n * 10);
            let fraction = fraction.trim_end_matches('0').trim_end_matches('.');
            let at = format!("2026-12-23T10:00:05{fraction}Z");
            sql.execute(
                "INSERT INTO bots
                   (bot_id, name, role, look, pinned, activity, space_id, removed_seq, removed_at)
                 VALUES (?1, ?1, 'Lab', ?2, FALSE, '\"idle\"', ?3, ?4, ?5)",
                rusqlite::params![bot, look, casa.0, 100 + n, at],
            )
            .expect("a removed bot");
            sql.execute(
                "INSERT INTO channels (channel_id, space_id) VALUES (?1, ?2)",
                [&channel, &casa.0],
            )
            .expect("its conversation");
            sql.execute(
                "INSERT INTO channel_bots (channel_id, ord, bot_id) VALUES (?1, 0, ?2)",
                [&channel, &bot],
            )
            .expect("is in it");
        }
        drop(sql);
        world.start().await;
        let state = world.client("web").await.state().await;
        let removed = state.removed_bots.expect("a list");
        let removed: Vec<_> = removed.iter().map(|b| b.bot_id.0.clone()).collect();
        let last: Vec<_> = (count - 30..count).map(|n| format!("bot_{n}")).collect();
        assert_eq!(removed, last);
        assert_eq!(state.older_removed_bots, Some(others));
        assert!(state.bots.is_empty() && state.channels.is_empty());
        assert_eq!(state.had_bots, Some(true));
    }
}

#[tokio::test]
async fn a_removed_bot_keeps_what_it_is_and_is_none_for_a_command() {
    let mut world = world(&Tower::default()).await;
    let mut client = world.client("web").await;
    let casa = first(&mut client).await;
    let Command::MakeBot(mut asked) = a_bot_in(&casa, "Pipa") else {
        unreachable!()
    };
    // A folder that was there leaves a notice.
    asked.folder = FolderChoice::Use(UseFolder {
        path: FolderPath("Projetos/cartazes".into()),
    });
    let answer = client.ask(Command::MakeBot(asked)).await;
    assert!(matches!(answer, Reply::BotMade(_)), "{answer:?}");
    let was = client.state().await.bots[0].clone();
    assert!(was.job.is_some() && was.folder_notice.is_some());
    drop(client);
    world.stop().await;
    let at = timestamp(&world);
    rusqlite::Connection::open(world.path())
        .and_then(|sql| {
            let leaves = "UPDATE bots SET removed_seq = 1, removed_at = ?1";
            sql.execute(leaves, [&at.0])
        })
        .expect("removed");
    world.start().await;
    let mut client = world.client("web").await;
    let state = client.state().await;
    assert!(state.bots.is_empty());
    let [removed] = state.removed_bots.as_deref().expect("a list") else {
        panic!("not one: {:?}", state.removed_bots);
    };
    assert_eq!(removed.bot_id, was.bot_id);
    assert_eq!((&removed.name, &removed.job), (&was.name, &was.job));
    assert_eq!(removed.look, was.look);
    assert_eq!(removed.folder_notice, was.folder_notice);
    let renames = Command::RenameBot(RenameBot {
        bot_id: was.bot_id,
        name: text("Nina"),
    });
    assert_eq!(client.ask(renames).await, rejected(Why::NotFound));
}

#[tokio::test]
async fn a_bot_is_not_made_in_a_space_that_is_not_there() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let work = made(client.ask(make("Trabalho")).await);
    assert_eq!(client.ask(remove(&work)).await, ACCEPTED);
    let answer = client.ask(a_bot_in(&work, "Pipa")).await;
    assert_eq!(answer, rejected(Why::NotFound));
    assert_eq!(tower.asked(), [Question::List]);
}

/// A bot on its way is not in the space yet, so the space goes. The bot then has nowhere to be, and the
/// computer undoes its half.
#[tokio::test]
async fn a_bot_whose_space_is_removed_on_its_way_is_not_made() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let mut phone = world.client("phone").await;
    let work = made(client.ask(make("Trabalho")).await);
    tower.makes(Makes::Late);
    let asked = envelope(a_bot_in(&work, "Pipa"));
    client.send(&asked).await;
    let bot = tower.until_made(1).await;
    assert_eq!(phone.ask(remove(&work)).await, ACCEPTED);
    tower.makes(Makes::Says);
    let not_found = rejected(Why::NotFound);
    assert_eq!(client.reply_to(&asked.command_id).await, not_found);
    assert_eq!(client.ask_with(&asked).await, not_found);
    tower.until_asked(&Question::TakeBack(bot), 1).await;
    tower.until(|_| tower.bots().is_empty()).await;
    assert!(!tower.has_folder("FoldBots/Pipa"));
    let state = client.state().await;
    assert!(state.bots.is_empty() && state.channels.is_empty());
    // Its name is free, in a space that is there.
    let casa = first(&mut client).await;
    makes_bot(&mut client, &casa, "Pipa").await;
}

/// The next run asks for the bot again, or nobody would hear what became of it. A computer that says nothing
/// in its time is told of as one, whatever became of the space.
#[tokio::test]
async fn a_restart_ends_the_making_of_a_bot_whose_space_is_gone() {
    for (near, hears) in [(true, Why::NotFound), (false, Why::ComputerUnreachable)] {
        let tower = Tower::default();
        let mut world = world(&tower).await;
        let mut client = world.client("web").await;
        let work = made(client.ask(make("Trabalho")).await);
        tower.makes(Makes::Mute);
        let asked = envelope(a_bot_in(&work, "Pipa"));
        client.send(&asked).await;
        let bot = tower.until_made(1).await;
        assert_eq!(client.ask(remove(&work)).await, ACCEPTED);
        drop(client);
        world.stop().await;
        assert_eq!(world.count("SELECT count(*) FROM wishes WHERE NOT off"), 1);
        tower.makes(Makes::Says);
        if !near {
            tower.go();
            world.timing.computer = Duration::from_millis(200);
        }
        world.start().await;
        let mut client = world.client("web").await;
        let answer = client.ask_with(&asked).await;
        assert_eq!(answer, rejected(hears.clone()));
        tower.come();
        tower.until_asked(&Question::TakeBack(bot), 1).await;
        tower.until(|_| tower.bots().is_empty()).await;
        assert_eq!(client.ask_with(&asked).await, rejected(hears));
        assert!(client.state().await.bots.is_empty());
    }
}

/// Which space is on the screen is the device's own, and the service does not know it: it keeps no event from
/// a device for the space that it is of.
#[tokio::test]
async fn two_devices_in_two_spaces_hear_of_both() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let casa = first(&mut web).await;
    let work = made(web.ask(make("Trabalho")).await);
    let from = (web.state().await.position, phone.state().await.position);
    assert_eq!(from.0, from.1);
    let (at_web, at_phone) = (web.frames.len(), phone.frames.len());
    let pipa = makes_bot(&mut web, &casa, "Pipa").await;
    let bento = makes_bot(&mut phone, &work, "Bento").await;
    assert_eq!(phone.ask(post(&bento.channel_id.0, "oi")).await, ACCEPTED);
    let (seen, same) = (web.state().await, phone.state().await);
    assert_eq!((&seen.bots, &seen.channels), (&same.bots, &same.channels));
    let events = |frames: &[ServiceFrame]| -> Vec<EventEnvelope> {
        let event = |frame: &ServiceFrame| match frame {
            ServiceFrame::Event(e) => Some(e.clone()),
            ServiceFrame::Reply(_) => None,
        };
        frames.iter().filter_map(event).collect()
    };
    let heard = events(&web.frames[at_web..]);
    assert_eq!(heard, events(&phone.frames[at_phone..]));
    // One history for all of them, with no hole.
    let seqs: Vec<_> = heard.iter().map(|e| e.seq.0).collect();
    let after = from.0.0 + 1;
    let all: Vec<_> = (after..after + seqs.len() as u64).collect();
    assert_eq!(seqs, all);
    // Each event of a bot or a channel says its space.
    let of = |bot: &BotMade| -> Vec<Option<SpaceId>> {
        let space = |e: &EventEnvelope| match &e.event {
            Event::BotChanged(e) if e.bot.bot_id == bot.bot_id => Some(e.bot.space_id.clone()),
            Event::ChannelChanged(e) if e.channel.channel_id == bot.channel_id => {
                Some(e.channel.space_id.clone())
            }
            _ => None,
        };
        heard.iter().filter_map(space).collect()
    };
    assert_eq!(of(&pipa), [Some(casa.clone()), Some(casa)]);
    assert_eq!(of(&bento), [Some(work.clone()), Some(work)]);
}

/// The bots of the file are in the space that is the first when they come, whatever its name, and stay there.
/// The first is the oldest, also when its name comes last.
#[tokio::test]
async fn the_bots_of_the_file_are_in_the_first_space_whatever_its_name() {
    let of_file = |ids: &[&str]| {
        let look = a_bot("b", "b", BotActivity::Idle).look;
        let bot =
            |id: &&str| serde_json::json!({ "id": id, "name": id, "role": "Lab", "look": look });
        let bots: Vec<_> = ids.iter().map(bot).collect();
        Some(serde_json::from_value(bots.into()).expect("bots"))
    };
    let tower = Tower::default();
    let mut world = World::empty();
    world.timing = timing();
    world.tower = Some(tower.clone());
    world.bots = of_file(&["lia"]);
    world.start().await;
    let mut client = world.client("web").await;
    let casa = first(&mut client).await;
    let work = made(client.ask(make("Trabalho")).await);
    let pipa = makes_bot(&mut client, &work, "Pipa").await.bot_id;
    assert_eq!(client.ask(rename(&casa, "Vila")).await, ACCEPTED);
    // One of the file holds its space as any other does, also once it left the file.
    assert_eq!(
        client.ask(remove(&casa)).await,
        rejected(Why::SpaceNotEmpty)
    );
    let of = |state: &StateRead, id: &str| {
        let bot = state.bots.iter().find(|b| b.bot_id.0 == id);
        bot.expect("there").space_id.clone().expect("a space")
    };
    drop(client);
    world.stop().await;
    // Another comes, and one takes the bot of the app over, which stays where the owner made it.
    world.bots = of_file(&["max", &pipa.0]);
    world.start().await;
    let mut client = world.client("web").await;
    let state = client.state().await;
    assert_eq!(
        (of(&state, "lia"), of(&state, "max")),
        (casa.clone(), casa.clone())
    );
    assert_eq!(of(&state, &pipa.0), work);
    let spaces: Vec<_> = state.channels.iter().map(|c| c.space_id.clone()).collect();
    assert_eq!(spaces, [Some(casa.clone()), Some(work), Some(casa)]);
}

// ---------- killed at each step ----------

/// The three commands, and what is on the disk once each was applied.
#[derive(Clone, Copy, Debug)]
enum Does {
    Make,
    Rename,
    Remove,
}

async fn killed_at(does: Does, step: Step) {
    let at = format!("{does:?} at {step:?}");
    let world = world(&Tower::default()).await;
    let mut client = world.client("web").await;
    let shop = made(client.ask(make("Loja")).await);
    let (command, before, after): (_, &[&str], &[&str]) = match does {
        Does::Make => (
            make("Trabalho"),
            &["Casa", "Loja"],
            &["Casa", "Loja", "Trabalho"],
        ),
        Does::Rename => (
            rename(&shop, "Feira"),
            &["Casa", "Loja"],
            &["Casa", "Feira"],
        ),
        Does::Remove => (remove(&shop), &["Casa", "Loja"], &["Casa"]),
    };
    let sent = envelope(command);
    world.gate.freeze_at(step);
    client.send(&sent).await;
    soon(async {
        while !world.gate.holds() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
    let mut next = world.as_killed();
    next.start().await;
    let mut again = next.client("web").await;
    let applied = matches!(step, Step::Committed | Step::Told);
    let state = again.state().await;
    let found = state.spaces.expect("spaces");
    assert_eq!(names(&found), if applied { after } else { before }, "{at}");
    // Sent again, it is so, once. What was applied is told to nobody twice.
    let answer = again.ask_with(&sent).await;
    match does {
        Does::Make => assert_eq!(made(answer.clone()), spaces(&mut again).await[2].space_id),
        _ => assert_eq!(answer, if applied { ALREADY } else { ACCEPTED }, "{at}"),
    }
    assert_eq!(told(&again.frames).len(), usize::from(!applied), "{at}");
    assert_eq!(names(&spaces(&mut again).await), after, "{at}");
    let position = again.state().await.position;
    let once_more = again.ask_with(&sent).await;
    match does {
        Does::Make => assert_eq!(once_more, answer, "{at}"),
        _ => assert_eq!(once_more, ALREADY, "{at}"),
    }
    assert_eq!(again.state().await.position, position, "{at}");
    drop(again);
    next.stop().await;
    let hole =
        "SELECT (SELECT seq FROM space) - count(*) + (SELECT min(seq) - 1 FROM events) FROM events";
    assert_eq!(next.count(hole), 0, "{at}");
    world.gate.thaw();
}

#[tokio::test]
async fn a_kill_at_any_step_of_a_command_leaves_whole_spaces() {
    for does in [Does::Make, Does::Rename, Does::Remove] {
        for step in [Step::Begun, Step::Applied, Step::Committed, Step::Told] {
            killed_at(does, step).await;
        }
    }
}

// ---------- beside an older client ----------

/// The kinds of event the recorded frames of version 4 have.
fn kinds_of_version_four() -> std::collections::BTreeSet<String> {
    let golden = concat!(env!("CARGO_MANIFEST_DIR"), "/../client-contract/golden/v4");
    std::fs::read_dir(golden)
        .expect("the fixtures")
        .filter_map(|file| {
            let text = std::fs::read_to_string(file.expect("a fixture").path()).ok()?;
            let frame: serde_json::Value = serde_json::from_str(&text).ok()?;
            Some(frame["event"]["type"].as_str()?.to_owned())
        })
        .collect()
}

/// Everything the owner does with spaces from a new client, seen by one of each older version that is
/// served. Each hears every event under the same `seq`. What it has no kind for it keeps as unknown, up to
/// 40,000 characters.
#[tokio::test]
async fn an_older_client_sees_every_bot_under_the_name_of_the_first_space() {
    let tower = Tower::default();
    let world = world(&tower).await;
    let mut new = world.client("new").await;
    let casa = first(&mut new).await;
    let mut older = vec![];
    for (name, contract_version) in [("a", 2), ("b", 3), ("c", 4)] {
        let mut old = world.stranger(name).await;
        let welcome = old.ask(Command::Hello(Hello { contract_version })).await;
        assert!(matches!(welcome, Reply::Welcome(_)), "{welcome:?}");
        assert_eq!(old.state().await.space.name.as_str(), "Casa");
        older.push(old);
    }
    let from = new.frames.len();
    let work = made(new.ask(make(&"ç".repeat(bounds::SPACE_NAME_MAX))).await);
    let pipa = makes_bot(&mut new, &work, "Pipa").await;
    makes_bot(&mut new, &casa, "Bento").await;
    let shop = made(new.ask(make("Loja")).await);
    assert_eq!(new.ask(rename(&casa, "Lar")).await, ACCEPTED);
    assert_eq!(new.ask(remove(&shop)).await, ACCEPTED);
    let heard = |frames: &[ServiceFrame]| -> Vec<EventEnvelope> {
        let event = |frame: &ServiceFrame| match frame {
            ServiceFrame::Event(e) if !matches!(e.event, Event::DevicesChanged(_)) => {
                Some(e.clone())
            }
            _ => None,
        };
        frames.iter().filter_map(event).collect()
    };
    let known = kinds_of_version_four();
    new.state().await;
    let all = heard(&new.frames[from..]);
    for old in &mut older {
        let state = old.state().await;
        assert_eq!(heard(&old.frames), all);
        // Its one space has the first one's name of now, and every bot and channel is in it.
        assert_eq!(state.space.name.as_str(), "Lar");
        let bots: Vec<_> = state.bots.iter().map(|b| b.name.as_str()).collect();
        assert_eq!((bots, state.channels.len()), (vec!["Pipa", "Bento"], 2));
        let mut unknown = std::collections::BTreeSet::new();
        for event in heard(&old.frames) {
            let event = serde_json::to_value(&event.event).expect("json");
            let kind = event["type"].as_str().expect("a kind").to_owned();
            if !known.contains(&kind) {
                assert!(event.to_string().chars().count() < 40_000);
                unknown.insert(kind);
            }
        }
        assert_eq!(
            unknown,
            ["channelChanged", "spacesChanged"]
                .map(str::to_owned)
                .into()
        );
    }
    // Each talks to a bot of a space it knows nothing of.
    for old in &mut older {
        assert_eq!(old.ask(post(&pipa.channel_id.0, "oi")).await, ACCEPTED);
    }
    let taken = world.hand.wait(3).await;
    assert!(taken.iter().all(|delivery| delivery.bot == pipa.bot_id));
    let kept = |bot: &support::computer::Resident| bot.state == State::Kept;
    tower.until(|_| tower.bots().iter().all(kept)).await;
}
