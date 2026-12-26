//! A client that drops at every point of a streamed reply and comes back ends where a client
//! that never dropped does.

use crate::support;

use central::engine::Report;
use client_contract::*;
use futures_util::StreamExt;
use support::client::*;
use support::*;

/// One step of the run: what the engine reports, or a command another client sends.
enum Act {
    Report(Report),
    Mark,
}

/// A reply in pieces, a request, a second message that fails, and a read marker.
fn script() -> Vec<Act> {
    let mut acts = vec![Act::Report(Report::Activity(BotActivity::Thinking))];
    let text = "Olá! 🌍 I ran the tests on ARM 64-bit processors.";
    let chars: Vec<char> = text.chars().collect();
    let mut offset = 0;
    for piece in chars.chunks(4) {
        let piece: String = piece.iter().collect();
        let count = piece.chars().count() as u64;
        acts.push(Act::Report(piece_of("a", offset, piece)));
        offset += count;
    }
    acts.push(Act::Report(Report::Asked(Box::new(push_request("r")))));
    acts.push(Act::Report(Report::Finished { message: key("a") }));
    acts.push(Act::Mark);
    acts.push(Act::Report(piece_of("b", 0, "Then I")));
    acts.push(Act::Report(Report::Failed { message: key("b") }));
    acts.push(Act::Report(Report::Activity(BotActivity::Error)));
    acts
}

async fn act(world: &World, other: &mut Client, act: Act) {
    match act {
        Act::Report(report) => world.report(report).await.expect("taken"),
        Act::Mark => {
            let page = other.page("ch_bento", None).await;
            let last = &page.messages.last().expect("a message").message_id;
            assert_eq!(other.ask(mark("ch_bento", last)).await, ACCEPTED);
        }
    }
}

/// Reads what a client reads when it connects, by the contract's README.
async fn catch_up(client: &mut Client) {
    client.hello().await;
    client.state().await;
    client.page("ch_bento", None).await;
}

fn same_place(a: &Client, b: &Client, at: &str) {
    let view = |c: &Client| {
        let mut held = c.held.clone();
        // What depends on the connections made, not on the space.
        held.client_id = None;
        held.commands.clear();
        held.ignored = 0;
        held.recorded()
    };
    assert!(a.held.stale.is_empty() && b.held.stale.is_empty(), "{at}");
    assert_eq!(view(a), view(b), "{at}");
}

#[tokio::test]
async fn a_client_that_drops_at_any_point_comes_back_to_the_same_state() {
    let points = script().len() + 1;
    let runs = (0..points).map(drop_at);
    futures_util::stream::iter(runs)
        .buffer_unordered(8)
        .collect::<()>()
        .await;
    println!("dropped at {points} points");
}

async fn drop_at(point: usize) {
    let world = World::new().await;
    let mut other = world.client("other").await;
    let mut steady = world.stranger("steady").await;
    catch_up(&mut steady).await;
    let mut dropping = world.stranger("dropping").await;
    catch_up(&mut dropping).await;

    let mut acts = script().into_iter();
    for done in acts.by_ref().take(point) {
        act(&world, &mut other, done).await;
    }
    // Some of what was sent was read, some not: it drops without reading on.
    if point > 0 {
        dropping.next().await.expect("the first event");
    }
    let mut held = dropping.drop_connection().await;
    // Something happens while it is gone.
    if let Some(missed) = acts.next() {
        act(&world, &mut other, missed).await;
    }
    // The page it holds may be behind: the state it reads drops it.
    held.commands.clear();
    let mut back = Client::resume(world.addr(), "dropping", held).await;
    catch_up(&mut back).await;
    steady.ask(Command::ReadState).await;
    steady.page("ch_bento", None).await;
    same_place(&steady, &back, &format!("just after point {point}"));

    for rest in acts {
        act(&world, &mut other, rest).await;
    }
    // A command each, so every event before its reply was read.
    for client in [&mut steady, &mut back] {
        client.ask(mark("ch_bento", &MessageId("m_1".into()))).await;
    }
    same_place(&steady, &back, &format!("at the end, from point {point}"));
    // What following the events led to is what a new read says.
    let mut fresh = world.stranger("fresh").await;
    catch_up(&mut fresh).await;
    same_place(&fresh, &back, &format!("a new read, from point {point}"));
}
