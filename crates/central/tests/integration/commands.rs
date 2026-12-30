//! What the contract asks of the service for each command, over a real socket. Every client here
//! also checks, on every frame, that the contract's decoder takes it and that `seq` and
//! `position` keep their order (`support/client.rs`).

use crate::support;

use central::engine::{Answer, Ask, Asked, AskedQuestion, Body, Ended, Report};
use central::{Limits, SeedChannel, Timing};
use client_contract::*;
use std::time::Duration;
use support::client::*;
use support::*;

fn id(name: &str) -> CommandId {
    CommandId(format!("{name:-<24}"))
}

fn with_id(name: &str, command: Command) -> CommandEnvelope {
    CommandEnvelope {
        command_id: id(name),
        command,
    }
}

fn hello(version: u32) -> Command {
    Command::Hello(Hello {
        contract_version: version,
    })
}

use CommandRejection as Why;

// ---------- hello ----------

#[tokio::test]
async fn a_command_before_hello_is_refused_for_good_and_hello_still_works() {
    let world = World::new().await;
    let mut client = world.stranger("web").await;
    let post = with_id("early", post("ch_bento", "hi"));
    assert_eq!(client.ask_with(&post).await, rejected(Why::HelloFirst));
    let short = CommandEnvelope {
        command_id: CommandId("short".into()),
        command: Command::ReadState,
    };
    assert_eq!(client.ask_with(&short).await, rejected(Why::HelloFirst));
    client.hello().await;
    // Only `busy` invites the same id again.
    assert_eq!(client.ask_with(&post).await, rejected(Why::HelloFirst));
    assert_eq!(client.page("ch_bento", None).await.messages.len(), 1);
}

#[tokio::test]
async fn hello_serves_version_two_and_newer_and_closes_on_an_older_one() {
    let world = World::new().await;
    for served in [2, CONTRACT_VERSION, CONTRACT_VERSION + 7] {
        let mut client = world.stranger("web").await;
        let Reply::Welcome(w) = client.ask(hello(served)).await else {
            panic!("not welcomed");
        };
        assert_eq!((w.contract_version, w.oldest_contract_version), (5, 2));
    }
    let mut old = world.stranger("old").await;
    let reply = old.ask(hello(1)).await;
    assert_eq!(reply, rejected(Why::UnsupportedVersion));
    assert_eq!(
        old.closed().await,
        Some((1008, "unsupportedVersion".into()))
    );
}

#[tokio::test]
async fn a_client_keeps_its_id_across_connections_and_restarts() {
    let mut world = World::new().await;
    let web = world.stranger("web").await.hello().await;
    let phone = world.stranger("phone").await.hello().await;
    assert_ne!(web, phone);
    assert_eq!(world.stranger("web").await.hello().await, web);
    world.stop().await;
    world.start().await;
    assert_eq!(world.stranger("web").await.hello().await, web);
}

// ---------- command ids ----------

#[tokio::test]
async fn a_command_sent_again_is_applied_once_and_says_so() {
    let mut world = World::new().await;
    // The engine takes nothing before the restart: what it took and the service had not written down when
    // it stopped would come again, and rightly.
    world.hand.down(true);
    let mut client = world.client("web").await;
    let post = with_id("post", post("ch_bento", "Once"));
    assert_eq!(client.ask_with(&post).await, ACCEPTED);
    assert_eq!(client.ask_with(&post).await, ALREADY);
    // On another connection, after a restart.
    world.stop().await;
    world.start().await;
    let mut client = world.client("web").await;
    assert_eq!(client.ask_with(&post).await, ALREADY);
    assert_eq!(client.page("ch_bento", None).await.messages.len(), 2);
    world.hand.down(false);
    assert_eq!(world.hand.wait(1).await.len(), 1);
}

#[tokio::test]
async fn an_id_used_for_another_command_is_refused_and_the_first_one_stands() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    let first = with_id("post", post("ch_bento", "One"));
    assert_eq!(client.ask_with(&first).await, ACCEPTED);
    let second = with_id("post", post("ch_bento", "Two"));
    assert_eq!(client.ask_with(&second).await, rejected(Why::IdReused));
    assert_eq!(client.ask_with(&first).await, ALREADY);
    assert_eq!(client.page("ch_bento", None).await.messages.len(), 2);
    // Ids belong to a client: another one may draw the same.
    let mut phone = world.client("phone").await;
    assert_eq!(phone.ask_with(&second).await, ACCEPTED);
}

#[tokio::test]
async fn a_rejected_command_stays_rejected_and_a_read_reads_again() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    let early = with_id("mark", mark("ch_lola", &MessageId("m_1".into())));
    assert_eq!(client.ask_with(&early).await, rejected(Why::NotFound));
    assert_eq!(client.ask_with(&early).await, rejected(Why::NotFound));

    let read = with_id("read", Command::ReadState);
    let Reply::StateRead(before) = client.ask_with(&read).await else {
        panic!("not a state");
    };
    client.ask(post("ch_bento", "Later")).await;
    let Reply::StateRead(after) = client.ask_with(&read).await else {
        panic!("not a state");
    };
    assert!(after.position.0 > before.position.0, "an old state");
}

#[tokio::test]
async fn a_short_id_is_invalid_and_not_remembered() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    let sent = |n: usize| CommandEnvelope {
        command_id: CommandId("x".repeat(n)),
        command: post("ch_bento", "hi"),
    };
    assert_eq!(client.ask_with(&sent(21)).await, rejected(Why::Invalid));
    assert_eq!(client.ask_with(&sent(21)).await, rejected(Why::Invalid));
    assert_eq!(client.ask_with(&sent(22)).await, ACCEPTED);
}

#[tokio::test]
async fn a_command_id_is_remembered_past_a_day_and_then_forgotten() {
    let timing = Timing {
        tick: Duration::from_millis(5),
        ..Timing::default()
    };
    let limits = Limits {
        hello_within: HANG,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, timing).await;
    let mut client = world.client("web").await;
    let post = with_id("post", post("ch_bento", "Once"));
    assert_eq!(client.ask_with(&post).await, ACCEPTED);
    world.pass(Duration::from_secs(25 * 3600));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(client.ask_with(&post).await, ALREADY);
    world.pass(Duration::from_secs(24 * 3600));
    soon(async {
        while client.ask_with(&post).await == ALREADY {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

fn quick_ticks() -> Timing {
    Timing {
        tick: Duration::from_millis(5),
        ..Timing::default()
    }
}

/// Long enough for the service to look at the time more than once.
async fn a_few_ticks() {
    tokio::time::sleep(Duration::from_millis(60)).await;
}

const HOUR: Duration = Duration::from_secs(3600);

#[tokio::test]
async fn setting_the_clock_ahead_makes_no_command_apply_twice() {
    let mut world = World::with(seed(), Limits::default(), quick_ticks()).await;
    let mut client = world.client("web").await;
    let post = with_id("post", post("ch_bento", "Once"));
    assert_eq!(client.ask_with(&post).await, ACCEPTED);
    world.set_ahead(49 * HOUR);
    a_few_ticks().await;
    assert_eq!(client.ask_with(&post).await, ALREADY);
    // Nor across a restart.
    world.stop().await;
    world.set_ahead(49 * HOUR);
    world.start().await;
    a_few_ticks().await;
    let mut client = world.client("web").await;
    assert_eq!(client.ask_with(&post).await, ALREADY);
    assert_eq!(client.page("ch_bento", None).await.messages.len(), 2);
}

#[tokio::test]
async fn the_time_a_command_is_remembered_adds_up_over_restarts() {
    let mut world = World::with(seed(), Limits::default(), quick_ticks()).await;
    let mut client = world.client("web").await;
    let first = with_id("first", post("ch_bento", "One"));
    assert_eq!(client.ask_with(&first).await, ACCEPTED);
    world.pass(30 * HOUR);
    world.stop().await;
    world.start().await;
    let mut client = world.client("web").await;
    a_few_ticks().await;
    assert_eq!(client.ask_with(&first).await, ALREADY);
    world.pass(19 * HOUR);
    let forgotten = async {
        while client.ask_with(&first).await == ALREADY {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    soon(forgotten).await;
}

#[tokio::test]
async fn a_client_whose_memory_is_full_still_reads_and_says_no() {
    let limits = Limits {
        commands_remembered: 2,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    world.wrote("a", 0, "Read me").await;
    world.finished("a").await;
    world.asks(push_request("one")).await;
    world.asks(push_request("two")).await;
    let mut client = world.client("web").await;
    assert_eq!(client.ask(post("ch_bento", "1")).await, ACCEPTED);
    assert_eq!(client.ask(post("ch_bento", "2")).await, ACCEPTED);
    // What could take effect twice is not taken once.
    let rename = Command::RenameBot(RenameBot {
        bot_id: bento(),
        name: text("Benny"),
    });
    let busy = rejected(Why::Busy);
    assert_eq!(client.ask(post("ch_bento", "3")).await, busy);
    assert_eq!(client.ask(rename).await, busy);
    // A refusal says what is wrong all the same.
    let nowhere = client.ask(post("ch_x", "3")).await;
    assert_eq!(nowhere, rejected(Why::NotFound));

    // On this connection and on a new one, everything is read.
    let mut again = world.client("web").await;
    for client in [&mut client, &mut again] {
        client.hello().await;
        assert_eq!(client.state().await.requests.len(), 2);
        assert_eq!(client.page("ch_bento", None).await.messages.len(), 4);
    }
    let requests = again.state().await.requests;
    let (one, two) = (&requests[0].request_id, &requests[1].request_id);
    let no = with_id("no", answer(one, RequestReply::Deny));
    assert_eq!(again.ask_with(&no).await, ACCEPTED);
    // Not remembered, so sent again it finds the request ended, and the bot hears it once.
    assert_eq!(again.ask_with(&no).await, rejected(Why::RequestEnded));
    let token = again.read_request(two).await.approval_token;
    assert_eq!(again.ask(answer(two, approve(&token))).await, ACCEPTED);
    assert_eq!(world.hand.wait(4).await.len(), 4);
    let newest = again.page("ch_bento", None).await.messages;
    let newest = &newest.last().expect("a message").message_id;
    assert_eq!(again.ask(mark("ch_bento", newest)).await, ACCEPTED);
    assert_eq!(again.state().await.channels[0].unread, 0);
}

#[tokio::test]
async fn reads_take_no_place_in_a_clients_memory() {
    let mut world = World::new().await;
    let mut client = world.client("web").await;
    for _ in 0..20 {
        client.state().await;
        client.page("ch_bento", None).await;
    }
    assert_eq!(client.ask(post("ch_bento", "one")).await, ACCEPTED);
    world.stop().await;
    assert_eq!(world.count("SELECT count(*) FROM commands"), 1);
    let remembered = "SELECT remembered FROM clients WHERE client_id = 'client_web'";
    assert_eq!(world.count(remembered), 1);
}

#[tokio::test]
async fn a_client_whose_memory_is_full_hears_busy_and_nothing_is_recorded() {
    let limits = Limits {
        commands_remembered: 2,
        ..Limits::default()
    };
    let mut world = World::with(seed(), limits, Timing::default()).await;
    let mut client = world.client("web").await;
    assert_eq!(client.ask(post("ch_bento", "a")).await, ACCEPTED);
    assert_eq!(client.ask(post("ch_bento", "b")).await, ACCEPTED);
    let full = with_id("full", post("ch_bento", "c"));
    assert_eq!(client.ask_with(&full).await, rejected(Why::Busy));
    world.stop().await;
    assert_eq!(world.count("SELECT count(*) FROM messages"), 3);
    world.limits.commands_remembered = 100;
    world.start().await;
    // `busy` was not recorded, so the same envelope is applied now, once.
    let mut client = world.client("web").await;
    assert_eq!(client.ask_with(&full).await, ACCEPTED);
    assert_eq!(client.ask_with(&full).await, ALREADY);
}

// ---------- posting ----------

#[tokio::test]
async fn a_post_reaches_every_client_before_its_reply_and_the_bots_of_the_channel() {
    let mut seed = seed();
    seed.channels[1].bots = vec![bento(), lola()];
    let world = World::with(seed, Limits::default(), Timing::default()).await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let post = with_id("post", post("ch_lola", "Hello, both"));
    assert_eq!(web.ask_with(&post).await, ACCEPTED);
    let created = |e: &Event| match e {
        Event::MessageCreated(m) => Some(m.message.clone()),
        _ => None,
    };
    let own = web.frames.iter().find_map(|f| match f {
        ServiceFrame::Event(e) => created(&e.event),
        _ => None,
    });
    let own = own.expect("the event before the reply");
    assert_eq!(own.command_id, Some(id("post")));
    assert_eq!(own.text.as_str(), "Hello, both");
    assert_eq!(own.state, MessageState::Complete);
    assert_eq!(phone.event(created).await, own);
    let preview = phone.event(|e| match e {
        Event::ChannelPreviewChanged(p) => Some(p.clone()),
        _ => None,
    });
    assert_eq!(preview.await.preview.message_id, own.message_id);
    let mut told: Vec<_> = world.hand.wait(2).await.into_iter().collect();
    told.sort_by(|a, b| a.bot.0.cmp(&b.bot.0));
    assert_eq!([&told[0].bot, &told[1].bot], [&bento(), &lola()]);
    for delivery in told {
        let Body::Message { message, text, .. } = delivery.body else {
            panic!("not a message");
        };
        assert_eq!(
            (message, text.as_str()),
            (own.message_id.clone(), "Hello, both")
        );
    }
}

#[tokio::test]
async fn a_post_that_says_nothing_or_names_nothing_held_is_refused() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    assert_eq!(
        client.ask(post("ch_x", "hi")).await,
        rejected(Why::NotFound)
    );
    // The contract's own list of what is blank, in a post and in a name.
    let cases = include_str!("../../../client-contract/cases.json");
    let cases: serde_json::Value = serde_json::from_str(cases).expect("json");
    let (mut blank, mut said) = (0, 0);
    for case in cases["blank"].as_array().expect("cases") {
        let body = case["text"].as_str().expect("a text");
        let rename = Command::RenameBot(RenameBot {
            bot_id: lola(),
            name: text(body),
        });
        let expected = match case["blank"].as_bool().expect("a verdict") {
            true => (rejected(Why::Invalid), &mut blank),
            false => (ACCEPTED, &mut said),
        };
        assert_eq!(
            client.ask(post("ch_lola", body)).await,
            expected.0,
            "{case}"
        );
        assert_eq!(client.ask(rename).await, expected.0, "{case}");
        *expected.1 += 1;
    }
    assert!(blank >= 10 && said >= 10, "{blank} blank, {said} not");
    world.hand.wait(said).await;
    let golden = include_str!("../../../client-contract/golden/v2/cmd_post_message.json");
    let mut envelope = CommandEnvelope::from_text(golden).expect("golden");
    let Command::PostMessage(with_file) = &mut envelope.command else {
        panic!("not a post");
    };
    assert!(!with_file.attachments.is_empty());
    with_file.channel_id = ch("ch_bento");
    // Nothing was uploaded, so the attachment names nothing the service holds.
    let reply = client.ask(envelope.command).await;
    assert_eq!(reply, rejected(Why::NotFound));
    assert_eq!(client.page("ch_bento", None).await.messages.len(), 1);
    assert_eq!(world.hand.taken().len(), said);
}

#[tokio::test]
async fn an_owner_ahead_of_a_bot_by_too_much_hears_busy() {
    let limits = Limits {
        deliveries_waiting: 2,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    world.hand.down(true);
    let mut client = world.client("web").await;
    assert_eq!(client.ask(post("ch_bento", "1")).await, ACCEPTED);
    assert_eq!(client.ask(post("ch_bento", "2")).await, ACCEPTED);
    assert_eq!(client.ask(post("ch_bento", "3")).await, rejected(Why::Busy));
    // Another bot's queue is its own.
    assert_eq!(client.ask(post("ch_lola", "3")).await, ACCEPTED);
}

// ---------- reading ----------

#[tokio::test]
async fn pages_walk_back_through_the_whole_history_without_a_hole() {
    // A last page that is short, and one that is full with nothing older.
    for count in [2 * bounds::PAGE_MAX + 3, 2 * bounds::PAGE_MAX] {
        walk_back(count).await;
    }
}

async fn walk_back(count: usize) {
    let mut seed = seed();
    seed.channels[0].history = (0..count)
        .map(|n| a_message(&format!("m_{n}"), None, &format!("{n}")))
        .collect();
    let world = World::with(seed, Limits::default(), Timing::default()).await;
    let mut client = world.client("web").await;
    let mut seen: Vec<String> = vec![];
    let mut before = None;
    loop {
        let page = client.page("ch_bento", before.as_ref()).await;
        assert!(!page.messages.is_empty(), "an empty page was promised");
        let texts = page.messages.iter().map(|m| m.text.as_str().to_owned());
        seen.splice(..0, texts);
        before = page.messages.first().map(|m| m.message_id.clone());
        // What arrives meanwhile moves no older page.
        client.ask(post("ch_bento", "new")).await;
        if !page.has_older {
            break;
        }
    }
    let all: Vec<String> = (0..count).map(|n| n.to_string()).collect();
    assert_eq!(seen, all);

    let read = |channel: &str, before: &str| {
        Command::ReadMessages(ReadMessages {
            channel_id: ch(channel),
            before: Some(MessageId(before.into())),
        })
    };
    let not_found = rejected(Why::NotFound);
    assert_eq!(client.ask(read("ch_x", "m_1")).await, not_found);
    assert_eq!(client.ask(read("ch_bento", "m_x")).await, not_found);
    assert_eq!(client.ask(read("ch_lola", "m_1")).await, not_found);
}

// ---------- read markers ----------

#[tokio::test]
async fn a_marker_moves_only_forward_and_every_client_hears_of_it() {
    let world = World::new().await;
    for n in ["a", "b", "c"] {
        world.wrote(n, 0, n).await;
        world.finished(n).await;
    }
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let page = web.page("ch_bento", None).await;
    let ids: Vec<_> = page.messages.iter().map(|m| m.message_id.clone()).collect();
    let unread = |s: &StateRead| {
        let c = &s.channels[0];
        (c.unread, c.read_up_to.clone())
    };
    assert_eq!(unread(&web.state().await), (3, Some(ids[0].clone())));

    assert_eq!(web.ask(mark("ch_bento", &ids[2])).await, ACCEPTED);
    let changed = |e: &Event| match e {
        Event::UnreadChanged(u) => Some((u.unread, u.read_up_to.clone())),
        _ => None,
    };
    assert_eq!(phone.event(changed).await, (1, Some(ids[2].clone())));

    let position = web.state().await.position.0;
    for behind in [&ids[2], &ids[1]] {
        assert_eq!(web.ask(mark("ch_bento", behind)).await, ACCEPTED);
    }
    let after = web.state().await;
    assert_eq!(unread(&after), (1, Some(ids[2].clone())));
    assert_eq!(after.position.0, position, "an event for no change");
    assert_eq!(
        web.ask(mark("ch_x", &ids[2])).await,
        rejected(Why::NotFound)
    );
    let nothing = MessageId("m_x".into());
    assert_eq!(
        web.ask(mark("ch_bento", &nothing)).await,
        rejected(Why::NotFound)
    );
}

#[tokio::test]
async fn a_message_marked_read_while_it_is_written_never_counts() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    world.wrote("a", 0, "Half").await;
    let page = client.page("ch_bento", None).await;
    assert_eq!(client.state().await.channels[0].unread, 0);
    let last = &page.messages.last().expect("a message").message_id;
    assert_eq!(client.ask(mark("ch_bento", last)).await, ACCEPTED);
    world.finished("a").await;
    assert_eq!(client.state().await.channels[0].unread, 0);
}

// ---------- bots ----------

#[tokio::test]
async fn a_new_name_reaches_every_client_and_the_same_one_nobody() {
    let world = World::new().await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let rename = |bot: &str, name: &str| {
        Command::RenameBot(RenameBot {
            bot_id: BotId(bot.into()),
            name: text(name),
        })
    };
    assert_eq!(web.ask(rename("bot_bento", "Benny")).await, ACCEPTED);
    let changed = phone.event(|e| match e {
        Event::BotChanged(b) => Some(b.bot.clone()),
        _ => None,
    });
    let changed = changed.await;
    assert_eq!(changed.name.as_str(), "Benny");
    assert_eq!(changed.role, a_bot("b", "b", BotActivity::Idle).role);
    let before = web.state().await;
    assert_eq!(before.bots[0], changed);
    assert_eq!(web.ask(rename("bot_bento", "Benny")).await, ACCEPTED);
    assert_eq!(web.state().await.position, before.position);
    assert_eq!(
        web.ask(rename("bot_bento", " ")).await,
        rejected(Why::Invalid)
    );
    assert_eq!(web.ask(rename("bot_x", "X")).await, rejected(Why::NotFound));
}

// ---------- requests ----------

#[tokio::test]
async fn an_approval_needs_the_token_of_a_read_this_client_made_of_this_request() {
    let world = World::new().await;
    world.asks(push_request("one")).await;
    world.asks(push_request("two")).await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let state = web.state().await;
    let (one, two) = (&state.requests[0].request_id, &state.requests[1].request_id);
    let read = web.read_request(one).await;
    assert_eq!(read.request.summary, state.requests[0].summary);
    assert_eq!(read.request.machine.as_str(), "torre");
    let wrong = wrong_tokens(&mut web, &mut phone, one, two).await;
    for (i, token) in wrong.into_iter().enumerate() {
        let reply = web.ask(answer(one, approve(&token))).await;
        assert_eq!(reply, rejected(Why::NotShown), "wrong token {i}");
    }
    // A later read does not end an earlier one's token.
    let again = web.read_request(one).await.approval_token;
    assert_ne!(again, read.approval_token);
    let reply = web.ask(answer(one, approve(&read.approval_token))).await;
    assert_eq!(reply, ACCEPTED);
    assert_eq!(
        answer_in(&world.hand.wait(1).await[0]),
        ("one".into(), Answer::ApproveOnce)
    );
}

/// Every token that is not one of `web`'s for the request `one`: another client's, another
/// request's, made up, and its own cut short or longer.
async fn wrong_tokens(
    web: &mut Client,
    phone: &mut Client,
    one: &BotRequestId,
    two: &BotRequestId,
) -> Vec<ApprovalToken> {
    let own = web.read_request(one).await.approval_token.0;
    assert_eq!(own.len(), 64);
    let mut tokens = vec![
        phone.read_request(one).await.approval_token.0,
        web.read_request(two).await.approval_token.0,
        "x".repeat(22),
        "A".repeat(64),
        format!("{own}AAAA"),
    ];
    tokens.extend([22, 24, 32, 60, 63].map(|n| own[..n].to_owned()));
    tokens.into_iter().map(ApprovalToken).collect()
}

#[tokio::test]
async fn every_answer_that_lets_a_bot_go_on_needs_such_a_token() {
    let world = World::new().await;
    for name in ["one", "two"] {
        let asked = Asked {
            approvals: vec![Approval::ApproveForSession],
            ..push_request(name)
        };
        world.asks(asked).await;
    }
    world.asks(questions("three")).await;
    world.asks(questions("four")).await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let requests = web.state().await.requests;
    let session =
        |approval_token| RequestReply::ApproveForSession(SessionApproval { approval_token });
    let labels = QuestionReply {
        chosen: list(vec![text("bug")]),
        own_words: None,
    };
    let nothing = QuestionReply {
        chosen: list(vec![]),
        own_words: None,
    };
    let replies = |approval_token| {
        RequestReply::Reply(Replies {
            approval_token,
            replies: list(vec![labels.clone(), nothing.clone()]),
        })
    };
    let ways: [(usize, &dyn Fn(ApprovalToken) -> RequestReply); 2] = [(0, &session), (2, &replies)];
    for (at, with) in ways {
        let (this, other) = (&requests[at].request_id, &requests[at + 1].request_id);
        let wrong = wrong_tokens(&mut web, &mut phone, this, other).await;
        for (i, token) in wrong.into_iter().enumerate() {
            let reply = web.ask(answer(this, with(token))).await;
            assert_eq!(reply, rejected(Why::NotShown), "{at}: wrong token {i}");
        }
        let token = web.read_request(this).await.approval_token;
        assert_eq!(web.ask(answer(this, with(token))).await, ACCEPTED);
    }
    assert_eq!(world.hand.wait(2).await.len(), 2);
}

#[tokio::test]
async fn the_state_reads_no_request_whole() {
    let mut world = World::new().await;
    world.asks(push_request("one")).await;
    let mut web = world.client("web").await;
    let before = web.state().await.requests;
    world.stop().await;
    let sql = rusqlite::Connection::open(world.path()).expect("the store");
    let spoilt = sql.execute("UPDATE requests SET request = 'not a request'", []);
    assert_eq!(spoilt, Ok(1));
    drop(sql);
    world.start().await;
    let mut web = world.client("web").await;
    assert_eq!(web.state().await.requests, before);
}

#[tokio::test]
async fn a_token_outlives_a_restart() {
    let mut world = World::new().await;
    world.asks(push_request("one")).await;
    let mut web = world.client("web").await;
    let request = web.state().await.requests[0].request_id.clone();
    let token = web.read_request(&request).await.approval_token;
    world.stop().await;
    world.start().await;
    let mut web = world.client("web").await;
    let reply = web.ask(answer(&request, approve(&token))).await;
    assert_eq!(reply, ACCEPTED);
}

#[tokio::test]
async fn an_answer_is_refused_for_the_first_reason_that_holds() {
    let world = World::new().await;
    world.asks(push_request("one")).await;
    let mut web = world.client("web").await;
    let one = web.state().await.requests[0].request_id.clone();
    let bad = ApprovalToken("x".repeat(22));
    let unknown = BotRequestId("req_x".into());
    let session = RequestReply::ApproveForSession(SessionApproval {
        approval_token: bad.clone(),
    });
    let strange = RequestReply::Unknown(UnknownMember(serde_json::Map::from_iter([(
        "answer".to_owned(),
        "x-later".into(),
    )])));
    // Unknown request, then not offered before not shown, then not shown.
    let cases = [
        (&unknown, RequestReply::Deny, Why::NotFound),
        (&one, strange.clone(), Why::UnknownCommand),
        (&one, session, Why::NotOffered),
        (&one, RequestReply::Dismiss, Why::NotOffered),
        (&one, approve(&bad), Why::NotShown),
    ];
    for (request, reply, why) in cases {
        assert_eq!(web.ask(answer(request, reply)).await, rejected(why));
    }
    assert_eq!(web.ask(answer(&one, RequestReply::Deny)).await, ACCEPTED);
    // Ended comes before everything else about the request.
    for reply in [strange, RequestReply::Dismiss, approve(&bad)] {
        let ended = rejected(Why::RequestEnded);
        assert_eq!(web.ask(answer(&one, reply)).await, ended);
    }
    let read = Command::ReadRequest(ReadRequest {
        request_id: one.clone(),
    });
    assert_eq!(web.ask(read).await, rejected(Why::RequestEnded));
    let read = Command::ReadRequest(ReadRequest {
        request_id: unknown,
    });
    assert_eq!(web.ask(read).await, rejected(Why::NotFound));
    assert_eq!(world.hand.wait(1).await.len(), 1);
}

#[tokio::test]
async fn two_clients_answer_at_once_and_one_answer_stands_for_everyone() {
    let world = World::new().await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let mut watcher = world.client("watcher").await;
    for round in 0..40 {
        world.asks(push_request(&format!("ask-{round}"))).await;
        let request = web.state().await.requests[0].request_id.clone();
        let token = web.read_request(&request).await.approval_token;
        let yes = envelope(answer(&request, approve(&token)));
        let no = envelope(answer(&request, RequestReply::Deny));
        // Both wait at the core before it serves either.
        world.gate.freeze();
        if round % 2 == 0 {
            web.send(&yes).await;
            phone.send(&no).await;
        } else {
            phone.send(&no).await;
            web.send(&yes).await;
        }
        world.gate.thaw();
        let (from_web, from_phone) = (
            web.reply_to(&yes.command_id).await,
            phone.reply_to(&no.command_id).await,
        );
        let ended = rejected(Why::RequestEnded);
        let resolved = |e: &Event| match e {
            Event::BotRequestResolved(r) => Some(r.clone()),
            _ => None,
        };
        let seen = watcher.event(resolved).await;
        let (winner, said, told) = if from_web == ACCEPTED {
            assert_eq!(from_phone, ended);
            (&web, RequestAnswer::ApproveOnce, Answer::ApproveOnce)
        } else {
            assert_eq!((from_web, from_phone), (ended, ACCEPTED));
            (&phone, RequestAnswer::Deny, Answer::Deny)
        };
        assert_eq!(seen.request_id, request);
        assert_eq!(
            seen.resolution,
            Resolution::Client(ClientAnswer {
                client_id: ClientId(winner.held.client_id.clone().expect("welcomed")),
                answer: said,
            })
        );
        let deliveries = world.hand.wait(round + 1).await;
        assert_eq!(deliveries.len(), round + 1, "the bot heard two answers");
        assert_eq!(
            answer_in(&deliveries[round]),
            (format!("ask-{round}"), told)
        );
    }
    assert!(web.state().await.requests.is_empty());
}

fn questions(name: &str) -> Asked {
    let question = |header: &str, labels: &[&str], multiple, own_words, required| AskedQuestion {
        header: header.into(),
        prompt: "?".into(),
        options: labels.iter().map(|l| ((*l).into(), "".into())).collect(),
        multiple,
        own_words,
        required,
    };
    Asked {
        ask: Ask::Questions(vec![
            question("Labels", &["bug", "mobile"], true, false, true),
            question("One", &["a", "b"], false, true, false),
        ]),
        approvals: vec![Approval::Reply],
        refusals: vec![Refusal::Dismiss, Refusal::DenyWithNote],
        ..push_request(name)
    }
}

#[tokio::test]
async fn replies_to_questions_must_fit_the_questions() {
    let world = World::new().await;
    world.asks(questions("q")).await;
    let mut web = world.client("web").await;
    let request = web.state().await.requests[0].request_id.clone();
    let token = web.read_request(&request).await.approval_token;
    let one = |chosen: &[&str], own: Option<&str>| QuestionReply {
        chosen: list(chosen.iter().map(|c| text(c)).collect()),
        own_words: own.map(text),
    };
    let reply = |replies: Vec<QuestionReply>| {
        answer(
            &request,
            RequestReply::Reply(Replies {
                approval_token: token.clone(),
                replies: list(replies),
            }),
        )
    };
    let bad = [
        vec![one(&["bug"], None)],
        vec![one(&[], None), one(&[], None)],
        vec![one(&[], Some("\u{85}\u{feff}")), one(&[], None)],
        vec![one(&["bug", "bug"], None), one(&[], None)],
        vec![one(&["desktop"], None), one(&[], None)],
        vec![one(&["bug"], Some("no words here")), one(&[], None)],
        vec![one(&["bug"], None), one(&["a", "b"], None)],
        vec![one(&["bug"], None), one(&[], None), one(&[], None)],
    ];
    for replies in bad {
        let shown = format!("{replies:?}");
        assert_eq!(
            web.ask(reply(replies)).await,
            rejected(Why::Invalid),
            "{shown}"
        );
    }
    let good = vec![one(&["mobile", "bug"], None), one(&[], Some("neither"))];
    assert_eq!(web.ask(reply(good.clone())).await, ACCEPTED);
    let told = answer_in(&world.hand.wait(1).await[0]);
    assert_eq!(told, ("q".into(), Answer::Reply(good)));
}

#[tokio::test]
async fn a_request_that_ends_without_a_client_says_how_and_takes_no_answer() {
    let world = World::new().await;
    let mut web = world.client("web").await;
    let ways = [
        (
            Ended::Answered(RequestAnswer::Deny),
            Resolution::Engine(EngineAnswer {
                answer: RequestAnswer::Deny,
            }),
        ),
        (Ended::Expired, Resolution::Expired),
        (Ended::Withdrawn, Resolution::Withdrawn),
        (Ended::TaskCancelled, Resolution::TaskCancelled),
    ];
    for (n, (how, resolution)) in ways.into_iter().enumerate() {
        let name = format!("ask-{n}");
        world.asks(push_request(&name)).await;
        let request = web.state().await.requests[0].request_id.clone();
        let ended = Report::RequestEnded {
            request: key(&name),
            how,
        };
        world.report(ended).await.expect("taken");
        let seen = web.event(|e| match e {
            Event::BotRequestResolved(r) => Some(r.resolution.clone()),
            _ => None,
        });
        assert_eq!(seen.await, resolution);
        assert_eq!(
            web.ask(answer(&request, RequestReply::Deny)).await,
            rejected(Why::RequestEnded)
        );
    }
    assert!(world.hand.tries().is_empty(), "the bot was told");
}

#[tokio::test]
async fn a_note_reaches_the_bot_with_the_refusal() {
    let world = World::new().await;
    world.asks(questions("q")).await;
    let mut web = world.client("web").await;
    let request = web.state().await.requests[0].request_id.clone();
    let note = RequestReply::DenyWithNote(DenialNote {
        note: text("Ask Lola first"),
    });
    assert_eq!(web.ask(answer(&request, note)).await, ACCEPTED);
    let told = answer_in(&world.hand.wait(1).await[0]);
    assert_eq!(told.1, Answer::DenyWithNote("Ask Lola first".into()));
}

// ---------- the requests that ended ----------

#[tokio::test]
async fn an_ended_request_is_read_back_at_its_place_after_a_restart() {
    let limits = Limits {
        page_ended_requests: 2,
        ..Limits::default()
    };
    let mut world = World::with(seed(), limits, Timing::default()).await;
    let mut web = world.client("web").await;
    // One before the first message, two after one being written, one that waits.
    let elsewhere = Asked {
        channel: ch("ch_lola"),
        ..push_request("lola")
    };
    let report = Report::Asked(Box::new(elsewhere));
    let asked = world.reports().report(&lola(), report).await;
    asked.expect("taken");
    world.wrote("a", 0, "Looking").await;
    let mut summaries = vec![];
    for name in ["one", "two", "three"] {
        world.pass(Duration::from_secs(1));
        world.asks(push_request(name)).await;
        let opened = web.event(|e| match e {
            Event::BotRequestOpened(o) if o.request.channel_id == ch("ch_bento") => {
                Some(o.request.clone())
            }
            _ => None,
        });
        summaries.push(opened.await);
        world.wrote("a", 7 + summaries.len() as u64 - 1, ".").await;
    }
    world.asks(questions("four")).await;
    let page = web.page("ch_bento", None).await;
    let last = page.messages.last().expect("a message").message_id.clone();
    for summary in &summaries {
        assert_eq!(summary.kind, Some(RequestKind::RunCommand));
        let after = Some(last.clone());
        assert_eq!(summary.place, Some(RequestPlace { after }));
    }
    // They end in another order than they were asked in.
    let no = answer(&summaries[2].request_id, RequestReply::Deny);
    assert_eq!(web.ask(no).await, ACCEPTED);
    for (name, how) in [("one", Ended::Expired), ("two", Ended::Withdrawn)] {
        let ended = Report::RequestEnded {
            request: key(name),
            how,
        };
        world.report(ended).await.expect("taken");
    }
    let lolas = web.state().await.requests[0].clone();
    assert_eq!(lolas.place, Some(RequestPlace { after: None }));
    let no = answer(&lolas.request_id, RequestReply::Deny);
    assert_eq!(web.ask(no).await, ACCEPTED);

    drop(web);
    world.stop().await;
    world.start().await;
    let mut web = world.client("web").await;
    let newest = web.ended("ch_bento", None).await;
    let of = |page: &EndedRequestsRead| -> Vec<RequestSummary> {
        page.requests.iter().map(|r| r.request.clone()).collect()
    };
    assert_eq!(
        (of(&newest), newest.has_older),
        (summaries[1..].to_vec(), true)
    );
    assert_eq!(newest.requests[0].resolution, Resolution::Withdrawn);
    assert!(matches!(
        newest.requests[1].resolution,
        Resolution::Client(_)
    ));
    let older = web.ended("ch_bento", Some(&summaries[1].request_id)).await;
    assert_eq!(
        (of(&older), older.has_older),
        (summaries[..1].to_vec(), false)
    );
    assert_eq!(older.requests[0].resolution, Resolution::Expired);
    let state = web.state().await;
    assert_eq!(state.requests.len(), 1, "the one that waits");
    assert_eq!(state.requests[0].kind, Some(RequestKind::Questions));

    let before = |request: &BotRequestId| {
        Command::ReadEndedRequests(ReadEndedRequests {
            channel_id: ch("ch_bento"),
            before: Some(request.clone()),
        })
    };
    // Another channel's request, and one of no one.
    for request in [&lolas.request_id, &BotRequestId("req_x".into())] {
        assert_eq!(web.ask(before(request)).await, rejected(Why::NotFound));
    }
    let nowhere = Command::ReadEndedRequests(ReadEndedRequests {
        channel_id: ch("ch_x"),
        before: None,
    });
    assert_eq!(web.ask(nowhere).await, rejected(Why::NotFound));
}

// ---------- the ping ----------

#[tokio::test]
async fn a_ping_is_answered_and_leaves_nothing_behind() {
    let mut world = World::new().await;
    let mut web = world.stranger("web").await;
    let early = web.ask(Command::Ping).await;
    assert_eq!(early, rejected(Why::HelloFirst));
    web.hello().await;
    let position = web.state().await.position;
    let same = with_id("ping", Command::Ping);
    for _ in 0..3 {
        assert_eq!(web.ask_with(&same).await, ACCEPTED);
    }
    assert_eq!(web.state().await.position, position);
    drop(web);
    world.stop().await;
    // The one before `hello` is remembered as every command refused then is.
    assert_eq!(world.count("SELECT count(*) FROM commands"), 0);
}

// ---------- the notice after time away ----------

#[tokio::test]
async fn the_owner_is_told_once_what_happened_while_every_client_was_away() {
    let world = World::new().await;
    let mut web = world.client("web").await;
    assert_eq!(web.state().await.away, None);
    let left = web.drop_connection().await;
    drop(left);
    world.gone().await;
    let since = support::timestamp(&world);
    for (n, end) in [("a", true), ("b", true), ("c", false)] {
        world.wrote(n, 0, n).await;
        if end {
            world.finished(n).await;
        } else {
            let failed = Report::Failed { message: key(n) };
            world.report(failed).await.expect("taken");
        }
    }
    world.asks(push_request("r")).await;

    // Back too soon: nothing to say yet.
    world.pass(Duration::from_secs(60));
    let mut web = world.client("web").await;
    assert_eq!(web.state().await.away, None);
    drop(web);
    world.gone().await;
    let since_again = support::timestamp(&world);
    assert_ne!(since, since_again);

    world.wrote("d", 0, "d").await;
    world.finished("d").await;
    world.asks(push_request("s")).await;
    world.pass(Duration::from_secs(31 * 60));
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let notice = web.state().await.away.expect("a notice");
    assert_eq!(notice.since, since_again);
    assert!(!notice.dismissed);
    let counts: Vec<_> = notice
        .counts
        .iter()
        .map(|c| (c.kind.clone(), c.count))
        .collect();
    assert_eq!(counts, [(AwayKind::Messages, 1), (AwayKind::Requests, 1)]);

    let dismiss = |since: &Timestamp| {
        Command::DismissAway(DismissAway {
            since: since.clone(),
        })
    };
    assert_eq!(web.ask(dismiss(&since)).await, ALREADY, "another notice");
    assert!(!web.state().await.away.expect("still there").dismissed);
    assert_eq!(web.ask(dismiss(&since_again)).await, ACCEPTED);
    let dismissed = phone.event(|e| match e {
        Event::AwayDismissed(a) => Some(a.since.clone()),
        _ => None,
    });
    assert_eq!(dismissed.await, since_again);
    assert!(phone.state().await.away.expect("still there").dismissed);
    assert_eq!(phone.ask(dismiss(&since_again)).await, ALREADY);
}

// ---------- what this version does not know ----------

/// What a client of version 2 leans on is all still there: it reads the same commands' replies,
/// and the heading it shows is still the service's.
#[tokio::test]
async fn a_version_two_client_is_served_as_before() {
    let world = World::new().await;
    let mut old = world.stranger("old").await;
    assert!(matches!(old.ask(hello(2)).await, Reply::Welcome(_)));
    world.asks(push_request("push")).await;
    let state = old.state().await;
    assert_eq!(state.requests[0].title.as_str(), "May I run this command?");
    let read = old.read_request(&state.requests[0].request_id).await;
    assert_eq!(read.request.title.as_str(), "May I run this command?");
    let yes = answer(&read.request.request_id, approve(&read.approval_token));
    assert_eq!(old.ask(yes).await, ACCEPTED);
    assert_eq!(old.ask(post("ch_bento", "hi")).await, ACCEPTED);
}

/// A service with no computer to ask, as the program is today, says that it speaks version 5 and lists
/// nothing that a client could make of a bot. Every command that takes an ability gets `notOffered`, as the contract
/// says of one that is not listed, on a connection that stays.
#[tokio::test]
async fn a_service_with_no_computer_offers_nothing_of_version_five() {
    let world = World::new().await;
    let mut client = world.stranger("new").await;
    let Reply::Welcome(w) = client.ask(hello(5)).await else {
        panic!("not welcomed");
    };
    assert_eq!(w.contract_version, 5);
    let state = client.state().await;
    // The owner's pictures need no computer.
    assert_eq!(state.abilities, Some(list(vec![Ability::Attachments])));
    assert_eq!(state.computer, None);
    assert_eq!(state.had_bots, Some(true));
    let before = client.state().await.position;
    let commands = commands_added_by(5, 17);
    for command in commands {
        let shown = format!("{command:?}");
        let said = match command {
            // No bot of this service was ever removed: the newest page is there, and empty.
            Command::ReadRemovedBotNotices(ReadRemovedBotNotices { before: None }) => {
                Reply::RemovedBotNoticesRead(RemovedBotNoticesRead {
                    position: before,
                    notices: List::default(),
                    has_older: false,
                })
            }
            // These take no ability, and name what this space does not have.
            Command::NoticeBots(_)
            | Command::ReadFolderNotices(_)
            | Command::ReadRemovedBotNotices(_) => rejected(Why::NotFound),
            _ => rejected(Why::NotOffered),
        };
        assert_eq!(client.ask(command).await, said, "{shown}");
    }
    assert_eq!(client.state().await.position, before);
}

/// A service without an updater speaks version 5. A device whose client is built from 6 hears so, reads a state
/// with no update and no ability to make one, and has an answer to every command of it, on a connection that
/// stays.
#[tokio::test]
async fn a_client_of_version_six_hears_that_nothing_of_it_works() {
    let world = World::new().await;
    let mut client = world.stranger("new").await;
    let Reply::Welcome(w) = client.ask(hello(6)).await else {
        panic!("not welcomed");
    };
    assert_eq!(w.contract_version, 5);
    let state = client.state().await;
    assert_eq!(state.update, None);
    let abilities = state.abilities.expect("abilities");
    assert!(!abilities.contains(&Ability::Updates));
    let commands = commands_added_by(6, 4);
    for command in commands {
        let shown = format!("{command:?}");
        let refused = client.ask(command).await;
        assert_eq!(refused, rejected(Why::UnknownCommand), "{shown}");
    }
    assert_eq!(client.state().await.position, state.position);
}

/// A service that keeps no tasks lists no such ability, and speaks no newer version for a client built from 7.
/// Every command about a task gets `notOffered`, with the same id again too, and the connection stays.
#[tokio::test]
async fn a_client_of_version_seven_hears_that_no_task_is_offered() {
    let world = World::new().await;
    let mut client = world.stranger("new").await;
    let Reply::Welcome(w) = client.ask(hello(7)).await else {
        panic!("not welcomed");
    };
    assert_eq!(w.contract_version, 5);
    let state = client.state().await;
    let abilities = state.abilities.expect("abilities");
    assert!(!abilities.contains(&Ability::Tasks));
    let commands = commands_added_by(7, 3);
    for (n, command) in commands.into_iter().enumerate() {
        let shown = format!("{command:?}");
        let envelope = with_id(&format!("task{n}"), command);
        for _ in 0..2 {
            let refused = client.ask_with(&envelope).await;
            assert_eq!(refused, rejected(Why::NotOffered), "{shown}");
        }
    }
    assert_eq!(client.state().await.position, state.position);
}

/// A service that keeps no routines lists no such ability, and speaks no newer version for a client built from 8.
/// Every command about a routine gets `notOffered`, with the same id again too, and the connection stays.
#[tokio::test]
async fn a_client_of_version_eight_hears_that_no_routine_is_offered() {
    let world = World::new().await;
    let mut client = world.stranger("new").await;
    let Reply::Welcome(w) = client.ask(hello(8)).await else {
        panic!("not welcomed");
    };
    assert_eq!(w.contract_version, 5);
    let state = client.state().await;
    let abilities = state.abilities.expect("abilities");
    assert!(!abilities.contains(&Ability::Routines));
    let commands = commands_added_by(8, 9);
    for (n, command) in commands.into_iter().enumerate() {
        let shown = format!("{command:?}");
        let envelope = with_id(&format!("routine{n}"), command);
        for _ in 0..2 {
            let refused = client.ask_with(&envelope).await;
            assert_eq!(refused, rejected(Why::NotOffered), "{shown}");
        }
    }
    assert_eq!(client.state().await.position, state.position);
}

fn post_to(channel: &str, to: Vec<BotId>) -> Command {
    let Command::PostMessage(message) = post(channel, "hi") else {
        panic!("not a message");
    };
    Command::PostMessage(PostMessage {
        to: Some(list(to)),
        ..message
    })
}

#[tokio::test]
async fn a_message_goes_to_the_bots_it_names_and_to_all_when_it_names_none() {
    let mut seed = seed();
    seed.channels.push(SeedChannel {
        channel_id: ch("ch_both"),
        name: Some(text("Release")),
        bots: vec![lola(), bento()],
        history: vec![],
        read_up_to: None,
    });
    let world = World::with(seed, Limits::default(), Timing::default()).await;
    let mut client = world.client("web").await;
    let got = |taken: &[central::engine::Delivery]| -> Vec<BotId> {
        let mut bots: Vec<_> = taken.iter().map(|d| d.bot.clone()).collect();
        bots.sort_by(|a, b| a.0.cmp(&b.0));
        bots
    };
    assert_eq!(client.ask(post_to("ch_both", vec![lola()])).await, ACCEPTED);
    assert_eq!(got(&world.hand.wait(1).await), [lola()]);
    assert_eq!(client.ask(post_to("ch_both", vec![])).await, ACCEPTED);
    let taken = world.hand.wait(3).await;
    assert_eq!(got(&taken[1..]), [bento(), lola()]);
    for to in [vec![lola(), lola()], vec![BotId("bot_max".into())]] {
        let refused = client.ask(post_to("ch_both", to)).await;
        assert_eq!(refused, rejected(Why::Invalid));
    }
    let not_there = client.ask(post_to("ch_bento", vec![lola()])).await;
    assert_eq!(not_there, rejected(Why::Invalid));
    assert_eq!(world.hand.taken().len(), 3);
}

#[tokio::test]
async fn an_owner_ahead_of_a_paused_bot_by_too_much_hears_that_its_messages_wait() {
    let limits = Limits {
        deliveries_waiting: 1,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    world.hand.down(true);
    let paused = Report::Activity(BotActivity::Paused);
    world.report(paused).await.expect("taken");
    let mut client = world.client("web").await;
    assert_eq!(client.ask(post("ch_bento", "1")).await, ACCEPTED);
    let again = envelope(post("ch_bento", "2"));
    assert_eq!(client.ask_with(&again).await, rejected(Why::WaitingFull));
    // The same id stays refused, once there is room too.
    world.hand.down(false);
    world.hand.wait(1).await;
    assert_eq!(client.ask_with(&again).await, rejected(Why::WaitingFull));
}

#[tokio::test]
async fn commands_of_other_versions_get_an_answer() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    let golden = |text: &str| CommandEnvelope::from_text(text).expect("golden").command;
    let cases = [
        (
            include_str!("../../../client-contract/golden/v2/cmd_unknown_kind.json"),
            Why::UnknownCommand,
        ),
        (
            include_str!("../../../client-contract/golden/v2/cmd_unknown_decision.json"),
            Why::UnknownCommand,
        ),
        (
            include_str!(
                "../../../client-contract/golden/v2/cmd_answer_authorization_approve.json"
            ),
            Why::NotFound,
        ),
    ];
    for (text, why) in cases {
        assert_eq!(client.ask(golden(text)).await, rejected(why));
    }
}
