//! The bots of the configuration: added, changed and gone from the file across restarts, and a
//! service killed while it applies the list.

use crate::support;

use central::engine::{Body, Refused, Report};
use central::{Bots, Options, ServeError, StoreError, serve};
use client_contract::bounds::{BOTS_MAX, CHANNELS_MAX};
use client_contract::*;
use rustix::process::Signal;
use serde_json::{Value, json};
use std::process::Stdio;
use support::client::*;
use support::process::{Install, Process};
use support::*;
use tokio::io::AsyncReadExt;

const NEVER: &str = "18446744073709551615";

fn line(id: &str, name: &str) -> Value {
    json!({
        "id": id,
        "name": name,
        "job": "Code",
        "role": "Helps with my test project",
        "look": { "shape": "cat", "color": "mint", "eyes": "round", "mouth": "smile",
                  "cheek": "freckles", "temperament": "curious" },
    })
}

fn bots(lines: Value) -> Bots {
    serde_json::from_value(lines).expect("a good list")
}

fn id(name: &str) -> BotId {
    BotId(name.into())
}

/// A service over an empty space whose file declares `lines`.
async fn declaring(lines: Value) -> World {
    let mut world = World::empty();
    world.bots = Some(bots(lines));
    world.start().await;
    world
}

async fn restart(world: &mut World, lines: Value) {
    world.stop().await;
    world.bots = Some(bots(lines));
    world.start().await;
}

fn names(state: &StateRead) -> Vec<(&str, &str)> {
    let name = |b| -> (&str, &str) {
        let b: &Bot = b;
        (&b.bot_id.0, &b.name)
    };
    state.bots.iter().map(name).collect()
}

async fn texts(client: &mut Client, channel: &ChannelId) -> Vec<String> {
    let page = client.page(&channel.0, None).await;
    page.messages.iter().map(|m| m.text.to_string()).collect()
}

#[tokio::test]
async fn a_bot_of_the_file_is_there_idle_with_one_empty_channel() {
    let world = declaring(json!([line("lia", "Lia")])).await;
    let state = world.client("web").await.state().await;
    let [lia] = &state.bots[..] else {
        panic!("not one bot: {state:?}");
    };
    let expected = Bot {
        bot_id: id("lia"),
        name: text("Lia"),
        role: text("Helps with my test project"),
        job: Some(text("Code")),
        look: Look {
            shape: Shape::Cat,
            color: BotColor::Mint,
            eyes: Eyes::Round,
            mouth: Mouth::Smile,
            cheek: Cheek::Freckles,
            temperament: Temperament::Curious,
        },
        pinned: false,
        activity: BotActivity::Idle,
        space_id: Some(state.spaces.as_ref().expect("spaces")[0].space_id.clone()),
        paused: Some(false),
        made_in_file: Some(true),
        trouble: None,
        folder_notice: None,
    };
    assert_eq!(*lia, expected);
    let [channel] = &state.channels[..] else {
        panic!("not one channel: {state:?}");
    };
    assert_eq!(channel.bot_ids[..], [id("lia")]);
    assert_eq!((channel.name.as_ref(), channel.unread), (None, 0));
    assert_eq!(channel.last_message, None);
    // The engine finds the same channel, before anyone wrote in it.
    let reports = world.reports();
    let served = reports.bots();
    assert_eq!(served, [(id("lia"), vec![channel.channel_id.clone()])]);
}

#[tokio::test]
async fn a_bot_is_added_changed_and_gone_across_restarts_and_keeps_its_history() {
    let mut world = declaring(json!([line("lia", "Lia")])).await;
    let mut client = world.client("web").await;
    let first = client.state().await;
    let channel = first.channels[0].channel_id.clone();
    assert_eq!(client.ask(post(&channel.0, "hello")).await, ACCEPTED);
    let taken = world.hand.wait(1).await;
    assert_eq!(taken[0].bot, id("lia"));
    let wrote = Report::Wrote {
        channel: channel.clone(),
        message: key("a"),
        offset: 0,
        text: "Hi, I am Lia".into(),
    };
    let finished = Report::Finished { message: key("a") };
    for report in [wrote, finished] {
        let taken = world.reports().report(&id("lia"), report).await;
        assert_eq!(taken, Ok(()));
    }

    // The same file again changes nothing, not even the history's position.
    let position = client.state().await.position;
    restart(&mut world, json!([line("lia", "Lia")])).await;
    let mut client = world.client("web").await;
    assert_eq!(client.state().await.position, position);

    // Another name, role, job and look, and a second bot before it in the file.
    let mut changed = line("lia", "Lia Maria");
    changed["role"] = json!("Reviews");
    changed.as_object_mut().expect("json").remove("job");
    changed["look"]["shape"] = json!("kite");
    restart(&mut world, json!([line("max", "Max"), changed])).await;
    let mut client = world.client("web").await;
    let state = client.state().await;
    assert_eq!(names(&state), [("lia", "Lia Maria"), ("max", "Max")]);
    let lia = &state.bots[0];
    assert_eq!((lia.role.as_str(), &lia.job), ("Reviews", &None));
    assert_eq!(lia.look.shape, Shape::Kite);
    assert_eq!(state.channels.len(), 2);
    assert_eq!(state.channels[0].channel_id, channel);
    assert_eq!(
        texts(&mut client, &channel).await,
        ["hello", "Hi, I am Lia"]
    );

    // Lia leaves the file: she stays, paused, with her history, and what is said to her waits.
    restart(&mut world, json!([line("max", "Max")])).await;
    let mut client = world.client("web").await;
    let state = client.state().await;
    assert_eq!(names(&state), [("lia", "Lia Maria"), ("max", "Max")]);
    let activities: Vec<_> = state.bots.iter().map(|b| b.activity.clone()).collect();
    assert_eq!(activities, [BotActivity::Paused, BotActivity::Idle]);
    let max = state.channels[1].channel_id.clone();
    for (channel, said) in [(&channel, "are you there?"), (&max, "hello Max")] {
        assert_eq!(client.ask(post(&channel.0, said)).await, ACCEPTED);
    }
    let taken = world.hand.wait(2).await;
    assert_eq!(taken[1].bot, id("max"), "a bot that left got a message");
    let idle = Report::Activity(BotActivity::Idle);
    let refused = world.reports().report(&id("lia"), idle).await;
    assert_eq!(refused, Err(Refused::Unknown));
    let asked = world.reports().message(&id("lia"), &key("a")).await;
    assert_eq!(asked, Err(Refused::Unknown));
    let reports = world.reports();
    assert!(reports.bots().iter().all(|(bot, _)| *bot == id("max")));

    // She is back, in the same channel, and gets what waited.
    restart(&mut world, json!([line("lia", "Lia"), line("max", "Max")])).await;
    let taken = world.hand.wait(3).await;
    let Body::Message {
        channel: to, text, ..
    } = &taken[2].body
    else {
        panic!("not a message: {taken:?}");
    };
    assert_eq!((&taken[2].bot, to), (&id("lia"), &channel));
    assert_eq!(text, "are you there?");
    let mut client = world.client("web").await;
    let state = client.state().await;
    assert_eq!(state.channels.len(), 2);
    // What she does is the engine's to say, and it said nothing yet.
    assert_eq!(state.bots[0].activity, BotActivity::Paused);
    let held = texts(&mut client, &channel).await;
    assert_eq!(held, ["hello", "Hi, I am Lia", "are you there?"]);
}

#[tokio::test]
async fn an_id_that_differs_from_a_held_one_only_in_its_capitals_changes_nothing() {
    let mut world = declaring(json!([line("lia", "Lia")])).await;
    let mut client = world.client("web").await;
    let channel = client.state().await.channels[0].channel_id.clone();
    assert_eq!(client.ask(post(&channel.0, "hello")).await, ACCEPTED);
    world.stop().await;

    let twin = json!([line("max", "Max"), line("LIA", "Changed")]);
    // The same once she left the file: she is still in the space.
    for file in [json!([line("lia", "Lia")]), json!([])] {
        world.bots = Some(bots(file));
        world.start().await;
        world.stop().await;
        let mut options = Options::new(([127, 0, 0, 1], 0).into());
        options.bots = Some(bots(twin.clone()));
        let refused = serve(world.store(), options, |_| Hand::default()).await;
        let why = refused.err().expect("a twin was made").to_string();
        assert!(why.contains("bot 2 of `bots`"), "{why}");
        assert!(!why.to_lowercase().contains("lia"), "{why}");
    }

    world.start().await;
    let mut client = world.client("web").await;
    let state = client.state().await;
    assert_eq!(names(&state), [("lia", "Lia")]);
    assert_eq!(state.channels.len(), 1);
    assert_eq!(texts(&mut client, &channel).await, ["hello"]);
}

#[tokio::test]
async fn the_engine_finds_every_channel_of_a_bot() {
    let mut seed = seed();
    seed.channels.push(central::SeedChannel {
        channel_id: ch("ch_both"),
        name: Some(text("Release")),
        bots: vec![lola(), bento()],
        history: vec![],
        read_up_to: None,
    });
    let world = World::with(seed, Default::default(), Default::default()).await;
    let reports = world.reports();
    let expected = [
        (bento(), vec![ch("ch_bento"), ch("ch_both")]),
        (lola(), vec![ch("ch_lola"), ch("ch_both")]),
    ];
    assert_eq!(reports.bots(), expected);
}

#[tokio::test]
async fn a_bot_that_leaves_the_file_while_it_writes_leaves_a_message_that_ended() {
    let mut world = declaring(json!([line("lia", "Lia"), line("max", "Max")])).await;
    let mut client = world.client("web").await;
    let channel = client.state().await.channels[0].channel_id.clone();
    let writing = Report::Activity(BotActivity::Writing);
    let wrote = Report::Wrote {
        channel: channel.clone(),
        message: key("a"),
        offset: 0,
        text: "half a".into(),
    };
    for report in [writing, wrote] {
        let taken = world.reports().report(&id("lia"), report).await;
        assert_eq!(taken, Ok(()));
    }
    restart(&mut world, json!([line("max", "Max")])).await;
    let mut client = world.client("web").await;
    let page = client.page(&channel.0, None).await;
    let [message] = &page.messages[..] else {
        panic!("not one message: {page:?}");
    };
    assert_eq!(message.text.as_str(), "half a");
    assert_eq!(message.state, MessageState::Failed);
    assert_eq!(message.failure, Some(FailureReason::ServiceRestarted));
    let state = client.state().await;
    assert_eq!(state.bots[0].activity, BotActivity::Paused);
}

#[tokio::test]
async fn a_name_given_in_the_app_lasts_until_the_file_is_read_again() {
    let mut world = declaring(json!([line("lia", "Lia")])).await;
    let mut client = world.client("web").await;
    let rename = Command::RenameBot(RenameBot {
        bot_id: id("lia"),
        name: text("Benny"),
    });
    assert_eq!(client.ask(rename).await, ACCEPTED);
    assert_eq!(names(&client.state().await), [("lia", "Benny")]);
    restart(&mut world, json!([line("lia", "Lia")])).await;
    let state = world.client("web").await.state().await;
    assert_eq!(names(&state), [("lia", "Lia")]);
}

#[tokio::test]
async fn bots_that_do_not_fit_beside_those_that_left_change_nothing() {
    let many = |prefix: &str, count: usize| -> Value {
        let one = |n| line(&format!("{prefix}{n}"), prefix);
        (0..count).map(one).collect()
    };
    let mut world = declaring(many("a", BOTS_MAX)).await;
    world.stop().await;
    let mut lines = many("a", BOTS_MAX - 1);
    lines[0]["name"] = json!("Changed");
    lines.as_array_mut().expect("json").push(line("b", "B"));
    let mut options = Options::new(([127, 0, 0, 1], 0).into());
    options.bots = Some(bots(lines));
    let refused = serve(world.store(), options, |_| Hand::default()).await;
    let Err(ServeError::Store(why @ StoreError::TooMany { .. })) = refused else {
        panic!("51 bots were taken");
    };
    assert!(why.to_string().contains("51 bots"), "{why}");
    let way_out = "take the new ones out of the file";
    assert!(why.to_string().contains(way_out), "{why}");
    assert_eq!(
        world.count("SELECT count(*) FROM bots WHERE name = 'a'"),
        50
    );
    assert_eq!(world.count("SELECT count(*) FROM channels"), 50);
    // The space serves on with the list it had.
    world.start().await;
    assert_eq!(world.client("web").await.state().await.bots.len(), BOTS_MAX);

    // As many channels as a space holds, and few bots.
    let mut seed = seed();
    seed.channels = (0..CHANNELS_MAX)
        .map(|n| central::SeedChannel {
            channel_id: ch(&format!("ch_{n}")),
            name: None,
            bots: vec![bento()],
            history: vec![],
            read_up_to: None,
        })
        .collect();
    let mut world = World::with(seed, Default::default(), Default::default()).await;
    world.stop().await;
    let mut options = Options::new(([127, 0, 0, 1], 0).into());
    options.bots = Some(bots(json!([line("lia", "Lia")])));
    let refused = serve(world.store(), options, |_| Hand::default()).await;
    let why = refused.err().expect("101 channels were taken").to_string();
    assert!(why.contains("101 channels"), "{why}");
}

fn write(install: &Install, lines: &Value) {
    let config = json!({
        "store": install.store(),
        "listen": "127.0.0.1:0",
        "space": "Casa",
        "machine": "torre",
        "bots": lines,
        "engine": { "session": "/keys/engine" },
    });
    install.write_config(&config.to_string(), 0o600);
}

#[tokio::test]
async fn the_program_shows_the_bots_of_its_file_and_keeps_what_is_said_to_them() {
    let install = Install::new();
    write(&install, &json!([line("lia", "Lia")]));
    let mut service = install.start(&[]).await;
    let web = install.let_in(&service, "web").await;
    let mut client = web.client(service.addr()).await;
    let state = client.state().await;
    assert_eq!(names(&state), [("lia", "Lia")]);
    assert_eq!(state.bots[0].activity, BotActivity::Idle);
    let channel = state.channels[0].channel_id.clone();
    assert_eq!(client.ask(post(&channel.0, "hello")).await, ACCEPTED);
    service.signal(Signal::TERM);
    assert!(soon(service.child.wait()).await.expect("ended").success());
    let waiting = count(&install.store(), "SELECT count(*) FROM deliveries");
    assert_eq!(waiting, 1);

    // A file that says nothing of bots may be a mistake, and changes nothing.
    let with = std::fs::read_to_string(install.config()).expect("the file");
    let mut without: Value = serde_json::from_str(&with).expect("json");
    without.as_object_mut().expect("json").remove("bots");
    install.write_config(&without.to_string(), 0o600);
    let (ok, said) = install.refused(&[]).await;
    for way_out in ["put the list back", "write `\"bots\": []`", "`--lab`"] {
        assert!(!ok && said.contains(way_out), "{said}");
    }
    let paused = r#"SELECT count(*) FROM bots WHERE activity = '"paused"'"#;
    assert_eq!(count(&install.store(), paused), 0);

    // A list with every bot in it says nothing, and one that lets some go says how many.
    install.write_config(&with, 0o600);
    assert_eq!(said_in_a_run(&install).await, "");
    write(&install, &json!([]));
    // At each start, and not only at the one that let them go.
    for _ in 0..2 {
        let said = said_in_a_run(&install).await;
        assert_eq!(said.lines().count(), 1, "{said}");
        assert!(said.contains("does not name: 1."), "{said}");
        assert!(!said.to_lowercase().contains("lia"), "{said}");
    }

    let service = install.start(&[]).await;
    let mut client = web.client(service.addr()).await;
    let state = client.state().await;
    assert_eq!(names(&state), [("lia", "Lia")]);
    assert_eq!(state.bots[0].activity, BotActivity::Paused);
    assert_eq!(texts(&mut client, &channel).await, ["hello"]);
}

/// Everything the program says on the standard error, from its start to a stop by signal.
async fn said_in_a_run(install: &Install) -> String {
    // Without a home folder it would say that no command finds it.
    let home = tempfile::tempdir().expect("a home");
    let mut command = install.command(&[]);
    command.env("HOME", home.path()).stderr(Stdio::piped());
    let mut service = Process::listening(command).await;
    service.signal(Signal::TERM);
    let mut said = String::new();
    let mut stderr = service.child.stderr.take().expect("piped");
    soon(stderr.read_to_string(&mut said)).await.expect("read");
    assert!(soon(service.child.wait()).await.expect("ended").success());
    said
}

#[tokio::test]
async fn a_store_of_the_lab_is_not_paused_by_a_start_without_the_lab() {
    let install = Install::new();
    let lab = ["--lab", "--lab-kill-at", NEVER];
    let mut service = install.start(&lab).await;
    service.signal(Signal::TERM);
    assert!(soon(service.child.wait()).await.expect("ended").success());
    let (ok, said) = install.refused(&[]).await;
    assert!(!ok && said.contains("`--lab`"), "{said}");
    let idle = r#"SELECT count(*) FROM bots WHERE activity = '"idle"'"#;
    assert_eq!(count(&install.store(), idle), 3);

    // A list lets the lab's bots go. With the lab and no list, every bot the store has is served.
    write(&install, &json!([line("lia", "Lia")]));
    let mut service = install.start(&lab).await;
    service.signal(Signal::TERM);
    assert!(soon(service.child.wait()).await.expect("ended").success());
    assert_eq!(count(&install.store(), idle), 1);
    let none = Install::new();
    let without = std::fs::read_to_string(none.config()).expect("the file");
    let mut without: Value = serde_json::from_str(&without).expect("json");
    without["store"] = json!(install.store());
    install.write_config(&without.to_string(), 0o600);
    let service = install.start(&lab).await;
    let web = install.let_in(&service, "web").await;
    let mut client = web.client(service.addr()).await;
    let state = client.state().await;
    assert_eq!(state.bots.len(), 4);
    let idle = |b: &Bot| b.activity == BotActivity::Idle;
    assert!(state.bots.iter().all(idle), "{:?}", state.bots);
}

/// Starts a program over the old list, says something, and starts it again over a new one that adds
/// a bot, changes one, and lets one go, to be killed at `step`. Returns how many of the three
/// changes were on the disk then. The next start always has all of them.
async fn killed_at(step: usize) -> i64 {
    let install = Install::new();
    write(&install, &json!([line("lia", "Lia"), line("max", "Max")]));
    let mut service = install.start(&["--lab", "--lab-kill-at", NEVER]).await;
    let web = install.let_in(&service, "web").await;
    let mut client = web.client(service.addr()).await;
    let state = client.state().await;
    let theirs = [("lia", "Lia"), ("max", "Max")];
    assert_eq!(names(&state), theirs, "the lab brought bots of its own");
    let channel = state.channels[0].channel_id.clone();
    client.ask(post(&channel.0, "hello")).await;
    let ended = client.event(|e| matches!(e, Event::MessageFinished(_)).then_some(()));
    ended.await;
    service.signal(Signal::TERM);
    assert!(soon(service.child.wait()).await.expect("ended").success());

    let new = json!([line("lia", "Lia Maria"), line("ana", "Ana")]);
    write(&install, &new);
    let mut service = install
        .start(&["--lab", "--lab-kill-at", &step.to_string()])
        .await;
    assert_eq!(service.addr, None, "step {step}: it was not killed");
    soon(service.child.wait()).await.expect("ended");
    let changed = count(
        &install.store(),
        r#"SELECT count(*) FROM bots JOIN channel_bots USING (bot_id)
           WHERE name IN ('Lia Maria', 'Ana') OR (name = 'Max' AND activity = '"paused"')"#,
    );

    let service = install.start(&["--lab", "--lab-kill-at", NEVER]).await;
    let mut client = web.client(service.addr()).await;
    let state = client.state().await;
    let expected = [("lia", "Lia Maria"), ("max", "Max"), ("ana", "Ana")];
    assert_eq!(names(&state), expected, "step {step}");
    assert_eq!(state.bots[1].activity, BotActivity::Paused);
    let homes: Vec<_> = state.channels.iter().map(|c| c.bot_ids.to_vec()).collect();
    let one_each = [[id("lia")], [id("max")], [id("ana")]];
    assert_eq!(homes, one_each, "step {step}");
    let held = texts(&mut client, &channel).await;
    assert_eq!(held.len(), 2, "step {step}: {held:?}");
    changed
}

#[tokio::test]
async fn a_kill_at_any_step_of_a_new_list_leaves_the_old_one_or_the_new_one() {
    // The list is one unit of work, of three steps. The fourth is the first after it.
    let changed = tokio::join!(killed_at(1), killed_at(2), killed_at(3), killed_at(4));
    assert_eq!(changed, (0, 0, 3, 3));
}
