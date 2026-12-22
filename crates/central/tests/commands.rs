//! What the contract asks of the service for each command, over a real socket. Every client here
//! also checks, on every frame, that the contract's decoder takes it and that `seq` and
//! `position` keep their order (`support/client.rs`).

mod support;

use central::engine::{Answer, Ask, Asked, AskedQuestion, Body, Ended, Report};
use central::{Limits, Timing};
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
    for newer in [CONTRACT_VERSION, CONTRACT_VERSION + 7] {
        let mut client = world.stranger("web").await;
        let Reply::Welcome(w) = client.ask(hello(newer)).await else {
            panic!("not welcomed");
        };
        assert_eq!((w.contract_version, w.oldest_contract_version), (2, 2));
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
    let world = World::with(seed(), Limits::default(), timing).await;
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
    assert_eq!(world.count("SELECT remembered FROM clients"), 1);
}

#[tokio::test]
async fn a_known_client_is_forgotten_only_after_as_long_as_its_commands() {
    let limits = Limits {
        clients_known: 2,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    // Both only read, so neither has a command to remember.
    let web = world.stranger("web").await.hello().await;
    world.pass(HOUR);
    world.stranger("phone").await.hello().await;
    let mut third = world.stranger("third").await;
    assert_eq!(third.ask(hello(2)).await, rejected(Why::Busy));
    world.pass(HOUR);
    assert_eq!(world.stranger("web").await.hello().await, web);
    world.pass(47 * HOUR + Duration::from_secs(60));
    assert!(matches!(third.ask(hello(2)).await, Reply::Welcome(_)));
    // The one that went is the phone, which 48 hours passed for. The web came back since.
    assert_eq!(world.stranger("web").await.hello().await, web);
    let mut phone = world.stranger("phone").await;
    assert_eq!(phone.ask(hello(2)).await, rejected(Why::Busy));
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
    for blank in ["", " \n\t\u{2003}"] {
        let reply = client.ask(post("ch_bento", blank)).await;
        assert_eq!(reply, rejected(Why::Invalid));
    }
    let golden = include_str!("../../client-contract/golden/v2/cmd_post_message.json");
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
    assert!(world.hand.tries().is_empty());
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
    for token in wrong_tokens(&mut web, &mut phone, one, two).await {
        let reply = web.ask(answer(one, approve(&token))).await;
        assert_eq!(reply, rejected(Why::NotShown), "{}", token.0);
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
        for token in wrong_tokens(&mut web, &mut phone, this, other).await {
            let shown = token.0.clone();
            let reply = web.ask(answer(this, with(token))).await;
            assert_eq!(reply, rejected(Why::NotShown), "{at}: {shown}");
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
    let strange = RequestReply::Unknown(serde_json::Map::from_iter([(
        "answer".to_owned(),
        "x-later".into(),
    )]));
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

#[tokio::test]
async fn commands_of_other_versions_get_an_answer() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    let golden = |text: &str| CommandEnvelope::from_text(text).expect("golden").command;
    let cases = [
        (
            include_str!("../../client-contract/golden/v2/cmd_unknown_kind.json"),
            Why::UnknownCommand,
        ),
        (
            include_str!("../../client-contract/golden/v2/cmd_unknown_decision.json"),
            Why::UnknownCommand,
        ),
        (
            include_str!("../../client-contract/golden/v2/cmd_answer_authorization_approve.json"),
            Why::NotFound,
        ),
    ];
    for (text, why) in cases {
        assert_eq!(client.ask(golden(text)).await, rejected(why));
    }
}
