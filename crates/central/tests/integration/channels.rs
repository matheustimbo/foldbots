//! The owner's channels with several bots: making, editing and removing one, who answers there, what each bot
//! hears, and what a kill leaves.

use crate::support;

use central::engine::{Body, Refused, Report, Shared};
use central::{Step, Timing};
use client_contract::CommandRejection as Why;
use client_contract::*;
use std::time::Duration;
use support::client::*;
use support::computer::{Question, Tower};
use support::*;

fn timing() -> Timing {
    Timing {
        computer: HANG * 2,
        retry: Duration::from_millis(5),
        tick: Duration::from_millis(20),
        // The test's clock does not move by itself.
        ..Timing::default()
    }
}

/// A bot of the test, with its own conversation.
struct Made {
    id: BotId,
    own: ChannelId,
}

/// A space with the bots Pipa, Teca and Nino, made from the app.
struct Home {
    world: World,
    client: Client,
    tower: Tower,
    space: SpaceId,
    pipa: Made,
    teca: Made,
    nino: Made,
}

async fn makes_bot(client: &mut Client, space: &SpaceId, name: &str) -> Made {
    let make = Command::MakeBot(MakeBot {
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
    });
    match client.ask(make).await {
        Reply::BotMade(made) => Made {
            id: made.bot_id,
            own: made.channel_id,
        },
        other => panic!("no bot: {other:?}"),
    }
}

impl Home {
    async fn new() -> Self {
        let tower = Tower::whole();
        let world = World::with_tower(&tower, timing()).await;
        let mut client = world.client("web").await;
        let space = client.state().await.spaces.expect("spaces")[0]
            .space_id
            .clone();
        let pipa = makes_bot(&mut client, &space, "Pipa").await;
        let teca = makes_bot(&mut client, &space, "Teca").await;
        let nino = makes_bot(&mut client, &space, "Nino").await;
        Self {
            world,
            client,
            tower,
            space,
            pipa,
            teca,
            nino,
        }
    }

    fn make(&self, name: &str, bots: &[&BotId]) -> Command {
        make(&self.space, name, bots)
    }

    async fn makes(&mut self, name: &str, bots: &[&BotId]) -> ChannelId {
        made(self.client.ask(make(&self.space, name, bots)).await)
    }

    /// The bot writes this in the channel, whole.
    async fn says(&self, bot: &BotId, channel: &ChannelId, words: &str) {
        self.begins(bot, channel, words).await;
        self.ends(bot, words).await;
    }

    async fn begins(&self, bot: &BotId, channel: &ChannelId, words: &str) {
        self.reports(bot, wrote(channel, words))
            .await
            .expect("taken");
    }

    async fn ends(&self, bot: &BotId, words: &str) {
        let message = named(words);
        self.reports(bot, Report::Finished { message })
            .await
            .expect("taken");
    }

    async fn reports(&self, bot: &BotId, report: Report) -> Result<(), Refused> {
        soon(self.world.reports().report(bot, report)).await
    }

    /// The owner writes to these bots of the channel, or to all with none.
    async fn writes(&mut self, channel: &ChannelId, words: &str, to: &[&BotId]) {
        assert_eq!(self.client.ask(says(channel, words, to)).await, ACCEPTED);
    }

    /// The engine takes nothing for now.
    fn down(&self, down: bool) {
        self.world.hand.down(down);
    }

    /// All a bot was handed, in a line each.
    fn heard(&self, bot: &BotId) -> Vec<String> {
        let taken = self.world.hand.taken().into_iter();
        let own = taken.filter(|delivery| delivery.bot == *bot);
        own.map(|delivery| line(&delivery.body)).collect()
    }

    /// Waits until the last thing a bot was handed is this, and gives all.
    async fn until_heard(&self, bot: &BotId, last: &str) -> Vec<String> {
        let what = soon(async {
            loop {
                let heard = self.heard(bot);
                if heard.last().is_some_and(|heard| heard == last) {
                    return heard;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        });
        let late = tokio::time::timeout(HANG / 2, what).await;
        late.unwrap_or_else(|_| panic!("no {last:?} among {:?}", self.heard(bot)))
    }

    async fn again(&mut self) {
        self.world.stop().await;
        self.world.start().await;
        self.client = self.world.client("web").await;
    }
}

/// A key for a message, made of its words.
fn named(words: &str) -> central::engine::Key {
    let plain = |c: char| if c.is_ascii_alphanumeric() { c } else { '-' };
    key(&words.chars().take(60).map(plain).collect::<String>())
}

fn wrote(channel: &ChannelId, words: &str) -> Report {
    Report::Wrote {
        channel: channel.clone(),
        message: named(words),
        offset: 0,
        text: words.into(),
    }
}

fn asks(channel: &ChannelId, name: &str) -> Report {
    Report::Asked(Box::new(central::engine::Asked {
        channel: channel.clone(),
        ..push_request(name)
    }))
}

/// `Pipa: oi | owner: olá > what the owner wrote`.
fn line(body: &Body) -> String {
    match body {
        Body::Message { text, shared, .. } => {
            let others = shared.iter().flat_map(|shared| &shared.others);
            let others: Vec<_> = others
                .map(|said| format!("{}: {}", said.by.as_deref().unwrap_or("owner"), said.text))
                .collect();
            match others.is_empty() {
                true => text.clone(),
                false => format!("{} > {text}", others.join(" | ")),
            }
        }
        Body::Answer { request, .. } => format!("answer to {}", request.as_str()),
        Body::GoOn(on) => format!("go on with {}", on.turn.message.0),
        Body::Stop { turn, .. } => format!("stop {}", turn.message.0),
        Body::Resumed => "resumed".into(),
        Body::Left { .. } => "left".into(),
        Body::Moved(moved) => format!(
            "moved from {:?}, left {:?}",
            names(&moved.channels),
            moved.left
        ),
    }
}

fn make(space: &SpaceId, name: &str, bots: &[&BotId]) -> Command {
    Command::MakeChannel(MakeChannel {
        space_id: space.clone(),
        name: text(name),
        bot_ids: list(bots.iter().map(|bot| (*bot).clone()).collect()),
    })
}

fn edit(channel: &ChannelId, name: Option<&str>, bots: Option<&[&BotId]>) -> Command {
    Command::EditChannel(EditChannel {
        channel_id: channel.clone(),
        name: name.map(text),
        bot_ids: bots.map(|bots| list(bots.iter().map(|bot| (*bot).clone()).collect())),
    })
}

fn remove(channel: &ChannelId) -> Command {
    Command::RemoveChannel(RemoveChannel {
        channel_id: channel.clone(),
    })
}

fn remove_bot(bot: &BotId) -> Command {
    Command::RemoveBot(RemoveBot {
        bot_id: bot.clone(),
    })
}

fn pause(bot: &BotId) -> Command {
    Command::PauseBot(PauseBot {
        bot_id: bot.clone(),
    })
}

fn resume(bot: &BotId) -> Command {
    Command::ResumeBot(ResumeBot {
        bot_id: bot.clone(),
    })
}

fn says(channel: &ChannelId, words: &str, to: &[&BotId]) -> Command {
    let Command::PostMessage(post) = post(&channel.0, words) else {
        unreachable!("a post")
    };
    let to = (!to.is_empty()).then(|| list(to.iter().map(|bot| (*bot).clone()).collect()));
    Command::PostMessage(PostMessage { to, ..post })
}

fn made(reply: Reply) -> ChannelId {
    match reply {
        Reply::ChannelMade(made) => made.channel_id,
        other => panic!("no channel: {other:?}"),
    }
}

/// The events a client was sent from its frame `at` on.
fn events(client: &Client, at: usize) -> Vec<Event> {
    let event = |frame: &ServiceFrame| match frame {
        ServiceFrame::Event(e) => Some(e.event.clone()),
        ServiceFrame::Reply(_) => None,
    };
    client.frames[at..].iter().filter_map(event).collect()
}

fn channel_in<'a>(state: &'a StateRead, channel: &ChannelId) -> Option<&'a Channel> {
    let mut channels = state.channels.iter();
    channels.find(|there| there.channel_id == *channel)
}

/// Its name and its bots.
fn shown(state: &StateRead, channel: &ChannelId) -> (String, Vec<BotId>) {
    let channel = channel_in(state, channel).expect("the channel");
    let name = channel.name.as_ref().expect("a name").to_string();
    (name, channel.bot_ids.to_vec())
}

// ---------- the three commands ----------

#[tokio::test]
async fn the_owner_makes_edits_and_removes_a_channel() {
    let mut home = Home::new().await;
    let (pipa, teca, nino) = (
        home.pipa.id.clone(),
        home.teca.id.clone(),
        home.nino.id.clone(),
    );
    let state = home.client.state().await;
    let abilities = state.abilities.expect("a list");
    assert!(abilities.contains(&Ability::Channels), "{abilities:?}");

    // The channel comes before the answer, and the same command again hears the same.
    let at = home.client.frames.len();
    let asked = envelope(home.make("Festa", &[&teca, &pipa]));
    let answer = home.client.ask_with(&asked).await;
    let festa = made(answer.clone());
    let [Event::ChannelChanged(changed)] = &events(&home.client, at)[..] else {
        panic!("{:?}", events(&home.client, at));
    };
    assert_eq!(changed.channel.space_id.as_ref(), Some(&home.space));
    assert_eq!(changed.channel.channel_id, festa);
    assert_eq!(home.client.ask_with(&asked).await, answer);

    home.again().await;
    assert_eq!(home.client.ask_with(&asked).await, answer);
    let state = home.client.state().await;
    let bots = vec![teca.clone(), pipa.clone()];
    assert_eq!(shown(&state, &festa), ("Festa".into(), bots.clone()));
    assert_eq!(state.channels.len(), 4);

    // The name alone, then the bots alone, then the same again, which is no news.
    let command = edit(&festa, Some("Festa da Lia"), None);
    assert_eq!(home.client.ask(command).await, ACCEPTED);
    let state = home.client.state().await;
    assert_eq!(shown(&state, &festa), ("Festa da Lia".into(), bots));
    let command = edit(&festa, None, Some(&[&pipa, &nino]));
    assert_eq!(home.client.ask(command.clone()).await, ACCEPTED);
    let state = home.client.state().await;
    let bots = vec![pipa.clone(), nino.clone()];
    assert_eq!(shown(&state, &festa), ("Festa da Lia".into(), bots));
    let at = home.client.frames.len();
    assert_eq!(home.client.ask(command).await, ACCEPTED);
    assert_eq!(events(&home.client, at), []);
    // What the engine asks for at a start is as it is now.
    let in_festa = |home: &Home| -> Vec<BotId> {
        let bots = home.world.reports().bots().into_iter();
        let there = bots.filter(|(_, channels)| channels.contains(&festa));
        there.map(|(bot, _)| bot).collect()
    };
    let mut there = in_festa(&home);
    let mut meant = vec![pipa.clone(), nino.clone()];
    there.sort();
    meant.sort();
    assert_eq!(there, meant);

    let at = home.client.frames.len();
    let gone = envelope(remove(&festa));
    assert_eq!(home.client.ask_with(&gone).await, ACCEPTED);
    let removed = Event::ChannelRemoved(ChannelRemoved {
        channel_id: festa.clone(),
    });
    assert_eq!(events(&home.client, at), [removed]);
    assert_eq!(home.client.ask_with(&gone).await, ALREADY);
    let again = home.client.ask(remove(&festa)).await;
    assert_eq!(again, rejected(Why::NotFound));
    let state = home.client.state().await;
    assert!(channel_in(&state, &festa).is_none());
    assert_eq!((state.bots.len(), state.channels.len()), (3, 3));
    assert!(in_festa(&home).is_empty());
    // Its name is free again.
    home.makes("festa da lia", &[&pipa, &teca]).await;
}

#[tokio::test]
async fn a_channel_the_service_refuses_changes_nothing() {
    let mut home = Home::new().await;
    let (pipa, teca, nino) = (
        home.pipa.id.clone(),
        home.teca.id.clone(),
        home.nino.id.clone(),
    );
    let Reply::SpaceMade(work) = home
        .client
        .ask(Command::MakeSpace(MakeSpace { name: text("Loja") }))
        .await
    else {
        panic!("no space");
    };
    let work = work.space_id;
    let bia = makes_bot(&mut home.client, &work, "Bia").await;
    let festa = home.makes("Festa", &[&pipa, &teca]).await;
    home.makes("Jogos", &[&pipa, &teca]).await;
    let nobody = BotId("bot_nobody".into());
    let nowhere = SpaceId("sp_nowhere".into());
    let no_channel = ch("ch_nowhere");
    let before = home.client.state().await;
    let casa = home.space.clone();
    for (command, why) in [
        (make(&casa, "  ", &[&pipa, &teca]), Why::Invalid),
        (make(&casa, "Um", &[&pipa]), Why::Invalid),
        (make(&casa, "Um", &[]), Why::Invalid),
        (make(&casa, "Um", &[&pipa, &teca, &pipa]), Why::Invalid),
        (make(&casa, "Um", &[&pipa, &bia.id]), Why::Invalid),
        (make(&casa, "Um", &[&pipa, &nobody]), Why::NotFound),
        (make(&nowhere, "Um", &[&pipa, &teca]), Why::NotFound),
        (make(&casa, " FÉSTA ", &[&pipa, &nino]), Why::NameTaken),
        (edit(&festa, None, None), Why::Invalid),
        (edit(&festa, Some(" "), None), Why::Invalid),
        (edit(&festa, None, Some(&[&pipa])), Why::Invalid),
        (edit(&festa, None, Some(&[&pipa, &pipa])), Why::Invalid),
        (edit(&festa, None, Some(&[&pipa, &bia.id])), Why::Invalid),
        (edit(&festa, None, Some(&[&pipa, &nobody])), Why::NotFound),
        // Neither half is done when the other is refused.
        (
            edit(&festa, Some("jogos"), Some(&[&pipa, &nino])),
            Why::NameTaken,
        ),
        (edit(&festa, Some("Um"), Some(&[&pipa])), Why::Invalid),
        (edit(&home.pipa.own, Some("Um"), None), Why::Invalid),
        (edit(&no_channel, Some("Um"), None), Why::NotFound),
        (remove(&home.pipa.own), Why::Invalid),
        (remove(&no_channel), Why::NotFound),
    ] {
        let said = home.client.ask(command.clone()).await;
        assert_eq!(said, rejected(why), "{command:?}");
    }
    let after = home.client.state().await;
    assert_eq!(after.position, before.position);
    assert_eq!(after.channels, before.channels);
    // The name of a channel is taken in its own space, and not by itself.
    let command = edit(&festa, Some("FESTA"), None);
    assert_eq!(home.client.ask(command).await, ACCEPTED);
    let caio = makes_bot(&mut home.client, &work, "Caio").await;
    made(
        home.client
            .ask(make(&work, "Festa", &[&bia.id, &caio.id]))
            .await,
    );
}

#[tokio::test]
async fn there_are_at_most_a_hundred_conversations() {
    let mut home = Home::new().await;
    let (pipa, teca) = (home.pipa.id.clone(), home.teca.id.clone());
    let mut last = None;
    for n in 0..bounds::CHANNELS_MAX - 3 {
        last = Some(home.makes(&format!("Canal {n}"), &[&pipa, &teca]).await);
    }
    let more = home.make("Mais um", &[&pipa, &teca]);
    let said = home.client.ask(more.clone()).await;
    assert_eq!(said, rejected(Why::TooMany));
    // One that is removed makes room at once, whatever is still to be deleted.
    let gone = remove(&last.expect("a channel"));
    assert_eq!(home.client.ask(gone).await, ACCEPTED);
    made(home.client.ask(more).await);
}

#[tokio::test]
async fn a_service_that_makes_no_bots_offers_no_channels() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    let casa = client.state().await.spaces.expect("spaces")[0]
        .space_id
        .clone();
    for command in [
        make(&casa, "Festa", &[&bento(), &lola()]),
        edit(&ch("ch_bento"), Some("Festa"), None),
        remove(&ch("ch_bento")),
    ] {
        assert_eq!(client.ask(command).await, rejected(Why::NotOffered));
    }
}

// ---------- who answers, and what each hears ----------

#[tokio::test]
async fn the_bots_that_are_named_answer_and_all_when_none_is() {
    let mut home = Home::new().await;
    let (pipa, teca, nino) = (
        home.pipa.id.clone(),
        home.teca.id.clone(),
        home.nino.id.clone(),
    );
    let festa = home.makes("Festa", &[&pipa, &teca, &nino]).await;
    home.writes(&festa, "um, Teca", &[&pipa]).await;
    home.writes(&festa, "dois", &[&nino, &pipa]).await;
    home.writes(&festa, "todos", &[]).await;
    assert_eq!(
        home.until_heard(&pipa, "todos").await,
        ["um, Teca", "dois", "todos"]
    );
    // A name in the text calls nobody. What was said to others comes with the next word to a bot.
    let teca_heard = home
        .until_heard(&teca, "owner: um, Teca | owner: dois > todos")
        .await;
    assert_eq!(teca_heard.len(), 1);
    let nino_heard = home.until_heard(&nino, "todos").await;
    assert_eq!(nino_heard, ["owner: um, Teca > dois", "todos"]);
    for to in [vec![&pipa, &pipa], vec![&BotId("bot_nobody".into())]] {
        let command = says(&festa, "a quem?", &to);
        assert_eq!(home.client.ask(command).await, rejected(Why::Invalid));
    }
}

#[tokio::test]
async fn a_bot_hears_what_the_others_said_since_its_last_message_there() {
    let mut home = Home::new().await;
    let (pipa, teca, nino) = (
        home.pipa.id.clone(),
        home.teca.id.clone(),
        home.nino.id.clone(),
    );
    let festa = home.makes("Festa", &[&pipa, &teca]).await;
    home.writes(&festa, "oi", &[]).await;
    home.says(&pipa, &festa, "Oi da Pipa").await;
    home.says(&teca, &festa, "Oi da Teca").await;
    home.says(&pipa, &festa, "Mais da Pipa").await;
    home.writes(&festa, "e o bolo?", &[]).await;
    home.until_heard(&pipa, "Teca: Oi da Teca > e o bolo?")
        .await;
    let expected = "Pipa: Oi da Pipa | Pipa: Mais da Pipa > e o bolo?";
    home.until_heard(&teca, expected).await;
    let taken = home.world.hand.taken();
    let to_teca = taken.iter().rfind(|delivery| delivery.bot == teca);
    let Body::Message {
        shared: Some(Shared { name, cut, .. }),
        ..
    } = &to_teca.expect("a message").body
    else {
        panic!("{to_teca:?}");
    };
    assert_eq!((name.as_str(), *cut), ("Festa", false));

    // One that is being written comes when it is whole, once.
    home.begins(&teca, &festa, "Um bolo de").await;
    home.writes(&festa, "e a vela?", &[&pipa]).await;
    home.until_heard(&pipa, "e a vela?").await;
    home.ends(&teca, "Um bolo de").await;
    home.writes(&festa, "pronto?", &[&pipa]).await;
    home.until_heard(&pipa, "Teca: Um bolo de > pronto?").await;
    home.writes(&festa, "certo", &[&pipa]).await;
    home.until_heard(&pipa, "certo").await;

    // One that comes hears nothing of before, nor of what began before.
    home.begins(&teca, &festa, "Antes do Nino").await;
    let command = edit(&festa, None, Some(&[&pipa, &teca, &nino]));
    assert_eq!(home.client.ask(command).await, ACCEPTED);
    home.ends(&teca, "Antes do Nino").await;
    home.says(&teca, &festa, "Oi, Nino").await;
    home.writes(&festa, "Nino chegou", &[&nino]).await;
    assert_eq!(
        home.until_heard(&nino, "Teca: Oi, Nino > Nino chegou")
            .await
            .len(),
        1
    );
}

#[tokio::test]
async fn what_is_said_in_one_channel_is_not_handed_over_in_another() {
    let mut home = Home::new().await;
    let (pipa, teca) = (home.pipa.id.clone(), home.teca.id.clone());
    let festa = home.makes("Festa", &[&pipa, &teca]).await;
    let jogos = home.makes("Jogos", &[&pipa, &teca]).await;
    home.writes(&festa, "segredo", &[&teca]).await;
    home.says(&teca, &festa, "O segredo da festa").await;
    let own = home.teca.own.clone();
    home.writes(&own, "outro", &[]).await;
    home.says(&teca, &own, "O segredo da Teca").await;
    home.writes(&jogos, "quem joga?", &[]).await;
    home.until_heard(&pipa, "quem joga?").await;
    let own = home.pipa.own.clone();
    home.writes(&own, "só nós", &[]).await;
    let heard = home.until_heard(&pipa, "só nós").await;
    assert_eq!(heard, ["quem joga?", "só nós"]);
    let last = home.world.hand.taken();
    let last = last.iter().rfind(|delivery| delivery.bot == pipa);
    let own_words = matches!(&last.expect("one").body, Body::Message { shared: None, .. });
    assert!(own_words, "{last:?}");
}

/// What others said is bounded, so a bot that writes without end does not fill another's turn.
#[tokio::test]
async fn only_the_newest_of_what_was_said_comes_when_it_is_too_much() {
    let mut home = Home::new().await;
    let (pipa, teca) = (home.pipa.id.clone(), home.teca.id.clone());
    let festa = home.makes("Festa", &[&pipa, &teca]).await;
    for letter in ["a", "b", "ç"] {
        let long = letter.repeat(bounds::MESSAGE_TEXT_MAX - 1);
        let message = key(&format!(
            "long-{}",
            letter.len() * 10 + usize::from(letter == "a")
        ));
        let wrote = Report::Wrote {
            channel: festa.clone(),
            message: message.clone(),
            offset: 0,
            text: long.as_str().into(),
        };
        home.reports(&teca, wrote).await.expect("taken");
        let whole = Report::Finished { message };
        home.reports(&teca, whole).await.expect("taken");
    }
    home.writes(&festa, "e aí?", &[&pipa]).await;
    home.world.hand.wait(1).await;
    let taken = home.world.hand.taken();
    let Body::Message {
        shared: Some(shared),
        ..
    } = &taken[0].body
    else {
        panic!("{taken:?}");
    };
    assert!(shared.cut);
    let long: Vec<_> = shared.others.iter().map(|said| said.text.len()).collect();
    let most = bounds::MESSAGE_TEXT_MAX;
    assert_eq!(long, [2, most - 1, 2 * (most - 1)]);
    assert!(shared.others[0].text.starts_with('a'));
}

/// Two write at once, and the one that began first ends last. What was cut is still the first of what comes, as
/// the engine is told.
#[tokio::test]
async fn what_was_cut_is_the_first_of_what_is_heard() {
    let mut home = Home::new().await;
    let (pipa, teca, nino) = (
        home.pipa.id.clone(),
        home.teca.id.clone(),
        home.nino.id.clone(),
    );
    let festa = home.makes("Festa", &[&pipa, &teca, &nino]).await;
    home.begins(&teca, &festa, "Pela metade").await;
    for letter in ["a", "b"] {
        let long = letter.repeat(bounds::MESSAGE_TEXT_MAX - 1);
        home.says(&nino, &festa, &long).await;
    }
    home.ends(&teca, "Pela metade").await;
    home.writes(&festa, "e aí?", &[&pipa]).await;
    let taken = home.world.hand.wait(1).await;
    let Body::Message {
        shared: Some(shared),
        ..
    } = &taken[0].body
    else {
        panic!("{taken:?}");
    };
    assert!(shared.cut);
    let starts: Vec<_> = shared.others.iter().map(|said| &said.text[..2]).collect();
    assert_eq!(starts, ["de", "aa", "bb"]);
    assert_eq!(shared.others[0].text, "de");
}

// ---------- who leaves ----------

#[tokio::test]
async fn a_bot_that_leaves_stops_there_and_goes_on_elsewhere() {
    let mut home = Home::new().await;
    let (pipa, teca, nino) = (
        home.pipa.id.clone(),
        home.teca.id.clone(),
        home.nino.id.clone(),
    );
    let festa = home.makes("Festa", &[&pipa, &teca, &nino]).await;
    let own = home.pipa.own.clone();
    home.begins(&pipa, &festa, "Pela metade").await;
    home.begins(&pipa, &own, "Em casa").await;
    home.begins(&teca, &festa, "A Teca escreve").await;
    let asked = home.reports(&pipa, asks(&festa, "in-festa")).await;
    asked.expect("taken");
    home.reports(&pipa, asks(&own, "at-home"))
        .await
        .expect("taken");
    home.reports(&teca, asks(&festa, "of-teca"))
        .await
        .expect("taken");
    home.down(true);
    home.writes(&festa, "para a festa", &[]).await;
    home.writes(&own, "para casa", &[]).await;

    let at = home.client.frames.len();
    let command = edit(&festa, None, Some(&[&teca, &nino]));
    assert_eq!(home.client.ask(command).await, ACCEPTED);
    let events = events(&home.client, at);
    let place = |is: &dyn Fn(&Event) -> bool| {
        let found: Vec<_> = (0..).zip(&events).filter(|(_, e)| is(e)).collect();
        assert_eq!(found.len(), 1, "{events:#?}");
        found[0].0
    };
    let resolved = place(&|e| {
        matches!(e, Event::BotRequestResolved(r)
            if r.resolution == Resolution::TaskCancelled && r.channel_id == festa)
    });
    let failed = place(&|e| {
        matches!(e, Event::MessageFailed(m)
            if m.reason == Some(FailureReason::Stopped) && m.channel_id == festa)
    });
    let changed =
        place(&|e| matches!(e, Event::ChannelChanged(c) if c.channel.channel_id == festa));
    assert!(resolved < changed && failed < changed, "{events:#?}");
    assert_eq!(home.client.state().await.requests.len(), 2);

    // Nothing more of it is taken there.
    let late = home.reports(&pipa, wrote(&festa, "Tarde demais")).await;
    assert_eq!(late, Err(Refused::Unknown));
    let late = home.reports(&pipa, asks(&festa, "too-late")).await;
    assert_eq!(late, Err(Refused::Unknown));
    home.ends(&pipa, "Em casa").await;
    home.ends(&teca, "A Teca escreve").await;

    // It hears that it left before anything else, and nothing that was for it there.
    home.down(false);
    assert_eq!(
        home.until_heard(&pipa, "para casa").await,
        ["left", "para casa"]
    );
    home.until_heard(&teca, "para a festa").await;
    let command = says(&festa, "Pipa?", &[&pipa]);
    assert_eq!(home.client.ask(command).await, rejected(Why::Invalid));
    home.writes(&festa, "sem a Pipa", &[]).await;
    home.says(&teca, &festa, "Só nós dois").await;

    // It comes back, and knows nothing of what was said while it was away.
    let command = edit(&festa, None, Some(&[&teca, &nino, &pipa]));
    assert_eq!(home.client.ask(command).await, ACCEPTED);
    home.writes(&festa, "voltou", &[]).await;
    let heard = home.until_heard(&pipa, "voltou").await;
    assert_eq!(heard, ["left", "para casa", "voltou"]);
    // Whoever stayed goes on from what it heard.
    home.until_heard(&nino, "Teca: Só nós dois > voltou").await;
}

/// The word that a bot left waits with the rest of a paused one, and goes before it.
#[tokio::test]
async fn a_paused_bot_that_leaves_hears_so_first() {
    let mut home = Home::new().await;
    let (pipa, teca, nino) = (
        home.pipa.id.clone(),
        home.teca.id.clone(),
        home.nino.id.clone(),
    );
    let festa = home.makes("Festa", &[&pipa, &teca, &nino]).await;
    assert_eq!(home.client.ask(pause(&pipa)).await, ACCEPTED);
    home.writes(&festa, "festa", &[]).await;
    let own = home.pipa.own.clone();
    home.writes(&own, "casa", &[]).await;
    let command = edit(&festa, None, Some(&[&teca, &nino]));
    assert_eq!(home.client.ask(command).await, ACCEPTED);
    home.again().await;
    assert_eq!(home.heard(&pipa), Vec::<String>::new());
    assert_eq!(home.client.ask(resume(&pipa)).await, ACCEPTED);
    let heard = home.until_heard(&pipa, "casa").await;
    assert_eq!(heard, ["left", "resumed", "casa"]);
}

#[tokio::test]
async fn a_removed_bot_leaves_its_channels_and_one_with_nobody_is_only_read() {
    let mut home = Home::new().await;
    let (pipa, teca) = (home.pipa.id.clone(), home.teca.id.clone());
    let festa = home.makes("Festa", &[&pipa, &teca]).await;
    home.says(&pipa, &festa, "Lembrança").await;
    for (bot, left) in [(&pipa, vec![teca.clone()]), (&teca, vec![])] {
        assert_eq!(home.client.ask(remove_bot(bot)).await, ACCEPTED);
        let state = home.client.state().await;
        assert_eq!(shown(&state, &festa).1, left);
        if !left.is_empty() {
            home.writes(&festa, "ainda aí?", &[]).await;
            home.until_heard(&teca, "Pipa: Lembrança > ainda aí?").await;
        }
    }
    let said = home.client.ask(says(&festa, "alguém?", &[])).await;
    assert_eq!(said, rejected(Why::NotFound));
    let page = home.client.page(&festa.0, None).await;
    assert_eq!(page.messages.len(), 2);
    // It can have bots again.
    let nino = home.nino.id.clone();
    let lia = makes_bot(&mut home.client, &home.space, "Lia").await;
    let command = edit(&festa, None, Some(&[&nino, &lia.id]));
    assert_eq!(home.client.ask(command).await, ACCEPTED);
    home.writes(&festa, "oi", &[]).await;
    home.until_heard(&nino, "oi").await;
    assert!(!home.tower.asked().contains(&Question::Stop(nino)));
}

// ---------- a removal ----------

/// All rows of a removed channel, whatever they are of.
const LEFT: &str = "SELECT (SELECT count(*) FROM channels WHERE gone)
    + (SELECT count(*) FROM messages WHERE channel_id NOT IN (SELECT channel_id FROM live_channels))
    + (SELECT count(*) FROM requests WHERE channel_id NOT IN (SELECT channel_id FROM live_channels))";

#[tokio::test]
async fn a_removed_channel_stops_its_bots_and_its_history_goes() {
    let mut home = Home::new().await;
    let (pipa, teca) = (home.pipa.id.clone(), home.teca.id.clone());
    let festa = home.makes("Festa", &[&pipa, &teca]).await;
    home.begins(&pipa, &festa, "Pela metade").await;
    home.says(&teca, &festa, "Inteira").await;
    let asked = home.reports(&teca, asks(&festa, "in-festa")).await;
    asked.expect("taken");
    let own = home.pipa.own.clone();
    home.says(&pipa, &own, "Fica").await;
    home.down(true);
    home.writes(&festa, "nunca chega", &[]).await;

    let at = home.client.frames.len();
    assert_eq!(home.client.ask(remove(&festa)).await, ACCEPTED);
    let events = events(&home.client, at);
    assert!(matches!(events.last(), Some(Event::ChannelRemoved(c)) if c.channel_id == festa));
    let ends = |is: &dyn Fn(&Event) -> bool| events.iter().filter(|e| is(e)).count();
    assert_eq!(ends(&|e| matches!(e, Event::BotRequestResolved(_))), 1);
    assert_eq!(ends(&|e| matches!(e, Event::MessageFailed(_))), 1);
    let read = Command::ReadMessages(ReadMessages {
        channel_id: festa.clone(),
        before: None,
    });
    assert_eq!(home.client.ask(read).await, rejected(Why::NotFound));
    let said = home.client.ask(says(&festa, "oi", &[])).await;
    assert_eq!(said, rejected(Why::NotFound));
    let late = home.reports(&teca, wrote(&festa, "Tarde demais")).await;
    assert_eq!(late, Err(Refused::Unknown));
    home.down(false);
    home.until_heard(&pipa, "left").await;
    home.until_heard(&teca, "left").await;

    // It is deleted while the service runs.
    soon(async {
        loop {
            home.world.stop().await;
            if home.world.count(LEFT) == 0 {
                return;
            }
            home.world.start().await;
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    let texts = "SELECT count(*) FROM messages";
    assert_eq!(home.world.count(texts), 1);
    assert_eq!(
        home.world
            .count("SELECT count(*) FROM pragma_foreign_key_check"),
        0
    );
    home.world.start().await;
    let mut client = home.world.client("web").await;
    assert_eq!(client.page(&own.0, None).await.messages.len(), 1);
}

/// It is deleted in pieces, and what a stopped service left goes when it runs again.
#[tokio::test]
async fn a_long_history_goes_in_pieces() {
    let mut home = Home::new().await;
    let (pipa, teca) = (home.pipa.id.clone(), home.teca.id.clone());
    let festa = home.makes("Festa", &[&pipa, &teca]).await;
    home.world.stop().await;
    let sql = rusqlite::Connection::open(home.world.path()).expect("the store");
    sql.execute(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1200)
         INSERT INTO messages (message_id, channel_id, sent_at, text, length, state, ended_seq)
         SELECT 'm' || i, ?1, '2026-12-21T07:40:00Z', 'x', 1, 'complete', 0 FROM n",
        [&festa.0],
    )
    .expect("a history");
    drop(sql);
    // No tick comes by itself.
    home.world.timing.tick = HANG * 4;
    home.world.start().await;
    let mut client = home.world.client("web").await;
    assert_eq!(client.ask(remove(&festa)).await, ACCEPTED);
    home.world.stop().await;
    assert!(home.world.count(LEFT) > 1200);
    home.world.timing.tick = Duration::from_millis(1);
    soon(async {
        let mut before = home.world.count(LEFT);
        while before > 0 {
            home.world.start().await;
            tokio::time::sleep(Duration::from_millis(5)).await;
            home.world.stop().await;
            let left = home.world.count(LEFT);
            assert!(left <= before);
            before = left;
        }
    })
    .await;
}

// ---------- one bot in two channels ----------

/// The engine runs one conversation of a bot at a time, and gives back what is for another meanwhile.
#[tokio::test]
async fn what_waits_for_one_channel_does_not_hold_back_another() {
    let mut home = Home::new().await;
    // Only what the bot does, and no time that passes, has it tried again.
    home.world.stop().await;
    home.world.timing.retry = HANG * 2;
    home.world.start().await;
    home.client = home.world.client("web").await;
    let (pipa, teca) = (home.pipa.id.clone(), home.teca.id.clone());
    let festa = home.makes("Festa", &[&pipa, &teca]).await;
    let own = home.pipa.own.clone();
    home.reports(&pipa, Report::Activity(BotActivity::Working))
        .await
        .expect("taken");
    let asked = home.reports(&pipa, asks(&own, "at-home")).await;
    asked.expect("taken");
    home.world.hand.busy_but_for(Some(own.clone()));
    home.writes(&festa, "da festa", &[&pipa]).await;
    let asked = home.client.state().await.requests[0].request_id.clone();
    let deny = answer(&asked, RequestReply::Deny);
    assert_eq!(home.client.ask(deny).await, ACCEPTED);
    home.until_heard(&pipa, "answer to at-home").await;
    home.writes(&own, "de casa", &[]).await;
    home.until_heard(&pipa, "de casa").await;

    home.world.hand.busy_but_for(None);
    home.reports(&pipa, Report::Activity(BotActivity::Done))
        .await
        .expect("taken");
    let heard = home.until_heard(&pipa, "da festa").await;
    assert_eq!(heard, ["answer to at-home", "de casa", "da festa"]);
}

/// The engine never answers for one of the bot's channels, as when its thread cannot be read. The other goes on,
/// and in the first each goes once and in order when it answers again.
#[tokio::test]
async fn a_channel_that_the_engine_never_answers_for_does_not_hold_back_another() {
    let mut home = Home::new().await;
    let (pipa, teca, own) = (
        home.pipa.id.clone(),
        home.teca.id.clone(),
        home.pipa.own.clone(),
    );
    let festa = home.makes("Festa", &[&pipa, &teca]).await;
    home.world.stop().await;
    home.world.timing.delivery = Duration::from_millis(50);
    // Nothing is handed over again unless something says so.
    home.world.timing.retry = HANG * 2;
    home.world.start().await;
    home.client = home.world.client("web").await;
    home.world.hand.hangs_in(Some(festa.clone()));
    home.writes(&festa, "um", &[&pipa]).await;
    home.writes(&festa, "dois", &[&pipa]).await;
    home.writes(&own, "de casa", &[]).await;
    assert_eq!(home.until_heard(&pipa, "de casa").await, ["de casa"]);
    home.world.hand.hangs_in(None);
    home.reports(&pipa, Report::Activity(BotActivity::Done))
        .await
        .expect("taken");
    let heard = home.until_heard(&pipa, "dois").await;
    assert_eq!(heard, ["de casa", "um", "dois"]);
}

/// The engine lets one conversation of a resumed bot go on at a time, so it gives the word of that back while
/// another waits for the owner. Their answer goes to the bot all the same.
#[tokio::test]
async fn an_answer_passes_the_word_that_the_bot_was_resumed() {
    let mut home = Home::new().await;
    home.world.stop().await;
    home.world.timing.retry = HANG * 2;
    home.world.start().await;
    home.client = home.world.client("web").await;
    let (pipa, own) = (home.pipa.id.clone(), home.pipa.own.clone());
    assert_eq!(home.client.ask(pause(&pipa)).await, ACCEPTED);
    home.world.hand.busy_but_for(Some(own.clone()));
    assert_eq!(home.client.ask(resume(&pipa)).await, ACCEPTED);
    home.reports(&pipa, asks(&own, "at-home"))
        .await
        .expect("taken");
    home.writes(&own, "de casa", &[]).await;
    let asked = home.client.state().await.requests[0].request_id.clone();
    let deny = answer(&asked, RequestReply::Deny);
    assert_eq!(home.client.ask(deny).await, ACCEPTED);
    let heard = home.until_heard(&pipa, "answer to at-home").await;
    assert_eq!(heard, ["answer to at-home"]);
    home.world.hand.busy_but_for(None);
    home.reports(&pipa, Report::Activity(BotActivity::Done))
        .await
        .expect("taken");
    let heard = home.until_heard(&pipa, "de casa").await;
    assert_eq!(heard, ["answer to at-home", "resumed", "de casa"]);
}

// ---------- a kill at any step ----------

/// What each command leaves in the store: the channel's name, how many bots it has, and what waits for them.
const HAS: &str = "SELECT count(*) * 100 + coalesce(sum((SELECT count(*) FROM channel_bots
        WHERE channel_id = live_channels.channel_id)), 0) * 10
      + (SELECT count(*) FROM deliveries WHERE body LIKE '{\"Left\":%')
    FROM live_channels WHERE name IS NOT NULL";

#[tokio::test]
async fn a_kill_at_any_step_leaves_a_channel_as_before_or_as_told() {
    use Step::{Applied, Begun, Committed, Told};
    let mut home = Home::new().await;
    let (pipa, teca, nino) = (
        home.pipa.id.clone(),
        home.teca.id.clone(),
        home.nino.id.clone(),
    );
    let festa = home.makes("Festa", &[&pipa, &teca, &nino]).await;
    home.down(true);
    let casa = home.space.clone();
    // Each with what the store holds before and after it. The three run one after the other.
    for (command, before, after) in [
        (make(&casa, "Jogos", &[&pipa, &teca]), 130, 250),
        (edit(&festa, None, Some(&[&pipa, &teca])), 250, 241),
        (remove(&festa), 241, 123),
    ] {
        let sent = envelope(command);
        for (step, done) in [
            (Begun, false),
            (Applied, false),
            (Committed, true),
            (Told, true),
        ] {
            // Each kill is of a copy, so that the next begins from the same.
            let mut killed = home.world.as_killed();
            killed.hand.down(true);
            // Its look at what is due writes too, and the gate would hold that write in place of the command's.
            killed.timing.tick = HANG * 4;
            killed.start().await;
            let mut client = killed.client("web").await;
            client.state().await;
            killed.gate.walk();
            client.send(&sent).await;
            let mut next = killed.killed_at(step, &answered(&sent)).await;
            next.hand.down(true);
            let holds = next.count(HAS);
            assert_eq!(
                holds,
                if done { after } else { before },
                "{step:?} {sent:?}"
            );
            next.start().await;
            let mut client = next.client("web").await;
            let said = client.ask_with(&sent).await;
            let took = matches!(said, Reply::ChannelMade(_)) || said == ACCEPTED || said == ALREADY;
            assert!(took, "{step:?}: {said:?}");
            next.stop().await;
            assert_eq!(next.count(HAS), after, "{step:?} {sent:?}");
            killed.gate.thaw();
        }
        // One that stood idle meanwhile answered no ping, and the service may have let it go.
        let mut client = home.world.client("web").await;
        client.ask_with(&sent).await;
        client.state().await;
    }
}

fn names(seats: &[central::engine::Seat]) -> Vec<&str> {
    let name = |seat: &'_ central::engine::Seat| seat.name.is_some();
    let named = seats.iter().filter(|seat| name(seat));
    named
        .map(|seat| seat.name.as_deref().unwrap_or_default())
        .collect()
}

/// In another folder it knows no word that was said before, the ones that waited to reach it among them. What the
/// owner wrote to it does reach it, and from then on it hears the others again.
#[tokio::test]
async fn a_bot_that_went_to_another_folder_hears_nothing_of_before() {
    let mut home = Home::new().await;
    let (pipa, teca) = (home.pipa.id.clone(), home.teca.id.clone());
    let nino = home.nino.id.clone();
    let festa = home.makes("Festa", &[&pipa, &teca]).await;
    let casa = home.makes("Casa", &[&pipa, &teca, &nino]).await;
    home.says(&teca, &festa, "antes").await;
    home.down(true);
    home.writes(&festa, "um", &[&pipa]).await;
    home.says(&teca, &festa, "ainda antes").await;
    assert_eq!(
        home.client
            .ask(edit(&casa, None, Some(&[&teca, &nino])))
            .await,
        ACCEPTED
    );
    let goes = Command::EditBot(EditBot {
        folder: Some(FolderChoice::Use(UseFolder {
            path: FolderPath("Projetos/notas".into()),
        })),
        ..crate::changing::nothing(&pipa)
    });
    assert_eq!(home.client.ask(goes).await, ACCEPTED);
    home.down(false);
    let moved = format!("moved from {:?}, left {:?}", ["Festa"], [&casa]);
    assert_eq!(home.until_heard(&pipa, "um").await, [&moved[..], "um"]);
    home.writes(&festa, "dois", &[&pipa]).await;
    home.until_heard(&pipa, "dois").await;
    home.says(&teca, &festa, "depois").await;
    home.writes(&festa, "três", &[&pipa]).await;
    let last = "Teca: depois > três";
    assert_eq!(
        home.until_heard(&pipa, last).await,
        [&moved[..], "um", "dois", last]
    );
    // The conversation is whole for the owner.
    let page = home.client.page(&festa.0, None).await;
    let texts: Vec<_> = page.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(
        texts,
        ["antes", "um", "ainda antes", "dois", "depois", "três"]
    );
}

fn goes_to_notas(bot: &BotId) -> Command {
    Command::EditBot(EditBot {
        folder: Some(FolderChoice::Use(UseFolder {
            path: FolderPath("Projetos/notas".into()),
        })),
        ..crate::changing::nothing(bot)
    })
}

/// The word that it went to another folder still waits when the owner takes it out of a channel. Then it brings
/// nothing along from there.
#[tokio::test]
async fn a_bot_that_leaves_a_channel_after_its_move_takes_nothing_of_it_along() {
    let mut home = Home::new().await;
    let (pipa, teca) = (home.pipa.id.clone(), home.teca.id.clone());
    let nino = home.nino.id.clone();
    let festa = home.makes("Festa", &[&pipa, &teca, &nino]).await;
    home.makes("Casa", &[&pipa, &teca]).await;
    home.down(true);
    assert_eq!(home.client.ask(goes_to_notas(&pipa)).await, ACCEPTED);
    let out = edit(&festa, None, Some(&[&teca, &nino]));
    assert_eq!(home.client.ask(out).await, ACCEPTED);
    home.down(false);
    let moved = format!("moved from {:?}, left {:?}", ["Casa"], [&festa]);
    home.world.hand.wait(2).await;
    let mut heard = home.heard(&pipa);
    // Either may go first, since the engine gave both back.
    heard.sort();
    assert_eq!(heard, ["left", &moved[..]]);
}

/// The engine gives the word of a move back for as long as the bot is at work in one of its channels. That it
/// left just that channel goes to it all the same: it is what ends the work.
#[tokio::test]
async fn the_word_that_a_bot_left_passes_the_one_that_it_moved() {
    let mut home = Home::new().await;
    let (pipa, teca) = (home.pipa.id.clone(), home.teca.id.clone());
    let nino = home.nino.id.clone();
    let festa = home.makes("Festa", &[&pipa, &teca, &nino]).await;
    home.world.stop().await;
    home.world.timing.retry = HANG * 2;
    home.world.start().await;
    home.client = home.world.client("web").await;
    home.world.hand.busy_but_for(Some(festa.clone()));
    assert_eq!(home.client.ask(goes_to_notas(&pipa)).await, ACCEPTED);
    let out = edit(&festa, None, Some(&[&teca, &nino]));
    assert_eq!(home.client.ask(out).await, ACCEPTED);
    assert_eq!(home.until_heard(&pipa, "left").await, ["left"]);
    home.world.hand.busy_but_for(None);
    home.reports(&pipa, Report::Activity(BotActivity::Done))
        .await
        .expect("taken");
    let moved = format!("moved from {:?}, left {:?}", [""; 0], [&festa]);
    assert_eq!(home.until_heard(&pipa, &moved).await, ["left", &moved[..]]);
}
