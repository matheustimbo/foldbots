//! A bot of the app that the owner edits, pauses, resumes and removes: what each comes to in the space, with
//! the computer and with the engine, and what is left when the service stops at any step of a removal.

use crate::support;

use central::computer::{NotChanged, State};
use central::engine::{Body, Refused as NotTaken, Report};
use central::{Limits, Step, Timing};
use client_contract::CommandRejection as Why;
use client_contract::*;
use std::time::Duration;
use support::client::*;
use support::computer::{Forgets, Question, Tower};
use support::*;

/// How long the computer has in a test that means it not to answer.
pub(crate) const SHORT: Duration = Duration::from_millis(400);

pub(crate) fn timing(computer: Duration) -> Timing {
    Timing {
        computer,
        retry: Duration::from_millis(5),
        ..Timing::default()
    }
}

/// A service with a computer to ask, whose time is longer than any test waits.
pub(crate) async fn world(tower: &Tower) -> World {
    World::with_tower(tower, timing(HANG * 2)).await
}

pub(crate) fn use_folder(path: &str) -> FolderChoice {
    FolderChoice::Use(UseFolder {
        path: FolderPath(path.into()),
    })
}

pub(crate) fn fresh(name: &str) -> FolderChoice {
    FolderChoice::Fresh(FreshFolder {
        name: NewFolderName(name.into()),
    })
}

/// Makes a bot, and waits until the computer keeps it.
pub(crate) async fn made(
    client: &mut Client,
    tower: &Tower,
    name: &str,
    folder: FolderChoice,
) -> BotMade {
    let spaces = client.state().await.spaces.expect("spaces");
    let make = MakeBot {
        space_id: spaces[0].space_id.clone(),
        name: text(name),
        job: text("Convites"),
        look: a_bot("b", "b", BotActivity::Idle).look,
        folder,
        acts: Acts::Directly,
        publishes: Publishes::AsksToSend,
        strength: Strength::Fastest,
        role: None,
    };
    let Reply::BotMade(made) = client.ask(Command::MakeBot(make)).await else {
        panic!("no bot");
    };
    until_state(tower, &made.bot_id, Some(State::Kept)).await;
    made
}

pub(crate) async fn pipa(client: &mut Client, tower: &Tower) -> BotMade {
    made(client, tower, "Pipa", fresh("convites")).await
}

pub(crate) fn state_of(tower: &Tower, bot: &BotId) -> Option<State> {
    let bots = tower.bots().into_iter();
    let mut own = bots.filter(|has| has.at.bot == *bot);
    own.next().map(|has| has.state)
}

/// Waits until the computer has the bot so, or not at all.
pub(crate) async fn until_state(tower: &Tower, bot: &BotId, state: Option<State>) {
    soon(async {
        while state_of(tower, bot) != state {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
}

pub(crate) fn pause(bot: &BotId) -> Command {
    Command::PauseBot(PauseBot {
        bot_id: bot.clone(),
    })
}

pub(crate) fn resume(bot: &BotId) -> Command {
    Command::ResumeBot(ResumeBot {
        bot_id: bot.clone(),
    })
}

pub(crate) fn remove(bot: &BotId) -> Command {
    Command::RemoveBot(RemoveBot {
        bot_id: bot.clone(),
    })
}

/// An edit that changes nothing yet.
pub(crate) fn nothing(bot: &BotId) -> EditBot {
    EditBot {
        bot_id: bot.clone(),
        name: None,
        job: None,
        look: None,
        folder: None,
        acts: None,
        publishes: None,
        strength: None,
    }
}

fn refused(reason: Why, bot: Option<&BotId>) -> Reply {
    Reply::CommandRejected(CommandRejected {
        reason,
        folder_problem: None,
        bot_id: bot.cloned(),
    })
}

/// The events a client was sent from its frame `at` on.
pub(crate) fn events(client: &Client, at: usize) -> Vec<Event> {
    let event = |frame: &ServiceFrame| match frame {
        ServiceFrame::Event(e) => Some(e.event.clone()),
        ServiceFrame::Reply(_) => None,
    };
    client.frames[at..].iter().filter_map(event).collect()
}

pub(crate) fn asks_in(channel: &ChannelId, name: &str) -> Report {
    Report::Asked(Box::new(central::engine::Asked {
        channel: channel.clone(),
        ..push_request(name)
    }))
}

pub(crate) fn wrote_in(channel: &ChannelId, message: &str, piece: &str) -> Report {
    Report::Wrote {
        channel: channel.clone(),
        message: key(message),
        offset: 0,
        text: piece.into(),
    }
}

/// What the engine was handed, in a word each.
pub(crate) fn handed(world: &World) -> Vec<String> {
    let word = |body: Body| match body {
        Body::Message { text, .. } => text,
        Body::Answer { request, .. } => format!("answer to {}", request.as_str()),
        Body::Resumed => "resumed".into(),
        Body::Left { channel } => format!("left {}", channel.0),
        Body::Moved(_) => "moved".into(),
    };
    let taken = world.hand.taken().into_iter();
    taken.map(|delivery| word(delivery.body)).collect()
}

pub(crate) async fn settings(client: &mut Client, bot: &BotId) -> BotSettings {
    let read = ReadBotSettings {
        bot_id: bot.clone(),
    };
    match client.ask(Command::ReadBotSettings(read)).await {
        Reply::BotSettingsRead(read) => read.settings,
        other => panic!("no settings: {other:?}"),
    }
}

/// The bot as the state has it.
pub(crate) async fn shown(client: &mut Client, bot: &BotId) -> Bot {
    let bots = client.state().await.bots;
    let own = bots.iter().find(|has| has.bot_id == *bot);
    own.expect("in the space").clone()
}

fn whole() -> [Ability; 9] {
    [
        Ability::MakeBots,
        Ability::ExistingFolders,
        Ability::EditBots,
        Ability::PauseBots,
        Ability::RemoveBots,
        Ability::AsksFirst,
        Ability::ChangeFolder,
        Ability::Channels,
        Ability::Spaces,
    ]
}

#[tokio::test]
async fn the_state_says_what_this_computer_lets_the_owner_do() {
    let world = world(&Tower::whole()).await;
    let mut client = world.client("web").await;
    let state = client.state().await;
    assert_eq!(state.abilities, Some(list(whole().into())));
}

/// Without a computer to ask, none of these is offered, and a removed bot's page is not either.
#[tokio::test]
async fn nothing_changes_a_bot_where_the_state_offers_nothing() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    let mut edit = nothing(&bento());
    edit.name = Some(text("Bia"));
    for command in [
        pause(&bento()),
        resume(&bento()),
        remove(&bento()),
        Command::EditBot(edit),
        Command::ReadRemovedBots(ReadRemovedBots { before: None }),
    ] {
        assert_eq!(client.ask(command).await, rejected(Why::NotOffered));
    }
}

// ---------- pause and resume ----------

#[tokio::test]
async fn a_paused_bot_stops_and_what_it_is_sent_waits_in_order() {
    let tower = Tower::whole();
    let mut world = world(&tower).await;
    let mut client = world.client("web").await;
    let BotMade {
        bot_id, channel_id, ..
    } = pipa(&mut client, &tower).await;
    let reports = world.reports();
    soon(reports.report(&bot_id, Report::Activity(BotActivity::AwaitingApproval)))
        .await
        .expect("taken");
    soon(reports.report(&bot_id, asks_in(&channel_id, "push")))
        .await
        .expect("taken");
    let request = client.state().await.requests[0].request_id.clone();
    let token = client.read_request(&request).await.approval_token;

    let at = client.frames.len();
    assert_eq!(client.ask(pause(&bot_id)).await, ACCEPTED);
    let paused = shown(&mut client, &bot_id).await;
    assert_eq!(paused.paused, Some(true));
    assert_eq!(paused.activity, BotActivity::Paused);
    let heard = events(&client, at);
    let resolved = Event::BotRequestResolved(BotRequestResolved {
        request_id: request.clone(),
        channel_id: channel_id.clone(),
        resolution: Resolution::TaskCancelled,
    });
    assert_eq!(
        heard,
        [resolved, Event::BotChanged(BotChanged { bot: paused })]
    );
    assert_eq!(client.ask(pause(&bot_id)).await, ALREADY);

    // Its engine and the computer stop it, and what it asked cannot be approved any more.
    world.hand.until_runs(&bot_id, |bot| bot.paused).await;
    until_state(&tower, &bot_id, Some(State::Leaving)).await;
    let late = client.ask(answer(&request, approve(&token))).await;
    assert_eq!(late, rejected(Why::RequestEnded));

    for word in ["um", "dois"] {
        assert_eq!(client.ask(post(&channel_id.0, word)).await, ACCEPTED);
    }
    // Paused is paused, after a restart too.
    world.stop().await;
    world.start().await;
    let mut client = world.client("web").await;
    assert_eq!(shown(&mut client, &bot_id).await.paused, Some(true));
    let last = world.hand.told().pop().expect("told").0;
    assert!(last.paused);
    assert_eq!(handed(&world), [""; 0]);
    assert_eq!(state_of(&tower, &bot_id), Some(State::Leaving));

    assert_eq!(client.ask(resume(&bot_id)).await, ACCEPTED);
    assert_eq!(client.ask(resume(&bot_id)).await, ALREADY);
    world.hand.wait(3).await;
    assert_eq!(handed(&world), ["resumed", "um", "dois"]);
    world.hand.until_runs(&bot_id, |bot| !bot.paused).await;
    until_state(&tower, &bot_id, Some(State::Kept)).await;
    let resumed = shown(&mut client, &bot_id).await;
    assert_eq!(resumed.paused, Some(false));
    assert_eq!(resumed.activity, BotActivity::Idle);
}

/// The computer hears of it when it is back, whichever word was the last.
#[tokio::test]
async fn a_bot_is_paused_and_resumed_with_the_computer_out_of_reach() {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    tower.go();
    assert_eq!(client.ask(pause(&bot)).await, ACCEPTED);
    assert_eq!(state_of(&tower, &bot), Some(State::Kept));
    tower.come();
    until_state(&tower, &bot, Some(State::Leaving)).await;
    tower.go();
    assert_eq!(client.ask(resume(&bot)).await, ACCEPTED);
    tower.come();
    until_state(&tower, &bot, Some(State::Kept)).await;
}

/// The owner answers while the engine takes nothing, pauses the bot and resumes it. What they allowed goes no
/// further, and to stop a task is what the pause did. The words they wrote wait, as their messages do.
#[tokio::test]
async fn an_answer_on_its_way_to_a_bot_that_is_paused_waits_when_it_holds_words() {
    let question = central::engine::AskedQuestion {
        header: "Cor".into(),
        prompt: "?".into(),
        options: vec![("Azul".into(), "".into())],
        multiple: false,
        own_words: true,
        required: true,
    };
    let asks = central::engine::Asked {
        ask: central::engine::Ask::Questions(vec![question]),
        approvals: vec![Approval::Reply],
        refusals: vec![Refusal::Dismiss],
        ..push_request("ask")
    };
    let acts = central::engine::Asked {
        approvals: vec![Approval::ApproveOnce, Approval::ApproveForSession],
        refusals: vec![Refusal::DenyWithNote, Refusal::CancelTask],
        ..push_request("ask")
    };
    let words = |token: &ApprovalToken| {
        let own = QuestionReply {
            chosen: list(vec![]),
            own_words: Some(text("Verde")),
        };
        RequestReply::Reply(Replies {
            approval_token: token.clone(),
            replies: list(vec![own]),
        })
    };
    let note = |_: &ApprovalToken| {
        RequestReply::DenyWithNote(DenialNote {
            note: text("Pergunte à Lola"),
        })
    };
    let session = |token: &ApprovalToken| {
        RequestReply::ApproveForSession(SessionApproval {
            approval_token: token.clone(),
        })
    };
    type Says<'a> = &'a dyn Fn(&ApprovalToken) -> RequestReply;
    let cases: [(_, Says<'_>, _); 5] = [
        (&acts, &approve, false),
        (&acts, &session, false),
        (&acts, &|_| RequestReply::CancelTask, false),
        (&acts, &note, true),
        (&asks, &words, true),
    ];
    for (asked, says, waits) in cases {
        let tower = Tower::whole();
        let world = world(&tower).await;
        let mut client = world.client("web").await;
        let BotMade {
            bot_id, channel_id, ..
        } = pipa(&mut client, &tower).await;
        let asked = Report::Asked(Box::new(central::engine::Asked {
            channel: channel_id.clone(),
            ..asked.clone()
        }));
        soon(world.reports().report(&bot_id, asked))
            .await
            .expect("taken");
        let request = client.state().await.requests[0].request_id.clone();
        let token = client.read_request(&request).await.approval_token;
        world.hand.down(true);
        let said = client.ask(answer(&request, says(&token))).await;
        assert_eq!(said, ACCEPTED);
        client.ask(post(&channel_id.0, "oi")).await;
        world.hand.wait_tries(1).await;
        client.ask(pause(&bot_id)).await;
        world.hand.down(false);
        client.ask(resume(&bot_id)).await;
        // What the engine held back goes on before anything new is handed over.
        let all = ["resumed", "answer to ask", "oi"];
        let all = all
            .iter()
            .filter(|word| waits || !word.starts_with("answer"));
        let all: Vec<_> = all.copied().collect();
        world.hand.wait(all.len()).await;
        assert_eq!(handed(&world), all, "{:?}", says(&token));
    }
}

/// The engine may take a moment to stop it. Nothing of that shows it at work, or opens a request.
#[tokio::test]
async fn what_a_paused_bot_still_says_does_not_show_it_at_work() {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let BotMade {
        bot_id, channel_id, ..
    } = pipa(&mut client, &tower).await;
    client.ask(pause(&bot_id)).await;
    client.state().await;
    let at = client.frames.len();
    let reports = world.reports();
    let working = Report::Activity(BotActivity::Working);
    soon(reports.report(&bot_id, working)).await.expect("taken");
    let asked = soon(reports.report(&bot_id, asks_in(&channel_id, "push"))).await;
    assert_eq!(asked, Err(NotTaken::Unavailable));
    // What it had written still comes to the owner.
    let wrote = wrote_in(&channel_id, "m", "Quase lá");
    soon(reports.report(&bot_id, wrote)).await.expect("taken");
    let state = client.state().await;
    assert_eq!(state.bots[0].activity, BotActivity::Paused);
    assert_eq!(state.requests.len(), 0);
    let heard = events(&client, at);
    assert!(
        matches!(&heard[..], [Event::MessageCreated(_)]),
        "{heard:?}"
    );
}

#[tokio::test]
async fn too_much_waiting_for_a_paused_bot_is_said_as_that() {
    let tower = Tower::whole();
    let mut world = World::empty();
    world.timing = timing(HANG * 2);
    world.limits = Limits {
        deliveries_waiting: 2,
        ..Limits::default()
    };
    world.tower = Some(tower.clone());
    world.start().await;
    let mut client = world.client("web").await;
    let BotMade {
        bot_id, channel_id, ..
    } = pipa(&mut client, &tower).await;
    client.ask(pause(&bot_id)).await;
    for word in ["um", "dois"] {
        assert_eq!(client.ask(post(&channel_id.0, word)).await, ACCEPTED);
    }
    let full = client.ask(post(&channel_id.0, "três")).await;
    assert_eq!(full, rejected(Why::WaitingFull));
    client.ask(resume(&bot_id)).await;
    world.hand.wait(3).await;
    assert_eq!(client.ask(post(&channel_id.0, "três")).await, ACCEPTED);
}

/// A space with one bot of the file.
async fn with_lia(tower: &Tower) -> World {
    let mut world = World::empty();
    world.timing = timing(HANG * 2);
    let lia = serde_json::json!([{
        "id": "lia", "name": "Lia", "role": "Lab",
        "look": a_bot("b", "b", BotActivity::Idle).look,
    }]);
    world.bots = Some(serde_json::from_value(lia).expect("bots"));
    world.tower = Some(tower.clone());
    world.start().await;
    world
}

/// The computer has nothing of a bot of the file to stop. Its engine does.
#[tokio::test]
async fn a_bot_written_by_hand_is_paused_and_resumed_too() {
    let tower = Tower::whole();
    let mut world = with_lia(&tower).await;
    let lia = BotId("lia".into());
    let mut client = world.client("web").await;
    let channel = client.state().await.channels[0].channel_id.0.clone();
    assert_eq!(client.ask(pause(&lia)).await, ACCEPTED);
    let paused = Word::Pauses(lia.clone(), true);
    world.hand.until_heard(&paused).await;
    client.ask(post(&channel, "oi")).await;
    world.stop().await;
    world.start().await;
    assert_eq!(world.hand.heard(), [paused.clone(), paused]);
    let mut client = world.client("web").await;
    assert_eq!(client.ask(resume(&lia)).await, ACCEPTED);
    world.hand.wait(2).await;
    assert_eq!(handed(&world), ["resumed", "oi"]);
    let resumed = Word::Pauses(lia, false);
    world.hand.until_heard(&resumed).await;
    let stopped = |q: &Question| matches!(q, Question::Stop(_) | Question::Keep(_));
    assert!(!tower.asked().iter().any(stopped));
}

// ---------- an edit ----------

#[tokio::test]
async fn a_new_name_job_and_face_are_kept() {
    let tower = Tower::whole();
    let mut world = world(&tower).await;
    let mut phone = world.client("phone").await;
    phone.state().await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    let before = shown(&mut client, &bot).await;
    let at = client.frames.len();
    let mut look = before.look.clone();
    look.color = BotColor::Grape;
    let edit = EditBot {
        name: Some(text("Bento")),
        job: Some(text("Festas")),
        look: Some(look.clone()),
        ..nothing(&bot)
    };
    let edit = envelope(Command::EditBot(edit));
    assert_eq!(client.ask_with(&edit).await, ACCEPTED);
    assert_eq!(client.ask_with(&edit).await, ALREADY);
    let changed = Bot {
        name: text("Bento"),
        job: Some(text("Festas")),
        // Nobody gave it words of its own, so the job is what they are.
        role: text("Festas"),
        look,
        ..before
    };
    let event = Event::BotChanged(BotChanged {
        bot: changed.clone(),
    });
    assert_eq!(events(&client, at), std::slice::from_ref(&event));
    let is_event = |e: &Event| (*e == event).then_some(());
    phone.event(is_event).await;
    world.hand.until_runs(&bot, |bot| bot.name == "Bento").await;
    let asked = tower.asked().len();
    world.stop().await;
    world.start().await;
    let mut client = world.client("web").await;
    assert_eq!(shown(&mut client, &bot).await, changed);
    // None of it is the computer's: it was only asked what it has.
    assert_eq!(tower.asked().len(), asked + 1);
}

#[tokio::test]
async fn an_edit_the_service_refuses_changes_nothing() {
    let tower = Tower::whole();
    let world = with_lia(&tower).await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    let other = made(&mut client, &tower, "Lola", fresh("b")).await.bot_id;
    let before = client.state().await.bots;
    let unknown = || Text::new("shiny").expect("short");
    let named = |name: &str| EditBot {
        name: Some(text(name)),
        ..nothing(&bot)
    };
    let mut odd = a_bot("b", "b", BotActivity::Idle).look;
    odd.shape = Shape::Unknown(unknown());
    for (edit, why) in [
        (nothing(&bot), rejected(Why::Invalid)),
        (named(" \u{a0}"), rejected(Why::Invalid)),
        (
            EditBot {
                job: Some(text("two\nlines")),
                ..named("Bia")
            },
            rejected(Why::Invalid),
        ),
        (named(" LÓLA"), refused(Why::NameTaken, Some(&other))),
        (
            EditBot {
                look: Some(odd),
                ..named("Bia")
            },
            rejected(Why::UnknownCommand),
        ),
        (
            EditBot {
                strength: Some(Strength::Unknown(unknown())),
                ..named("Bia")
            },
            rejected(Why::UnknownCommand),
        ),
        (
            EditBot {
                publishes: Some(Publishes::OnItsOwn),
                ..named("Bia")
            },
            rejected(Why::NotOffered),
        ),
        (
            EditBot {
                bot_id: BotId("lia".into()),
                ..named("Bia")
            },
            rejected(Why::MadeInFile),
        ),
        (
            EditBot {
                bot_id: BotId("max".into()),
                ..named("Bia")
            },
            rejected(Why::NotFound),
        ),
    ] {
        let sent = Command::EditBot(edit);
        assert_eq!(client.ask(sent.clone()).await, why, "{sent:?}");
    }
    assert_eq!(client.state().await.bots, before);
    assert_eq!(
        client.ask(remove(&BotId("lia".into()))).await,
        rejected(Why::MadeInFile)
    );
    assert_eq!(
        client.ask(remove(&BotId("max".into()))).await,
        rejected(Why::NotFound)
    );
    assert_eq!(
        client.ask(pause(&BotId("max".into()))).await,
        rejected(Why::NotFound)
    );
}

#[tokio::test]
async fn how_a_bot_works_changes_only_while_it_does_not_work() {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    let before = settings(&mut client, &bot).await;
    let edit = Command::EditBot(EditBot {
        acts: Some(Acts::AsksFirst),
        strength: Some(Strength::Strongest),
        ..nothing(&bot)
    });
    let reports = world.reports();
    let is = |activity| soon(reports.report(&bot, Report::Activity(activity)));
    for busy in [
        BotActivity::Thinking,
        BotActivity::Working,
        BotActivity::Writing,
        BotActivity::AwaitingApproval,
        BotActivity::Asking,
    ] {
        is(busy).await.expect("taken");
        assert_eq!(client.ask(edit.clone()).await, rejected(Why::BotWorking));
    }
    let name = Command::EditBot(EditBot {
        name: Some(text("Bia")),
        ..nothing(&bot)
    });
    assert_eq!(client.ask(name).await, ACCEPTED);
    assert_eq!(settings(&mut client, &bot).await, before);
    is(BotActivity::Idle).await.expect("taken");
    assert_eq!(client.ask(edit).await, ACCEPTED);
    let after = BotSettings {
        acts: Acts::AsksFirst,
        strength: Strength::Strongest,
        ..before
    };
    assert_eq!(settings(&mut client, &bot).await, after);
    let so = |bot: &central::engine::AppBot| {
        (bot.acts.clone(), bot.strength.clone()) == (Acts::AsksFirst, Strength::Strongest)
    };
    world.hand.until_runs(&bot, so).await;
}

/// Once the owner reads that the bot asks first, or is paused, nothing goes to it any more as it was: the
/// engine knows by then.
#[tokio::test(flavor = "multi_thread")]
async fn the_engine_hears_of_a_change_before_the_owner_reads_that_it_is_done() {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    world.hand.slow(true);
    let edit = Command::EditBot(EditBot {
        acts: Some(Acts::AsksFirst),
        ..nothing(&bot)
    });
    let last = || world.hand.told().pop().expect("it was told").0;
    assert_eq!(client.ask(edit).await, ACCEPTED);
    assert_eq!(last().acts, Acts::AsksFirst);
    assert_eq!(client.ask(pause(&bot)).await, ACCEPTED);
    assert!(last().paused);
}

/// Without what tells the engine no bot gets anything any more, so the service does not go on in silence.
#[tokio::test(flavor = "multi_thread")]
async fn an_engine_that_panics_at_a_change_ends_the_service() {
    let tower = Tower::whole();
    let mut world = world(&tower).await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    world.hand.breaks();
    client.send(&envelope(pause(&bot))).await;
    world.until_failed().await;
}

/// Asks until the computer has taken back what it did for the last one.
pub(crate) async fn once_it_may(client: &mut Client, command: Command) -> Reply {
    soon(async {
        loop {
            let answer = client.ask(command.clone()).await;
            if answer != rejected(Why::ComputerUnreachable) {
                return answer;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
}

fn publishes(bot: &BotId, name: &str) -> CommandEnvelope {
    envelope(Command::EditBot(EditBot {
        name: Some(text(name)),
        publishes: Some(Publishes::AsksAlways),
        ..nothing(bot)
    }))
}

fn published(tower: &Tower, bot: &BotId) -> Option<Publishes> {
    let bots = tower.bots().into_iter();
    let mut own = bots.filter(|has| has.at.bot == *bot);
    own.next().and_then(|has| has.publishes)
}

/// What it publishes by itself is the computer's to enforce, so the owner is told once the computer does.
#[tokio::test]
async fn what_a_bot_publishes_changes_on_the_computer_first() {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    assert_eq!(client.ask_with(&publishes(&bot, "Bia")).await, ACCEPTED);
    until_state(&tower, &bot, Some(State::Kept)).await;
    assert_eq!(published(&tower, &bot), Some(Publishes::AsksAlways));
    let now = settings(&mut client, &bot).await.publishes;
    assert_eq!(now, Publishes::AsksAlways);
    assert_eq!(shown(&mut client, &bot).await.name.as_str(), "Bia");
    // The same again asks nothing.
    let asked = tower.asked().len();
    assert_eq!(client.ask_with(&publishes(&bot, "Bia")).await, ACCEPTED);
    assert_eq!(tower.asked().len(), asked);
}

/// A paused bot is stopped on the computer, which changes only one that is kept.
#[tokio::test]
async fn a_paused_bot_is_edited_and_stays_paused() {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    client.ask(pause(&bot)).await;
    until_state(&tower, &bot, Some(State::Leaving)).await;
    assert_eq!(client.ask_with(&publishes(&bot, "Bia")).await, ACCEPTED);
    until_state(&tower, &bot, Some(State::Leaving)).await;
    assert_eq!(published(&tower, &bot), Some(Publishes::AsksAlways));
    assert_eq!(shown(&mut client, &bot).await.paused, Some(true));
}

#[tokio::test]
async fn an_edit_the_computer_refuses_or_does_not_answer_changes_nothing() {
    let tower = Tower::whole();
    let world = World::with_tower(&tower, timing(SHORT)).await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    let before = (
        shown(&mut client, &bot).await,
        settings(&mut client, &bot).await,
    );
    let own = published(&tower, &bot);

    tower.refuses_change(NotChanged::LoginMayNotPublish);
    let refused = client.ask_with(&publishes(&bot, "Bia")).await;
    assert_eq!(refused, rejected(Why::LoginMayNotPublish));

    // It does it, and the word is lost. The owner is told that nothing changed, so nothing did.
    tower.mute(true);
    let edit = publishes(&bot, "Bia");
    let lost = client.ask_with(&edit).await;
    assert_eq!(lost, rejected(Why::ComputerUnreachable));
    assert_eq!(client.ask_with(&edit).await, lost);
    // Until it took that back, nothing more is asked of it for this bot.
    let more = client.ask_with(&publishes(&bot, "Bia")).await;
    assert_eq!(more, rejected(Why::ComputerUnreachable));
    tower.mute(false);
    until_state(&tower, &bot, Some(State::Kept)).await;
    assert_eq!(published(&tower, &bot), own);
    let after = (
        shown(&mut client, &bot).await,
        settings(&mut client, &bot).await,
    );
    assert_eq!(after, before);
    let again = once_it_may(&mut client, publishes(&bot, "Bia").command).await;
    assert_eq!(again, ACCEPTED);
}

/// The word to keep a new bot may be on its way still. Until it comes, the computer takes a bot back by
/// deleting it.
#[tokio::test]
async fn a_bot_the_computer_was_not_told_to_keep_yet_is_not_lost() {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    tower.put(&bot.0, State::Held);
    tower.refuses_change(NotChanged::LoginMayNotPublish);
    let refused = client.ask_with(&publishes(&bot, "Bia")).await;
    assert_eq!(refused, rejected(Why::LoginMayNotPublish));
    until_state(&tower, &bot, Some(State::Kept)).await;

    tower.put(&bot.0, State::Held);
    let edit = publishes(&bot, "Bia").command;
    assert_eq!(once_it_may(&mut client, edit).await, ACCEPTED);
    until_state(&tower, &bot, Some(State::Kept)).await;

    tower.put(&bot.0, State::Held);
    client.ask(pause(&bot)).await;
    until_state(&tower, &bot, Some(State::Leaving)).await;
    client.ask(resume(&bot)).await;
    until_state(&tower, &bot, Some(State::Kept)).await;

    tower.put(&bot.0, State::Held);
    assert_eq!(client.ask(remove(&bot)).await, ACCEPTED);
    until_state(&tower, &bot, None).await;
}

// ---------- a removal ----------

async fn removed_page(client: &mut Client, before: Option<&BotId>) -> RemovedBotsRead {
    let read = ReadRemovedBots {
        before: before.cloned(),
    };
    match client.ask(Command::ReadRemovedBots(read)).await {
        Reply::RemovedBotsRead(read) => read,
        other => panic!("no removed bots: {other:?}"),
    }
}

#[tokio::test]
async fn a_removed_bot_stops_and_its_conversation_stays_to_be_read() {
    let tower = Tower::whole();
    let mut world = world(&tower).await;
    let mut client = world.client("web").await;
    let BotMade {
        bot_id, channel_id, ..
    } = pipa(&mut client, &tower).await;
    world.hand.down(true);
    client.ask(post(&channel_id.0, "oi")).await;
    let reports = world.reports();
    for report in [
        wrote_in(&channel_id, "m", "Quase"),
        asks_in(&channel_id, "push"),
    ] {
        soon(reports.report(&bot_id, report)).await.expect("taken");
    }
    let before = client.state().await;
    let request = before.requests[0].request_id.clone();
    let token = client.read_request(&request).await.approval_token;

    let at = client.frames.len();
    let gone = envelope(remove(&bot_id));
    assert_eq!(client.ask_with(&gone).await, ACCEPTED);
    let state = client.state().await;
    let heard = events(&client, at);
    let [
        Event::BotRequestResolved(BotRequestResolved {
            resolution: Resolution::TaskCancelled,
            ..
        }),
        Event::MessageFailed(MessageFailed {
            reason: Some(FailureReason::Stopped),
            message_id,
            ..
        }),
        Event::ChannelPreviewChanged(_),
        Event::UnreadChanged(_),
        Event::BotRemoved(BotRemoved { bot: removed }),
    ] = &heard[..]
    else {
        panic!("other events: {heard:?}");
    };
    let known = &before.bots[0];
    assert_eq!(
        (&removed.bot_id, &removed.channel_id),
        (&bot_id, &channel_id)
    );
    assert_eq!(
        (&removed.name, &removed.job, &removed.look),
        (&known.name, &known.job, &known.look)
    );
    let last = removed.last_message.as_ref().expect("a message");
    assert_eq!(last.message_id, *message_id);

    assert_eq!((state.bots.len(), state.channels.len()), (0, 0));
    assert_eq!(state.requests.len(), 0);
    assert_eq!(state.had_bots, Some(true));
    assert_eq!(state.removed_bots, Some(list(vec![removed.clone()])));
    assert_eq!(state.older_removed_bots, Some(false));

    // The engine ends what it did, and the computer lets go of it.
    world.hand.until_heard(&Word::Leaves(bot_id.clone())).await;
    until_state(&tower, &bot_id, None).await;
    world.hand.down(false);

    // What it wrote is there to be read, and nothing is written there or approved again.
    let page = client.page(&channel_id.0, None).await;
    let texts: Vec<_> = page.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(texts, ["oi", "Quase"]);
    let faces = page.removed_bots.expect("a face");
    assert_eq!((faces.len(), &faces[0].bot_id), (1, &bot_id));
    let ended = client.ended(&channel_id.0, None).await;
    assert_eq!(ended.requests.len(), 1);
    assert_eq!(ended.removed_bots.expect("a face")[0].bot_id, bot_id);
    let message = page.messages[0].message_id.clone();
    let not_found = rejected(Why::NotFound);
    let read = ReadBotSettings {
        bot_id: bot_id.clone(),
    };
    for (command, why) in [
        (post(&channel_id.0, "volta"), &not_found),
        (mark(&channel_id.0, &message), &not_found),
        (Command::ReadBotSettings(read), &not_found),
        (pause(&bot_id), &not_found),
        (publishes(&bot_id, "Bia").command, &not_found),
        (
            answer(&request, approve(&token)),
            &rejected(Why::RequestEnded),
        ),
        (remove(&bot_id), &ALREADY),
    ] {
        assert_eq!(client.ask(command.clone()).await, *why, "{command:?}");
    }
    let late = soon(reports.report(&bot_id, wrote_in(&channel_id, "n", "Ainda aqui"))).await;
    assert_eq!(late, Err(NotTaken::Unknown));

    // Nothing of it comes back with a restart, and its name is free.
    world.stop().await;
    assert_eq!(world.count("SELECT count(*) FROM deliveries"), 0);
    assert_eq!(world.count("SELECT count(*) FROM changes"), 0);
    let told = world.hand.told().len();
    world.start().await;
    let mut client = world.client("web").await;
    assert_eq!(client.ask_with(&gone).await, ALREADY);
    assert_eq!(client.state().await.bots.len(), 0);
    assert_eq!(world.hand.told().len(), told);
    assert_eq!(handed(&world), [""; 0]);
    let again = made(&mut client, &tower, "Pipa", fresh("outra")).await;
    assert_ne!(again.bot_id, bot_id);
}

#[tokio::test]
async fn a_paused_bot_is_removed_as_any_other() {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    client.ask(pause(&bot)).await;
    until_state(&tower, &bot, Some(State::Leaving)).await;
    assert_eq!(client.ask(remove(&bot)).await, ACCEPTED);
    until_state(&tower, &bot, None).await;
}

/// The computer may have lost it. The owner can still take it out of the space.
#[tokio::test]
async fn a_bot_the_computer_does_not_have_is_removed() {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    tower.lose(&bot);
    assert_eq!(client.ask(remove(&bot)).await, ACCEPTED);
    assert_eq!(client.state().await.bots.len(), 0);
}

/// It is out of reach the whole time, or it stops the bot and the word of that is lost.
#[tokio::test]
async fn a_removal_the_computer_does_not_answer_changes_nothing() {
    for away in [true, false] {
        let tower = Tower::whole();
        let world = World::with_tower(&tower, timing(SHORT)).await;
        let mut client = world.client("web").await;
        let BotMade {
            bot_id, channel_id, ..
        } = pipa(&mut client, &tower).await;
        let before = client.state().await.bots;
        if away {
            tower.go();
        }
        tower.mute(true);
        let gone = client.ask(remove(&bot_id)).await;
        assert_eq!(gone, rejected(Why::ComputerUnreachable));
        let stop = Question::Stop(bot_id.clone());
        assert_eq!(tower.asked().contains(&stop), !away);
        tower.mute(false);
        tower.come();
        until_state(&tower, &bot_id, Some(State::Kept)).await;
        assert_eq!(client.state().await.bots, before);
        // The computer may have stopped it in a turn, with messages that waited behind that one.
        world.hand.wait(1).await;
        assert_eq!(client.ask(post(&channel_id.0, "oi")).await, ACCEPTED);
        world.hand.wait(2).await;
        assert_eq!(handed(&world), ["resumed", "oi"]);
        // It was taken back on both sides, and the owner may ask again.
        assert_eq!(once_it_may(&mut client, remove(&bot_id)).await, ACCEPTED);
    }
}

/// The computer is asked for one thing at a time of each bot.
#[tokio::test]
async fn a_second_change_waits_for_the_first() {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut phone = world.client("phone").await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    tower.settles(false);
    let gone = envelope(remove(&bot));
    client.send(&gone).await;
    tower.until_asked(&Question::Stop(bot.clone()), 1).await;
    let second = phone.ask_with(&publishes(&bot, "Bia")).await;
    assert_eq!(second, rejected(Why::Busy));
    // The same command from the same device waits for the same answer.
    drop(client);
    let mut client = world.client("web").await;
    client.send(&gone).await;
    client.state().await;
    tower.settles(true);
    tower.go();
    tower.come();
    let heard = client.reply_to(&gone.command_id).await;
    assert_eq!(heard, ACCEPTED);
}

/// A device that the owner removed does not remove a bot any more, however far that had come.
#[tokio::test]
async fn a_removal_of_a_removed_device_comes_to_nothing() {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut phone = world.client("phone").await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    tower.late(true);
    phone.send(&envelope(remove(&bot))).await;
    tower.until_asked(&Question::Stop(bot.clone()), 1).await;
    let leaves = RemoveDevice {
        client_id: ClientId("client_phone".into()),
    };
    client.ask(Command::RemoveDevice(leaves)).await;
    tower.late(false);
    until_state(&tower, &bot, Some(State::Kept)).await;
    let bots = client.state().await.bots;
    assert_eq!(bots.len(), 1);
    assert_eq!(once_it_may(&mut client, remove(&bot)).await, ACCEPTED);
}

/// Where a kill comes in a removal.
#[derive(Clone, Copy, Debug)]
enum Kill {
    /// A step of the unit that writes what the computer is asked.
    Asked(Step),
    /// The computer was asked, and did not stop it, or did and could not say so.
    Stopping(bool),
    /// A step of the unit that takes the bot out of the space.
    Out(Step),
    /// The computer was told to let go of it, and did not, or did and could not say so.
    LetGo(bool),
}

/// A service that has not started, over a copy of the store as it is on the disk now: what a process killed
/// now leaves.
pub(crate) fn as_killed(world: &World) -> World {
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

/// Plays one kill, and gives whether the bot was still in the space it left. The next process comes to one of
/// the two whole states, by what the store says alone.
async fn killed_at(kill: Kill) -> bool {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let BotMade {
        bot_id, channel_id, ..
    } = pipa(&mut client, &tower).await;
    let reports = world.reports();
    soon(reports.report(&bot_id, wrote_in(&channel_id, "m", "Feito.")))
        .await
        .expect("taken");
    client.state().await;
    let gone = envelope(remove(&bot_id));
    let held = async || {
        soon(async {
            while !world.gate.holds() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
    };
    match kill {
        Kill::Asked(step) => {
            world.gate.freeze_at(step);
            client.send(&gone).await;
            held().await;
        }
        Kill::Stopping(does) => {
            tower.settles(does);
            tower.mute(true);
            client.send(&gone).await;
            tower.until_asked(&Question::Stop(bot_id.clone()), 1).await;
            client.state().await;
        }
        Kill::Out(step) => {
            tower.late(true);
            client.send(&gone).await;
            tower.until_asked(&Question::Stop(bot_id.clone()), 1).await;
            client.state().await;
            world.gate.freeze_at(step);
            tower.late(false);
            held().await;
        }
        Kill::LetGo(does) => {
            tower.forgets(if does { Forgets::Mute } else { Forgets::Deaf });
            assert_eq!(client.ask_with(&gone).await, ACCEPTED);
            tower
                .until_asked(&Question::Forget(bot_id.clone()), 1)
                .await;
            client.state().await;
        }
    }
    let mut next = as_killed(&world);
    let there = "SELECT count(*) FROM removed_bots";
    let was_in = next.count(there) == 0;
    // What the dead one was still to do is never done.
    world.gate.freeze();
    tower.settles(true);
    tower.mute(false);
    tower.forgets(Forgets::Says);
    next.start().await;
    let mut client = next.client("web").await;
    // Before the owner says anything more, the space has it whole or has it removed.
    let state = client.state().await;
    let removed = state.removed_bots.expect("a list").len();
    assert_eq!(state.bots.len() + removed, 1, "{kill:?}");
    assert_eq!(state.bots.len(), state.channels.len(), "{kill:?}");
    // The same command, sent again, ends in the removal, and the computer lets go.
    let again = client.ask_with(&gone).await;
    assert!(again == ACCEPTED || again == ALREADY, "{kill:?}: {again:?}");
    until_state(&tower, &bot_id, None).await;
    let state = client.state().await;
    assert_eq!(state.bots.len(), 0, "{kill:?}");
    next.hand.until_heard(&Word::Leaves(bot_id)).await;
    let page = client.page(&channel_id.0, None).await;
    assert_eq!(page.messages[0].text.as_str(), "Feito.", "{kill:?}");
    world.gate.thaw();
    was_in
}

#[tokio::test]
async fn a_kill_at_any_step_of_a_removal_leaves_the_bot_whole_or_gone() {
    use Step::{Applied, Begun, Committed, Told};
    for (kill, in_the_space) in [
        (Kill::Asked(Begun), true),
        (Kill::Asked(Applied), true),
        (Kill::Asked(Committed), true),
        (Kill::Asked(Told), true),
        (Kill::Stopping(false), true),
        (Kill::Stopping(true), true),
        (Kill::Out(Begun), true),
        (Kill::Out(Applied), true),
        (Kill::Out(Committed), false),
        (Kill::Out(Told), false),
        (Kill::LetGo(false), false),
        (Kill::LetGo(true), false),
    ] {
        assert_eq!(killed_at(kill).await, in_the_space, "{kill:?}");
    }
}

/// Where a kill comes in an edit that the computer takes part in.
#[derive(Clone, Copy, Debug)]
enum InEdit {
    /// A step of the unit that writes what the computer is asked.
    Asked(Step),
    /// The computer was asked, and did not change it, or did and could not say so.
    Changing(bool),
    /// A step of the unit that changes the bot in the space.
    Kept(Step),
}

/// Plays one kill, and gives whether the bot was as before in the store it left. The next process has it all as
/// before or all as edited, and the same edit, sent again, ends with both sides as edited.
async fn edit_killed_at(kill: InEdit) -> bool {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut client = world.client("web").await;
    let bot = pipa(&mut client, &tower).await.bot_id;
    let edit = publishes(&bot, "Bia");
    let asked = Question::Change(bot.clone());
    let held = async || {
        soon(async {
            while !world.gate.holds() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
    };
    match kill {
        InEdit::Asked(step) => {
            world.gate.freeze_at(step);
            client.send(&edit).await;
            held().await;
        }
        InEdit::Changing(does) => {
            tower.settles(does);
            tower.mute(true);
            client.send(&edit).await;
            tower.until_asked(&asked, 1).await;
            client.state().await;
        }
        InEdit::Kept(step) => {
            tower.late(true);
            client.send(&edit).await;
            tower.until_asked(&asked, 1).await;
            client.state().await;
            world.gate.freeze_at(step);
            tower.late(false);
            held().await;
        }
    }
    let mut next = as_killed(&world);
    let as_before = "SELECT count(*) FROM bots JOIN app_bots USING (bot_id)
                     WHERE name = 'Pipa' AND publishes = 'asksToSend'";
    let edited = "SELECT count(*) FROM bots JOIN app_bots USING (bot_id)
                  WHERE name = 'Bia' AND publishes = 'asksAlways'";
    let was_before = next.count(as_before) == 1;
    assert_eq!(next.count(edited) == 1, !was_before, "{kill:?}");
    // What the dead one was still to do is never done.
    world.gate.freeze();
    tower.settles(true);
    tower.mute(false);
    next.start().await;
    let mut client = next.client("web").await;
    let again = client.ask_with(&edit).await;
    assert!(again == ACCEPTED || again == ALREADY, "{kill:?}: {again:?}");
    until_state(&tower, &bot, Some(State::Kept)).await;
    assert_eq!(published(&tower, &bot), Some(Publishes::AsksAlways));
    let state = client.state().await;
    assert_eq!(state.bots[0].name, text("Bia"), "{kill:?}");
    next.stop().await;
    assert_eq!(next.count(edited), 1, "{kill:?}");
    assert_eq!(next.count("SELECT count(*) FROM changes"), 0, "{kill:?}");
    world.gate.thaw();
    was_before
}

#[tokio::test]
async fn a_kill_at_any_step_of_an_edit_leaves_the_bot_as_before_or_as_edited() {
    use Step::{Applied, Begun, Committed, Told};
    for (kill, as_before) in [
        (InEdit::Asked(Begun), true),
        (InEdit::Asked(Applied), true),
        (InEdit::Asked(Committed), true),
        (InEdit::Asked(Told), true),
        (InEdit::Changing(false), true),
        (InEdit::Changing(true), true),
        (InEdit::Kept(Begun), true),
        (InEdit::Kept(Applied), true),
        (InEdit::Kept(Committed), false),
        (InEdit::Kept(Told), false),
    ] {
        assert_eq!(edit_killed_at(kill).await, as_before, "{kill:?}");
    }
}

// ---------- the bots that were removed ----------

fn named(bots: &[RemovedBot]) -> Vec<&str> {
    bots.iter().map(|bot| bot.name.as_str()).collect()
}

/// The state holds the last 30, and pages hold the others, each once.
#[tokio::test]
async fn every_removed_bot_is_found_in_the_state_or_in_a_page() {
    let tower = Tower::whole();
    let world = world(&tower).await;
    let mut phone = world.client("phone").await;
    let mut client = world.client("web").await;
    let mut bots = vec![];
    let name = |n: usize| format!("Pipa {n}");
    for n in 0..53 {
        // The first six went to a folder that existed.
        let folder = if n < 6 {
            use_folder("Projetos/cartazes")
        } else {
            fresh(&n.to_string())
        };
        let bot = made(&mut client, &tower, &name(n), folder).await.bot_id;
        assert_eq!(client.ask(remove(&bot)).await, ACCEPTED);
        until_state(&tower, &bot, None).await;
        bots.push(bot);
    }
    let names = |range: std::ops::Range<usize>| range.map(name).collect::<Vec<_>>();
    let state = client.state().await;
    let last = state.removed_bots.expect("a list");
    assert_eq!(named(&last), names(23..53));
    assert_eq!(state.older_removed_bots, Some(true));
    let page = removed_page(&mut client, None).await;
    assert_eq!(
        (named(&page.removed_bots), page.has_older),
        (
            names(33..53).iter().map(|n| &n[..]).collect::<Vec<_>>(),
            true
        )
    );
    let page = removed_page(&mut client, Some(&bots[23])).await;
    assert_eq!(named(&page.removed_bots), names(3..23));
    assert!(page.has_older);
    let page = removed_page(&mut client, Some(&bots[3])).await;
    assert_eq!(named(&page.removed_bots), names(0..3));
    assert!(!page.has_older);
    let max = ReadRemovedBots {
        before: Some(BotId("max".into())),
    };
    let odd = client.ask(Command::ReadRemovedBots(max)).await;
    assert_eq!(odd, rejected(Why::NotFound));

    // The notices of those before: the last four with the state, the others by page.
    let notices = state.removed_bot_notices.expect("a list");
    let of = |n: &RemovedBotNotice| n.bot.name.as_str().to_owned();
    assert_eq!(notices.iter().map(of).collect::<Vec<_>>(), names(2..6));
    assert_eq!(state.older_removed_bot_notices, Some(true));
    let read = async |client: &mut Client, before: Option<&BotId>| {
        let read = ReadRemovedBotNotices {
            before: before.cloned(),
        };
        match client.ask(Command::ReadRemovedBotNotices(read)).await {
            Reply::RemovedBotNoticesRead(page) => page,
            other => panic!("no notices: {other:?}"),
        }
    };
    let page = read(&mut client, Some(&notices[0].bot.bot_id)).await;
    assert_eq!(page.notices.iter().map(of).collect::<Vec<_>>(), names(0..2));
    assert!(!page.has_older);
    assert_eq!(read(&mut client, None).await.notices.len(), 6);

    // Another device dismisses one, and every client hears of the removed bot without it.
    let seen = SeenNotice {
        bot_id: bots[5].clone(),
        notice_id: notices[3].notice.notice_id.clone(),
    };
    let own = Command::NoticeBots(NoticeBots {
        notices: list(vec![seen]),
    });
    assert_eq!(client.ask(own.clone()).await, rejected(Why::Invalid));
    assert_eq!(phone.ask(own).await, ACCEPTED);
    let gone = client
        .event(|event| match event {
            Event::BotRemoved(gone) if gone.bot.bot_id == bots[5] => Some(gone.bot.clone()),
            _ => None,
        })
        .await;
    assert_eq!(gone.folder_notice, None);
    let left = client.state().await.removed_bot_notices.expect("a list");
    assert_eq!(left.iter().map(of).collect::<Vec<_>>(), names(1..5));
}
