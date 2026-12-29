//! The contract's recorded material against the running service, over a real socket: every
//! sequence in `sequences/`, every command in `must-reject/`, and every recorded command.
//!
//! A sequence was written by hand, with a service that is not this one. So the test does three
//! things. It makes the same things happen in the space (`before`). It stands between the service
//! and the client as a network that loses and repeats what the recording lost and repeated. And
//! it compares each frame of the service with the recorded one, member by member: ids, tokens and
//! numbers through a map that must stay one to one, everything else as it is. Where the two
//! differ, the difference is in the sequence's `differs` list with its reason and the value this
//! service gives there, and the test fails when one is missing from it, is another value, or is
//! no longer there. At the end, the client's state must be the
//! recorded one.

use crate::support;

use central::computer::State;
use central::engine::{Asked, Ended, Refused, Report};
use central::updater::OrderAnswer;
use central::{Limits, SERVED_VERSION, Seed, SeedChannel, Timing, UPDATES_VERSION};
use client_contract::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Duration;
use support::client::*;
use support::computer::Tower;
use support::device::{Machine, key_of, paired};
use support::held::Held;
use support::updater::{Desk, offer};
use support::*;
use tokio_tungstenite::tungstenite::Message as Ws;
use tokio_tungstenite::tungstenite::protocol::frame::Frame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::{Data, OpCode};

fn contract() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../client-contract")
}

fn read_json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).expect("json")
}

fn files(folder: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(contract().join(folder))
        .expect("the folder")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    files.sort();
    files
}

fn stem(path: &Path) -> String {
    let stem = path.file_stem().expect("a name");
    stem.to_string_lossy().into_owned()
}

// ---------- the recorded names and the service's ----------

/// The members that name something the service chose, by what they name.
fn names(key: &str) -> Option<&'static str> {
    Some(match key {
        "messageId" | "lastMessageId" | "readUpTo" | "upTo" | "after" => "message",
        "before" => "cursor",
        "requestId" => "request",
        "clientId" | "clientIds" | "addedBy" => "client",
        "linkId" | "openLinkId" => "link",
        "code" => "code",
        "botId" => "bot",
        "channelId" => "channel",
        "spaceId" => "space",
        "approvalToken" => "token",
        "since" => "since",
        "runId" => "run",
        "offerId" => "offer",
        "noticeId" => "notice",
        "versionId" | "version" => "version",
        "seq" | "position" => "seq",
        _ => return None,
    })
}

/// Which recorded name is which name of the service, one to one, for each kind of name.
#[derive(Default)]
struct Names(BTreeMap<(&'static str, String), String>);

impl Names {
    fn is(&mut self, kind: &'static str, recorded: &str, actual: &str) -> bool {
        let key = (kind, recorded.to_owned());
        if let Some(known) = self.0.get(&key) {
            return known == actual;
        }
        if self.0.iter().any(|((k, _), a)| *k == kind && a == actual) {
            return false;
        }
        self.0.insert(key, actual.to_owned());
        let number = |s: &str| s.parse::<u64>().expect("a number");
        let mut order: Vec<(u64, u64)> = self
            .0
            .iter()
            .filter(|((k, _), _)| *k == "seq")
            .map(|((_, r), a)| (number(r), number(a)))
            .collect();
        order.sort_unstable();
        order.windows(2).all(|pair| pair[0].1 < pair[1].1)
    }

    fn actual(&self, kind: &'static str, recorded: &str) -> String {
        // The `before` of a page names a message, a request or a bot.
        if kind == "cursor" {
            if recorded.starts_with("bot_") {
                return self.actual("bot", recorded);
            }
            let request = ("request", recorded.to_owned());
            return match self.0.get(&request) {
                Some(actual) => actual.clone(),
                None => self.actual("message", recorded),
            };
        }
        let known = self.0.get(&(kind, recorded.to_owned())).cloned();
        // The seed gives a bot and a channel the recorded name.
        if ["bot", "channel"].contains(&kind) {
            return known.unwrap_or(recorded.to_owned());
        }
        known.unwrap_or_else(|| panic!("no {kind} known as {recorded}"))
    }

    /// A recorded value with the service's names in it.
    fn translate(&self, value: &Value) -> Value {
        match value {
            Value::Object(members) => members
                .iter()
                .map(|(key, value)| {
                    let value = match (names(key), value) {
                        (Some(kind), Value::String(name)) => self.actual(kind, name).into(),
                        (None, Value::Object(links)) if key == "links" => self.links(links),
                        (None, Value::Object(bots)) if key == "bots" => self.keyed("bot", bots),
                        (None, Value::Object(channels)) if key == "channels" => {
                            self.keyed("channel", channels)
                        }
                        (None, Value::Object(made)) if key == "made" => self.made(made),
                        _ => self.translate(value),
                    };
                    (key.clone(), value)
                })
                .collect(),
            Value::Array(items) => items.iter().map(|v| self.translate(v)).collect(),
            other => other.clone(),
        }
    }

    /// Members under the names of things.
    fn keyed(&self, kind: &'static str, recorded: &serde_json::Map<String, Value>) -> Value {
        let member =
            |(id, value): (&String, &Value)| (self.actual(kind, id), self.translate(value));
        recorded.iter().map(member).collect()
    }

    /// The bot and the channel that each command made.
    fn made(&self, recorded: &serde_json::Map<String, Value>) -> Value {
        let made = |(command, made): (&String, &Value)| {
            let (bot, channel) = made
                .as_str()
                .and_then(|made| made.split_once(' '))
                .expect("two ids");
            let made = [self.actual("bot", bot), self.actual("channel", channel)];
            (command.clone(), Value::from(made.join(" ")))
        };
        recorded.iter().map(made).collect()
    }

    /// How each link ended, by its id: `used` says by whom.
    fn links(&self, recorded: &serde_json::Map<String, Value>) -> Value {
        let link = |(id, how): (&String, &Value)| {
            let how = how.as_str().expect("a word");
            let how = match how.strip_prefix("used ") {
                Some(client) => format!("used {}", self.actual("client", client)),
                None => how.to_owned(),
            };
            (self.actual("link", id), Value::from(how))
        };
        recorded.iter().map(link).collect()
    }

    /// A value of the service with the recorded names in it, where the recording has one.
    fn back(&self, value: &Value) -> Value {
        let named = |kind: &'static str, actual: &str| {
            let mut known = self.0.iter();
            let found = known.find(|((k, _), a)| *k == kind && *a == actual);
            found.map(|((_, recorded), _)| recorded.clone())
        };
        match value {
            Value::Object(members) => members
                .iter()
                .map(|(key, value)| {
                    let value = match (names(key), value) {
                        (Some(kind), Value::String(name)) => {
                            named(kind, name).unwrap_or(name.clone()).into()
                        }
                        _ => self.back(value),
                    };
                    (key.clone(), value)
                })
                .collect(),
            Value::Array(items) => items.iter().map(|v| self.back(v)).collect(),
            other => other.clone(),
        }
    }

    /// Compares a recorded value with the service's, and lists the places where they differ with
    /// what the service has there: null where it has nothing.
    fn compare(&mut self, at: &str, recorded: &Value, actual: &Value, differ: &mut Differences) {
        // The test plays the updates by the recorded clock, so their times are the recorded ones.
        let by_the_clock = at.contains("/update");
        match (recorded, actual) {
            (Value::Object(r), Value::Object(a)) => {
                let keys: BTreeSet<&String> = r.keys().chain(a.keys()).collect();
                for key in keys {
                    let place = format!("{at}/{key}");
                    let (r, a) = (r.get(key), a.get(key));
                    let same = match (r, a) {
                        // When something happened: each service has its own clock, and the
                        // contract's decoder checked the shape.
                        (Some(_), Some(_))
                            if !by_the_clock && ["at", "sentAt", "openedAt"].contains(&&**key) =>
                        {
                            true
                        }
                        (Some(Value::String(r)), Some(Value::String(a))) => match names(key) {
                            Some("since") if by_the_clock && r != a => false,
                            Some(kind) => self.is(kind, r, a),
                            None => r == a,
                        },
                        (Some(r), Some(a)) => {
                            self.compare(&place, r, a, differ);
                            true
                        }
                        _ => false,
                    };
                    if !same {
                        let member = json!({ key: a });
                        differ.push((place, self.back(&member)[key].clone()));
                    }
                }
            }
            (Value::Array(r), Value::Array(a)) => {
                let most = r.len().max(a.len());
                // Two pages end at the same message, and two lists of removed bots at the one removed last. Any
                // other two lists start at the same item.
                let ends = at.ends_with("/messages") || at.ends_with("/removedBots");
                let item = |list: &[Value], n: usize| {
                    let missing = if ends { most - list.len() } else { 0 };
                    n.checked_sub(missing).and_then(|n| list.get(n).cloned())
                };
                for n in 0..most {
                    let place = format!("{at}/{n}");
                    match (item(r, n), item(a, n)) {
                        (Some(Value::String(r)), Some(Value::String(a)))
                            if at.ends_with("/clientIds") && self.is("client", &r, &a) => {}
                        (Some(Value::String(r)), Some(Value::String(a)))
                            if at.ends_with("/botIds") && self.is("bot", &r, &a) => {}
                        (Some(r), Some(a)) => self.compare(&place, &r, &a, differ),
                        (_, a) => differ.push((place, self.back(&a.unwrap_or(Value::Null)))),
                    }
                }
            }
            (r, a) if r == a => {}
            (_, a) => differ.push((at.to_owned(), self.back(a))),
        }
    }
}

/// Where the service's frames differ from the recorded ones, and what it has there.
type Differences = Vec<(String, Value)>;

// ---------- one run ----------

struct Run {
    name: String,
    world: World,
    client: Option<Client>,
    phone: Option<Client>,
    names: Names,
    /// What the client that the network serves holds.
    held: Held,
    /// The service's frames that reached that client, by the recorded `seq`.
    events: BTreeMap<String, ServiceFrame>,
    /// Replies the service sent that the recording has later.
    early: VecDeque<ServiceFrame>,
    /// What happened to the client, in the form of the contract's sequences.
    steps: Vec<Value>,
    differ: Differences,
    lost: Vec<String>,
    /// The updater the service asks.
    desk: Option<Desk>,
    /// The other devices of a run of updates, by their names.
    others: BTreeMap<&'static str, Client>,
    /// The place of the step in the recording.
    at: usize,
    /// The devices of `device_chain`, by their keys. The first is the client's own.
    devices: BTreeMap<&'static str, Machine>,
}

/// How a recorded frame reaches the client.
enum Arrives {
    /// The service sends it.
    Sent,
    /// The network repeats a frame that arrived before.
    Again,
    /// This service never sends such a frame. The client gets the recorded one, under the `seq`
    /// of an event the network lost.
    Instead(u64),
}

fn kind_of(frame: &ServiceFrame) -> String {
    let value = serde_json::to_value(frame).expect("json");
    let of = |part: &str| value[part]["type"].as_str().map(str::to_owned);
    of("event").or(of("reply")).expect("a type")
}

impl Run {
    fn client(&mut self) -> &mut Client {
        self.client.as_mut().expect("connected")
    }

    /// Loses the next event, which is of this type, and gives its `seq`.
    async fn lose(&mut self, kind: &str) -> u64 {
        let frame = self.client().next().await.expect("a frame");
        assert_eq!(kind_of(&frame), kind, "{}", self.name);
        self.lost.push(kind.to_owned());
        match frame {
            ServiceFrame::Event(e) => e.seq.0,
            ServiceFrame::Reply(_) => panic!("a reply"),
        }
    }

    /// The service's next frame of the recorded one's kind. An event of another kind is one the
    /// recording does not have: the network loses it.
    async fn sent(&mut self, recorded: &ServiceFrame) -> ServiceFrame {
        let same = |frame: &ServiceFrame| match (frame, recorded) {
            (ServiceFrame::Event(_), ServiceFrame::Event(_)) => kind_of(frame) == kind_of(recorded),
            (ServiceFrame::Reply(a), ServiceFrame::Reply(r)) => a.command_id == r.command_id,
            _ => false,
        };
        if let Some(at) = self.early.iter().position(same) {
            return self.early.remove(at).expect("held");
        }
        loop {
            let frame = self.client().next().await.expect("a frame");
            if same(&frame) {
                return frame;
            }
            match frame {
                ServiceFrame::Reply(_) => self.early.push_back(frame),
                // It sends what a command caused before the reply, and the recording after it.
                ServiceFrame::Event(_) if self.name == "device_chain" => {
                    self.early.push_back(frame);
                }
                ServiceFrame::Event(_) => self.lost.push(kind_of(&frame)),
            }
        }
    }

    async fn phone(&mut self) -> &mut Client {
        if self.phone.is_none() {
            self.phone = Some(self.world.client("phone").await);
        }
        self.phone.as_mut().expect("connected")
    }

    /// A token the service made for the phone's read of the open request.
    async fn phones_token(&mut self) -> (BotRequestId, ApprovalToken) {
        let phone = self.phone().await;
        let request = phone.state().await.requests[0].request_id.clone();
        let token = phone.read_request(&request).await.approval_token;
        (request, token)
    }

    async fn asks_and_ends(&self, name: &str, how: Ended) {
        self.world.asks(push_request(name)).await;
        let ended = Report::RequestEnded {
            request: key(name),
            how,
        };
        self.world.report(ended).await.expect("taken");
    }

    /// A device gets in by a code, and calls itself `shown`.
    async fn let_in(&mut self, device: &'static str, code: &str, shown: &str) {
        let body = json!({ "code": code, "name": shown, "key": key_of(device) });
        let addr = self.world.addr();
        let answer = support::device::post(addr, "/pair", "", &body.to_string()).await;
        self.devices.insert(device, paired(&answer, device));
    }

    /// The code of a link this device makes.
    async fn link_of(&self, device: &str) -> String {
        let mut client = self.devices[device].client(self.world.addr()).await;
        match client.ask(Command::MakeDeviceLink).await {
            Reply::DeviceLinkMade(made) => made.code.0,
            other => panic!("no link: {other:?}"),
        }
    }

    /// The time before `device_chain`: three devices came in, and one was not used since September.
    async fn chain_begins(&mut self) {
        const MINUTE: i64 = 60_000;
        const DAY: i64 = 24 * 60 * MINUTE;
        let now = self.world.now.clone();
        let at = |before: i64| now.store(START - before, std::sync::atomic::Ordering::SeqCst);
        self.world.stop().await;
        at(111 * DAY + 45 * MINUTE);
        self.world.start().await;
        let (_call, code) = support::device::Call::pair(&self.world.socket()).await;
        self.let_in("web", &code, "Firefox on Linux").await;
        at(111 * DAY + 35 * MINUTE);
        let code = self.link_of("web").await;
        self.let_in("desktop", &code, "Chrome on Windows").await;
        at(110 * DAY - 75 * MINUTE);
        let code = self.link_of("desktop").await;
        self.let_in("reader", &code, "Firefox on Android").await;
        let mut client = self.devices["web"].client(self.world.addr()).await;
        for device in ["desktop", "reader"] {
            let client_id = self.devices[device].id.clone();
            let notice = Command::NoticeDevice(NoticeDevice { client_id });
            assert_eq!(client.ask(notice).await, ACCEPTED);
        }
        drop(client);
        self.world.gone().await;
        for (before, device) in [
            (90 * DAY + 65 * MINUTE, "desktop"),
            (60 * DAY, "web"),
            (60 * DAY, "reader"),
            (75 * MINUTE, "reader"),
            (5 * MINUTE, "web"),
        ] {
            at(before);
            let refused = self.devices[device].refused(self.world.addr()).await;
            assert_eq!(refused, None, "{device}");
        }
        at(0);
    }

    fn desk(&self) -> &Desk {
        self.desk.as_ref().expect("an updater")
    }

    /// It is this time of the day of the recorded updates.
    fn clock(&self, time: &str) {
        self.world
            .now
            .store(millis_at(time), std::sync::atomic::Ordering::SeqCst);
    }

    /// It is half a minute before.
    fn clock_before(&self, time: &str) {
        let at = millis_at(time) - 30_000;
        self.world
            .now
            .store(at, std::sync::atomic::Ordering::SeqCst);
    }

    fn other(&mut self, name: &str) -> &mut Client {
        self.others.get_mut(name).expect("connected")
    }

    async fn come(&mut self, name: &'static str) {
        let client = self.world.client(name).await;
        self.others.insert(name, client);
    }

    /// Another device looks half a minute before `at`, when the updater finds this.
    async fn looks(&mut self, name: &str, at: &str, found: central::updater::Offer) {
        self.clock_before(at);
        let looked = self.other(name).ask(Command::LookForUpdate).await;
        assert_eq!(looked, ACCEPTED);
        self.clock(at);
        self.desk().found(Some(found));
        self.other(name)
            .until(|update| update.phase == UpdatePhase::Idle)
            .await;
    }

    /// Another device starts the offer there is.
    async fn starts(&mut self, name: &str) {
        let offer = self.other(name).update().await.offer.expect("an offer");
        let start = Command::StartUpdate(StartUpdate {
            offer_id: offer.offer_id,
        });
        assert_eq!(self.other(name).ask(start).await, ACCEPTED);
    }

    /// Another device leaves the update that is under way. The updater takes the order half a minute before
    /// `at`, and says then that it did.
    async fn leaves(&mut self, name: &str, at: &str) {
        self.clock_before(at);
        let run = self.other(name).update().await.run.expect("an update");
        let leave = envelope(Command::LeaveUpdate(LeaveUpdate { run_id: run.run_id }));
        let given = self.desk().orders().len();
        self.desk().is_quick(false);
        self.other(name).send(&leave).await;
        self.desk().until_ordered(given + 1).await;
        self.desk().answers(OrderAnswer::Taken);
        let left = self.other(name).reply_to(&leave.command_id).await;
        assert_eq!(left, ACCEPTED);
        self.clock(at);
        self.ends_the_leave();
    }

    /// The updater did what the last order asks, which is to leave.
    fn ends_the_leave(&self) {
        let leave = self.desk().orders().last().expect("given").number;
        self.desk().leaves(Some(leave));
        self.desk().is_quick(true);
    }

    /// The updater goes on to a phase, and the service hears it.
    async fn reaches(&mut self, name: &str, phase: UpdatePhase) {
        self.desk().goes(phase.clone());
        self.other(name).until(|update| update.phase == phase).await;
    }

    /// The time before a run of updates: what the first state it reads tells of.
    async fn updates_begin(&mut self) {
        self.world.stop().await;
        device::authorise(&self.world.path(), &["tablet"]);
        let sql = rusqlite::Connection::open(self.world.path()).expect("the store");
        for (device, name) in [
            ("client_web", "Chrome on Linux"),
            ("client_phone", "Chrome on Android"),
            ("client_tablet", "Safari on iPad"),
        ] {
            sql.execute(
                "UPDATE devices SET name = ?2 WHERE client_id = ?1",
                [device, name],
            )
            .expect("named");
        }
        drop(sql);
        self.clock("14:00");
        self.desk().idles();
        self.world.start().await;
        for name in ["web", "phone", "tablet"] {
            self.come(name).await;
        }
        let name = self.name.clone();
        match name.as_str() {
            "update_changes_while_away" => {
                self.desk().says(|state| state.offer = None);
                let phone = self.other("phone");
                phone.until(|update| update.offer.is_none()).await;
                self.activity(bento(), BotActivity::Working).await;
            }
            "update_goes_back" => {
                let mut twice = offer("28");
                twice.failures = 2;
                self.looks("phone", "14:01", twice).await;
                self.clock("14:02");
                self.starts("web").await;
                self.clock("14:05");
                self.reaches("web", UpdatePhase::Building).await;
            }
            "update_at_the_computer" => {
                self.looks("phone", "14:01", offer("28")).await;
                self.clock("14:02");
                self.reaches("phone", UpdatePhase::Fetching).await;
                self.clock("14:05");
                self.reaches("phone", UpdatePhase::Building).await;
            }
            _ => self.looks("phone", "14:01", offer("28")).await,
        }
        self.others.remove("web");
    }

    /// Makes happen what the recording of an update has happen before this step.
    async fn before_of_an_update(&mut self, step: &str) {
        let name = self.name.clone();
        match (name.as_str(), step) {
            ("update_at_the_computer", "send leave-1") => {
                self.clock("14:06");
                self.desk().is_quick(false);
            }
            ("update_at_the_computer", "receive 1801") => {
                self.desk().until_ordered(2).await;
                self.desk().answers(OrderAnswer::Taken);
            }
            ("update_at_the_computer", "receive 1802") => {
                self.clock("14:07");
                self.ends_the_leave();
            }
            ("update_at_the_computer", "send look-1") => self.clock("14:20"),
            ("update_at_the_computer", "receive 1804") => {
                self.clock("14:21");
                let mut elsewhere = offer("29");
                elsewhere.needs_computer = Some(NeedsComputer::HistoryChanged);
                self.desk().found(Some(elsewhere));
            }

            ("update_changes_while_away", "send look-1") => {
                self.clock("14:00");
                self.world.pass(Duration::from_secs(40));
            }
            ("update_changes_while_away", "receive 1302") => {
                self.clock("14:01");
                self.desk().found(Some(offer("28")));
            }
            ("update_changes_while_away", "send start-1") => self.clock("14:02"),
            ("update_changes_while_away", "receive 1304") => {
                self.clock("14:05");
                self.desk().goes(UpdatePhase::Building);
            }
            ("update_changes_while_away", "receive 1305") => {
                self.clock("14:10");
                self.desk().goes(UpdatePhase::Changing);
            }
            ("update_changes_while_away", "connect") if self.held.position.is_some() => {
                self.world.stop().await;
                self.clock("14:12");
                self.desk().updated();
                self.world.start().await;
                self.activity(bento(), BotActivity::Idle).await;
            }

            ("update_fails_and_nothing_changed", "send start-1")
                if self.held.commands.len() == 2 =>
            {
                self.clock("14:02");
            }
            ("update_fails_and_nothing_changed", "connect") if self.held.position.is_some() => {
                self.clock("14:05");
                self.reaches("phone", UpdatePhase::Building).await;
            }
            ("update_fails_and_nothing_changed", "receive 1403") => {
                self.clock("14:20");
                self.desk().fails(UpdateProblem::CannotBuild);
            }
            ("update_fails_and_nothing_changed", "send start-2") => self.clock("14:21"),
            ("update_fails_and_nothing_changed", "send leave-1") => {
                self.clock("14:22");
                self.desk().is_quick(false);
            }
            // It takes the order, and needs a minute to end what it does.
            ("update_fails_and_nothing_changed", "receive 1405") => {
                let given = self.desk().orders().len();
                self.desk().until_ordered(given.max(4)).await;
                self.desk().answers(OrderAnswer::Taken);
            }
            ("update_fails_and_nothing_changed", "receive 1406") => {
                self.clock("14:23");
                self.ends_the_leave();
            }
            ("update_fails_and_nothing_changed", "send start-3") => self.clock("14:24"),

            ("update_goes_back", "send leave-1") => {
                self.clock("14:10");
                self.desk().is_quick(false);
            }
            ("update_goes_back", "receive 1501") => {
                self.desk().until_ordered(3).await;
                self.desk().goes(UpdatePhase::Changing);
                self.desk().reads();
                self.desk().is_quick(true);
            }
            ("update_goes_back", "connect") if self.held.position.is_some() => {
                self.world.stop().await;
                self.clock("14:14");
                self.desk().goes_back();
                self.world.start().await;
                // Something happens while the client is away.
                self.activity(bento(), BotActivity::Working).await;
                self.activity(bento(), BotActivity::Idle).await;
                self.come("tablet").await;
            }
            ("update_goes_back", "receive 1504") => {
                self.looks("tablet", "14:30", offer("29")).await;
                self.lose("updateChanged").await;
                self.lose("updateChanged").await;
                self.clock("14:31");
                self.starts("tablet").await;
            }
            ("update_goes_back", "receive 1505") => {
                self.leaves("tablet", "14:32").await;
                self.lose("updateChanged").await;
            }

            ("update_offer_gone", "send start-1") => {
                self.clock("14:03");
                self.desk().found(Some(offer("29")));
            }
            ("update_offer_gone", "send start-2") => self.clock("14:04"),

            ("update_two_devices", "send start-1") => {
                self.clock("14:02");
                self.starts("phone").await;
            }
            ("update_two_devices", "receive 1603") => {
                self.leaves("phone", "14:04").await;
                self.lose("updateChanged").await;
            }
            ("update_two_devices", "send start-2") => self.clock("14:05"),
            ("update_two_devices", "receive 1605") => {
                self.leaves("tablet", "14:07").await;
                self.lose("updateChanged").await;
            }
            ("update_two_devices", "receive 1606") => {
                self.clock("14:08");
                self.starts("phone").await;
            }
            ("update_two_devices", "receive 1607") => {
                self.clock("14:09");
                self.desk().fails(UpdateProblem::NetworkLost);
            }
            ("update_two_devices", "receive 1608") => {
                self.clock("14:10");
                self.starts("tablet").await;
            }
            _ => {}
        }
    }

    async fn activity(&self, bot: BotId, activity: BotActivity) {
        let report = Report::Activity(activity);
        let reports = self.world.reports();
        soon(reports.report(&bot, report)).await.expect("taken");
    }

    /// Makes happen in the space what the recording has happen before this step.
    async fn before(&mut self, step: &str) -> Arrives {
        let name = self.name.clone();
        if is_of_updates(&name) {
            self.before_of_an_update(step).await;
            return Arrives::Sent;
        }
        match (name.as_str(), step) {
            ("reconnect_mid_stream", "send page-1") => {
                self.world.wrote("m_2", 0, "Running").await;
                self.world.wrote("m_2", 7, " the tests").await;
            }
            ("reconnect_mid_stream", "receive 103") => {
                self.activity(bento(), BotActivity::Writing).await;
            }
            ("reconnect_mid_stream", "receive 104") if self.events.contains_key("104") => {
                return Arrives::Again;
            }
            ("reconnect_mid_stream", "receive 104") => {
                self.world.wrote("m_2", 17, " on ARM").await;
            }
            ("reconnect_mid_stream", "connect") if !self.events.is_empty() => {
                self.world.gone().await;
                self.world.wrote("m_2", 24, " 64-bit").await;
                self.world.asks(push_request("req_run")).await;
                self.activity(bento(), BotActivity::AwaitingApproval).await;
                self.world.pass(Duration::from_secs(8 * 3600));
            }
            ("reconnect_mid_stream", "connect") => {
                self.activity(bento(), BotActivity::Working).await;
            }
            ("reconnect_mid_stream", "receive 108") => {
                self.world.wrote("m_2", 31, " processors.").await;
            }
            ("reconnect_mid_stream", "receive 109") => self.world.finished("m_2").await,
            ("reconnect_mid_stream", "send answer-1") => {
                let (request, token) = self.phones_token().await;
                let yes = answer(&request, approve(&token));
                assert_eq!(self.phone().await.ask(yes).await, ACCEPTED);
            }
            // The service is busy: this connection has as many commands waiting as it may.
            ("reconnect_mid_stream", "send mark-1") if !self.world.gate.is_frozen() => {
                self.world.gate.freeze();
                for _ in 0..self.world.limits.commands_in_flight {
                    let filler = envelope(mark("ch_x", &MessageId("m_x".into())));
                    self.client().send(&filler).await;
                }
            }
            ("reconnect_mid_stream", "send mark-1") => {
                self.world.gate.thaw();
                let mut left = self.world.limits.commands_in_flight;
                while left > 0 {
                    match self.client().next().await.expect("a frame") {
                        ServiceFrame::Reply(r) => {
                            assert_eq!(r.reply, rejected(CommandRejection::NotFound));
                            left -= 1;
                        }
                        event => panic!("not a filler's reply: {event:?}"),
                    }
                }
            }
            ("reconnect_mid_stream", "receive 115") => {
                self.activity(lola(), BotActivity::Thinking).await;
            }
            ("reconnect_mid_stream", "send state-3") => {
                self.activity(bento(), BotActivity::Idle).await;
            }
            ("reconnect_mid_stream", "receive 117") => {
                self.activity(lola(), BotActivity::Done).await;
            }

            ("lost_piece", "connect") => {
                self.world.wrote("m_2", 0, "Running").await;
                self.activity(bento(), BotActivity::Writing).await;
            }
            ("lost_piece", "receive 201") => self.world.wrote("m_2", 7, " the").await,
            ("lost_piece", "receive 203") => {
                self.world.wrote("m_2", 11, " tests").await;
                self.lose("messageAppended").await;
                self.world.wrote("m_2", 17, " on ARM").await;
            }
            ("lost_piece", "send page-2") => self.world.wrote("m_2", 24, " 64-bit").await,
            // A piece the service holds already causes no event here.
            ("lost_piece", "receive 205") => {
                self.world.wrote("m_2", 17, " on ARM").await;
                self.activity(bento(), BotActivity::Working).await;
                return Arrives::Instead(self.lose("botActivityChanged").await);
            }
            ("lost_piece", "receive 206") => self.world.finished("m_2").await,
            // Nor does an end after the end.
            ("lost_piece", "receive 207") => {
                let again = Report::Finished {
                    message: key("m_2"),
                };
                assert_eq!(self.world.report(again).await, Err(Refused::Ended));
                return Arrives::Instead(self.lose("channelPreviewChanged").await);
            }
            ("lost_piece", "receive 208") => {
                let failed = Report::Failed {
                    message: key("m_2"),
                };
                assert_eq!(self.world.report(failed).await, Err(Refused::Ended));
                return Arrives::Instead(self.lose("unreadChanged").await);
            }

            // A bot of a channel this client does not look at fills the space, in one report.
            ("failed_message", "connect") if self.events.is_empty() => {
                self.world.stop().await;
                let holds = std::fs::metadata(self.world.path()).expect("the store");
                self.world.limits.stored_bytes = holds.len() + (24 << 10);
                self.world.start().await;
                self.activity(bento(), BotActivity::Working).await;
            }
            ("failed_message", "receive 501") => self.world.wrote("m_2", 0, "Running").await,
            ("failed_message", "receive 502") => {
                let long = Report::Wrote {
                    channel: ch("ch_lola"),
                    message: key("long"),
                    offset: 0,
                    text: "x".repeat(bounds::MESSAGE_TEXT_MAX).as_str().into(),
                };
                let reports = self.world.reports();
                soon(reports.report(&lola(), long)).await.expect("taken");
            }
            ("failed_message", "receive 503") => {
                let more = piece_of("m_2", 7, " the tests");
                assert_eq!(self.world.report(more).await, Err(Refused::Full));
            }
            ("failed_message", "receive 506") => {
                let whole = Report::Finished {
                    message: key("long"),
                };
                let reports = self.world.reports();
                soon(reports.report(&lola(), whole)).await.expect("taken");
                let page = self.phone().await.page("ch_lola", None).await;
                let long = &page.messages[0].message_id.0;
                assert!(self.names.is("message", "m_long", long));
                self.phone = None;
                self.activity(bento(), BotActivity::Error).await;
            }
            // The log lets its oldest event go at each new one, once it holds 10,000. Here the
            // large one is the oldest, and the log is that long.
            ("failed_message", "connect") => {
                self.world.stop().await;
                let moved = rusqlite::Connection::open(self.world.path()).and_then(|sql| {
                    sql.execute(
                        "UPDATE events SET seq = (SELECT seq FROM space) + 1 - 10000
                         WHERE length(event) > 16384",
                        [],
                    )
                });
                assert_eq!(moved.expect("moved"), 1);
                self.world.start().await;
            }
            ("failed_message", "receive 507") => {
                self.activity(bento(), BotActivity::Idle).await;
            }

            ("request_place", "connect") if self.events.is_empty() => {
                self.asks_and_ends("req_old", Ended::Expired).await;
                self.world.pass(Duration::from_secs(60));
            }
            ("request_place", "receive 601") => {
                self.world.asks(push_request("req_run")).await;
                self.world.pass(Duration::from_secs(60));
            }
            ("request_place", "receive 602") => {
                self.world.asks(push_request("req_push")).await;
            }
            ("request_place", "receive 603") => {
                let withdrawn = Report::RequestEnded {
                    request: key("req_push"),
                    how: Ended::Withdrawn,
                };
                self.world.report(withdrawn).await.expect("taken");
            }
            ("request_place", "receive 604") => {
                let post = CommandEnvelope {
                    command_id: CommandId("post-2-7c1e44b09a2d4f63".into()),
                    command: post("ch_bento", "Go ahead"),
                };
                assert_eq!(self.phone().await.ask_with(&post).await, ACCEPTED);
            }
            ("request_place", "receive 606") => {
                let (request, token) = self.phones_token().await;
                let yes = answer(&request, approve(&token));
                assert_eq!(self.phone().await.ask(yes).await, ACCEPTED);
            }

            ("ended_older_than_page", "connect") => {
                self.asks_and_ends("oldest", Ended::Expired).await;
                for name in ["req_earliest", "req_early"] {
                    self.world.pass(Duration::from_secs(60));
                    self.world.asks(push_request(name)).await;
                }
                for name in ["req_between", "req_late", "req_latest"] {
                    self.world.pass(Duration::from_secs(60));
                    self.asks_and_ends(name, Ended::Expired).await;
                }
            }
            ("ended_older_than_page", "receive 801" | "receive 802") => {
                let name = if step == "receive 801" {
                    "req_early"
                } else {
                    "req_earliest"
                };
                let withdrawn = Report::RequestEnded {
                    request: key(name),
                    how: Ended::Withdrawn,
                };
                self.world.report(withdrawn).await.expect("taken");
            }

            ("silent_peer", "connect") if !self.events.is_empty() => {
                self.world.gone().await;
                self.activity(bento(), BotActivity::Done).await;
            }
            ("bot_removed_while_read", "connect") => {
                let asked = Asked {
                    channel: ch("ch_pipa"),
                    ..push_request("req_print")
                };
                let printing = Report::Wrote {
                    channel: ch("ch_pipa"),
                    message: key("m_4"),
                    offset: 0,
                    text: "Printing".into(),
                };
                let reports = self.world.reports();
                let pipa = BotId("bot_pipa".into());
                for report in [Report::Asked(Box::new(asked)), printing] {
                    let taken = reports.report(&pipa, report);
                    soon(taken).await.expect("taken");
                }
            }
            ("bot_removed_while_read", "receive 1001") => {
                // The service answers `older-1` first. The reply stays on the way until its step.
                let reply = self.client().next().await.expect("a frame");
                assert!(matches!(reply, ServiceFrame::Reply(_)), "{reply:?}");
                self.early.push_back(reply);
                let gone = Command::RemoveBot(RemoveBot {
                    bot_id: BotId("bot_pipa".into()),
                });
                assert_eq!(self.phone().await.ask(gone).await, ACCEPTED);
            }
            ("bot_removed_while_read", "receive 1005") => {
                let seen = SeenNotice {
                    bot_id: BotId("bot_pipa".into()),
                    notice_id: FolderNoticeId("notice_1".into()),
                };
                let seen = Command::NoticeBots(NoticeBots {
                    notices: list(vec![seen]),
                });
                assert_eq!(self.phone().await.ask(seen).await, ACCEPTED);
            }
            ("silent_peer", "receive 701") => {
                self.activity(bento(), BotActivity::Working).await;
            }
            ("silent_peer", "receive 702") => {
                self.activity(bento(), BotActivity::Writing).await;
            }

            ("approve_with_token", "connect") => {
                self.world.asks(push_request("req_push")).await;
                self.activity(bento(), BotActivity::AwaitingApproval).await;
            }
            ("approve_with_token", "send answer-1") => {
                let (_, token) = self.phones_token().await;
                let recorded = "UmVhZE9uZVBob25lMVJlcVB1c2gx";
                assert!(self.names.is("token", recorded, &token.0));
            }

            ("device_chain", "connect") if self.held.position.is_none() => {}
            ("device_chain", "connect")
                if !self.held.links.values().any(|how| how == "cancelled") =>
            {
                // Something happens while the client is away.
                self.world.gone().await;
                self.activity(bento(), BotActivity::Working).await;
                self.activity(bento(), BotActivity::Idle).await;
            }
            ("device_chain", "connect") => {
                self.world.gone().await;
                self.world.stop().await;
                self.world.start().await;
            }
            ("device_chain", "receive 801") => {
                let code = self.names.actual("code", "CCCCCCCCCCCCCCCCCCCCCC");
                self.let_in("phone", &code, "Safari on iPhone").await;
            }
            ("device_chain", "receive 804") => {
                let code = self.link_of("phone").await;
                self.let_in("tablet", &code, "Chrome on Android").await;
            }
            ("device_chain", "receive 811") => {
                self.world.pass(Duration::from_secs(5 * 60));
            }

            ("older_page_after_state", "receive 401") => {
                // The service answers `older-1` first. The reply stays on the way until its step.
                let reply = self.client().next().await.expect("a frame");
                assert!(matches!(reply, ServiceFrame::Reply(_)), "{reply:?}");
                self.early.push_back(reply);
                self.activity(lola(), BotActivity::Thinking).await;
            }
            _ => {}
        }
        Arrives::Sent
    }

    async fn step(&mut self, step: &Value) {
        let envelope = &step["envelope"];
        let label = |id: &Value| {
            let id = id.as_str().expect("an id");
            id.strip_suffix("-7c1e44b09a2d4f63")
                .expect("named")
                .to_owned()
        };
        match step["step"].as_str().expect("a step") {
            "connect" => {
                self.before("connect").await;
                self.client = Some(match self.devices.get("web") {
                    Some(device) => device.connect(self.world.addr()).await,
                    None => self.world.stranger("web").await,
                });
                self.steps.push(step.clone());
            }
            "disconnect" => {
                self.client = None;
                self.steps.push(step.clone());
            }
            "send" => {
                let name = label(&envelope["commandId"]);
                self.before(&format!("send {name}")).await;
                let envelope = self.names.translate(envelope);
                let text = envelope.to_string();
                let sent = CommandEnvelope::from_text(&text).expect("a command");
                self.held.sent(&sent);
                self.client().send(&sent).await;
                self.steps
                    .push(json!({ "step": "send", "envelope": envelope }));
            }
            "silence" => {
                let ms = step["ms"].as_u64().expect("milliseconds");
                self.held.silence(ms.try_into().expect("a short while"));
                self.steps.push(step.clone());
            }
            "receive" => self.receive(envelope, &label).await,
            "holds" => {
                let mut expected = self.names.translate(&step["state"]);
                for (at, member, here) in known(&self.name).holds {
                    if at == self.at {
                        *expected.pointer_mut(member).expect("the member") = here;
                    }
                }
                let held = self.held.recorded_update();
                let at = format!("{}: step {}", self.name, self.at);
                assert_eq!(json!({ "update": held }), expected, "{at}");
            }
            other => panic!("no such step: {other}"),
        }
    }

    async fn receive(&mut self, envelope: &Value, label: &dyn Fn(&Value) -> String) {
        let recorded = ServiceFrame::from_text(&envelope.to_string()).expect("a frame");
        let name = match envelope["seq"].as_str() {
            Some(seq) => seq.to_owned(),
            None => label(&envelope["commandId"]),
        };
        let actual = match self.before(&format!("receive {name}")).await {
            Arrives::Sent => {
                let actual = self.sent(&recorded).await;
                let mut wire = serde_json::to_value(&actual).expect("json");
                if !is_of_updates(&self.name) {
                    if self.desk.is_some() {
                        as_before_version_six(&mut wire);
                    }
                    if !is_of_version_five(&self.name) {
                        as_before_version_five(&mut wire);
                    }
                }
                let mut differ = vec![];
                self.names.compare(&name, envelope, &wire, &mut differ);
                self.differ.extend(differ);
                actual
            }
            Arrives::Again => self.events[&name].clone(),
            Arrives::Instead(seq) => {
                assert!(self.names.is("seq", &name, &seq.to_string()));
                let text = self.names.translate(envelope).to_string();
                ServiceFrame::from_text(&text).expect("a frame")
            }
        };
        self.held.take(&actual);
        self.steps
            .push(json!({ "step": "receive", "envelope": actual }));
        if matches!(actual, ServiceFrame::Event(_)) {
            self.events.insert(name, actual);
        }
    }
}

/// Whether the recording is of a service that makes and removes bots.
fn is_of_version_five(sequence: &str) -> bool {
    ["bot_made_again", "bot_removed_while_read"].contains(&sequence)
}

fn is_of_updates(sequence: &str) -> bool {
    sequence.starts_with("update_")
}

/// The milliseconds of a time of the day of the recorded updates.
fn millis_at(time: &str) -> i64 {
    let (hours, minutes) = time.split_once(':').expect("a time");
    let number = |digits: &str| digits.parse::<i64>().expect("a number");
    let seven_days_before = 7 * 24 * 60 + number(hours) * 60 + number(minutes) - (7 * 60 + 45);
    START + seven_days_before * 60_000
}

/// Takes out what a service with an updater adds to a frame of the older recordings.
fn as_before_version_six(frame: &mut Value) {
    if frame["reply"]["type"] != "stateRead" {
        return;
    }
    let state = frame["reply"].as_object_mut().expect("a state");
    let update = state.remove("update").expect("the updates");
    assert_eq!(update["phase"], "idle");
    let abilities = state["abilities"].as_array_mut().expect("a list");
    assert_eq!(abilities.remove(abilities.len() - 2), json!("updates"));
}

/// Takes out what version 5 adds to a frame, which the older recordings do not have, and checks that it is
/// what a service with no computer and one space says.
fn as_before_version_five(frame: &mut Value) {
    fn of_one_space(thing: &mut Value) {
        let thing = thing.as_object_mut().expect("a bot or a channel");
        let space = thing.remove("spaceId").expect("a space");
        assert!(space.as_str().is_some_and(|id| id.starts_with("sp_")));
        if thing.contains_key("activity") {
            assert_eq!(thing.remove("paused"), Some(json!(false)));
            assert_eq!(thing.remove("madeInFile"), Some(json!(true)));
        }
    }
    if let Some(bot) = frame.pointer_mut("/event/bot") {
        of_one_space(bot);
    }
    if frame["reply"]["type"] != "stateRead" {
        return;
    }
    let state = frame["reply"].as_object_mut().expect("a state");
    for things in ["bots", "channels"] {
        let things = state[things].as_array_mut().expect("a list");
        things.iter_mut().for_each(of_one_space);
    }
    let spaces = state.remove("spaces").expect("the spaces");
    assert_eq!(spaces.as_array().expect("a list").len(), 1);
    assert_eq!(spaces[0]["name"], state["space"]["name"]);
    for (member, value) in [
        ("removedBots", json!([])),
        ("olderRemovedBots", json!(false)),
        ("removedBotNotices", json!([])),
        ("olderRemovedBotNotices", json!(false)),
        ("hadBots", json!(true)),
        ("abilities", json!(["attachments"])),
    ] {
        assert_eq!(state.remove(member), Some(value), "{member}");
    }
}

/// What this service does otherwise than the one the recording imagines, and why that is right.
struct Known {
    /// Where the service's frames differ, as `<step>/<member>`, and what it has there, in the
    /// recorded names.
    differs: Vec<(&'static str, Value)>,
    /// Events the recording does not have, lost on the way so that the client is where the
    /// recorded one is.
    lost: &'static [&'static str],
    /// Members of the final state that differ, as JSON pointers with the value they have here.
    ends: Vec<(&'static str, Value)>,
    /// Members of the state on the way that differ: the step, the member, and the value here.
    holds: Vec<(usize, &'static str, Value)>,
}

fn known(sequence: &str) -> Known {
    // Lola is in this space from the start; no event of version 2 adds a bot unseen.
    let mut lola = json!(a_bot("bot_lola", "Lola", BotActivity::Idle));
    for of_version_five in ["paused", "madeInFile"] {
        lola.as_object_mut().expect("a bot").remove(of_version_five);
    }
    match sequence {
        "reconnect_mid_stream" => Known {
            differs: vec![
                ("state-1/reply/bots/1", lola.clone()),
                // The recording counts a message as unread while it is written, this service
                // once it ends; and its notice counts that message, this one the request.
                ("state-2/reply/away/counts/0/kind", json!("requests")),
                ("state-2/reply/bots/1", lola),
                ("state-2/reply/channels/0/unread", json!(0)),
                ("state-3/reply/away/counts/0/kind", json!("requests")),
            ],
            // The message counts as unread when it ends. The device was last seen eight hours before, so
            // the others are told that it is back.
            lost: &["unreadChanged", "devicesChanged"],
            ends: vec![],
            holds: vec![],
        },
        "lost_piece" => Known {
            differs: vec![],
            lost: &[
                "messageAppended",
                "botActivityChanged",
                "channelPreviewChanged",
                "unreadChanged",
            ],
            ends: vec![],
            holds: vec![],
        },
        "approve_with_token" => Known {
            differs: vec![],
            lost: &[],
            ends: vec![],
            holds: vec![],
        },
        // The recorded pages hold two messages, then one. This service's pages here hold one.
        "older_page_after_state" => Known {
            differs: vec![
                ("state-1/reply/bots/1", lola),
                ("page-1/reply/hasOlder", json!(true)),
                ("page-1/reply/messages/0", Value::Null),
                ("page-2/reply/hasOlder", json!(true)),
                // The service answers a connection's commands in order. This reply is late on the
                // way, so it was read before the event at 401.
                ("older-1/reply/position", json!("400")),
            ],
            lost: &[],
            ends: vec![],
            holds: vec![],
        },
        "failed_message" => {
            let long = a_message("m_long", Some("bot_lola"), &"x".repeat(bounds::PREVIEW_MAX));
            let long = json!({
                "messageId": long.message_id,
                "author": long.author,
                "sentAt": "2026-12-21T07:45:00Z",
                "text": long.text,
            });
            Known {
                differs: vec![
                    ("state-1/reply/bots/1", lola.clone()),
                    ("state-1/reply/channels/1", lolas_channel(0, Value::Null)),
                    ("state-2/reply/bots/1", lola),
                    ("state-2/reply/channels/1", lolas_channel(1, long)),
                ],
                // How Lola fills the space, and the news that made room again.
                lost: &[
                    "messageCreated",
                    "messageFinished",
                    "channelPreviewChanged",
                    "unreadChanged",
                    "botActivityChanged",
                ],
                ends: vec![],
                holds: vec![],
            }
        }
        // The recorded old request ended under version 2, which kept neither.
        "request_place" => Known {
            differs: vec![
                ("ended-1/reply/requests/0/request/kind", json!("runCommand")),
                (
                    "ended-1/reply/requests/0/request/place",
                    json!({ "after": "m_1" }),
                ),
                ("ended-3/reply/requests/0/request/kind", json!("runCommand")),
                (
                    "ended-3/reply/requests/0/request/place",
                    json!({ "after": "m_1" }),
                ),
            ],
            lost: &[],
            ends: vec![
                ("/channels/ch_bento/ended/0/kind", json!("runCommand")),
                (
                    "/channels/ch_bento/ended/0/place",
                    json!({ "after": "m_1" }),
                ),
            ],
            holds: vec![],
        },
        // The recorded service removes bots, makes no channel and no other space, and takes no picture. Its bot has a role that no command gave
        // it, and lacks the job that one did.
        "bot_made_again" => Known {
            differs: vec![
                ("state-1/reply/abilities/1", json!("channels")),
                ("state-1/reply/abilities/2", json!("spaces")),
                ("state-1/reply/abilities/3", json!("attachments")),
                ("901/event/bot/job", json!("Invitations")),
                ("901/event/bot/role", json!("Invitations")),
                ("state-2/reply/abilities/1", json!("channels")),
                ("state-2/reply/abilities/2", json!("spaces")),
                ("state-2/reply/abilities/3", json!("attachments")),
                ("state-2/reply/bots/0/job", json!("Invitations")),
                ("state-2/reply/bots/0/role", json!("Invitations")),
            ],
            lost: &[],
            ends: vec![],
            holds: vec![],
        },
        // The recorded state holds one removed bot, and leaves the other to a page: this one has room for
        // both. It says at once whose notice waits, and answers a connection's commands in order, so
        // `older-1` was read before the removal.
        "bot_removed_while_read" => {
            let notice = json!({
                "noticeId": "notice_1",
                "clientId": "client_phone_1",
                "deviceName": "Safari on iPhone",
                "folderName": "festa",
                "at": "2026-12-20T18:00:00Z",
                "waiting": 0,
            });
            let fofa = json!({
                "botId": "bot_fofa",
                "name": "Fofa",
                "look": a_bot("b", "b", BotActivity::Idle).look,
                "spaceId": "sp_lume",
                "channelId": "ch_fofa",
                "removedAt": "2026-12-21T07:45:00Z",
                "lastMessage": null,
            });
            Known {
                differs: vec![
                    // They come with `makeBots`.
                    ("state-1/reply/abilities/2", json!("channels")),
                    ("state-1/reply/abilities/3", json!("spaces")),
                    ("state-1/reply/abilities/4", json!("attachments")),
                    ("state-1/reply/bots/1/folderNotice", notice),
                    ("state-1/reply/olderRemovedBots", json!(false)),
                    ("state-1/reply/removedBots/0", fofa),
                    ("older-1/reply/position", json!("1000")),
                ],
                lost: &["channelPreviewChanged", "unreadChanged"],
                ends: vec![],
                holds: vec![],
            }
        }
        "device_chain" | "ended_older_than_page" | "silent_peer" => Known {
            differs: vec![],
            lost: &[],
            ends: vec![],
            holds: vec![],
        },
        updates if is_of_updates(updates) => known_of_updates(updates),
        other => panic!("{other}: a new sequence, which this test must learn to play"),
    }
}

fn known_of_updates(sequence: &str) -> Known {
    let mut differs = vec![
        // This service takes pictures. The bot of this space was declared in the file, and there is no computer to ask.
        ("state-1/reply/abilities/1", json!("attachments")),
        ("state-1/reply/bots/0/madeInFile", json!(true)),
        ("state-1/reply/computer", Value::Null),
    ];
    if matches!(
        sequence,
        "update_changes_while_away" | "update_fails_and_nothing_changed" | "update_goes_back"
    ) {
        differs.extend([
            ("state-2/reply/abilities/1", json!("attachments")),
            ("state-2/reply/bots/0/madeInFile", json!(true)),
            ("state-2/reply/computer", Value::Null),
        ]);
    }
    let lost: &[&str] = match sequence {
        // How the tablet came to the offer it starts, and that it leaves it before it left.
        "update_goes_back" => &["updateChanged"; 3],
        // Each device leaves its update before it left.
        "update_two_devices" => &["updateChanged"; 2],
        _ => &[],
    };
    Known {
        differs,
        lost,
        ends: vec![],
        holds: vec![],
    }
}

/// The channel in which Lola fills the space.
fn lolas_channel(unread: u32, last_message: Value) -> Value {
    json!({
        "channelId": "ch_lola",
        "name": null,
        "botIds": ["bot_lola"],
        "unread": unread,
        "readUpTo": null,
        "lastMessage": last_message,
    })
}

/// The space each recording starts in.
fn space(sequence: &str, recorded: &Value) -> (Seed, Limits) {
    let mut limits = Limits::default();
    let asked = Message {
        command_id: Some(CommandId("post-1-7c1e44b09a2d4f63".into())),
        ..a_message("m_1", None, "Can you fix the HEIC test?")
    };
    let mut history = vec![asked];
    if is_of_updates(sequence) {
        history.clear();
    }
    if sequence == "older_page_after_state" {
        let earlier = |id, text| a_message(id, Some("bot_bento"), text);
        history.splice(
            ..0,
            [
                earlier("m_minus_2", "Older still"),
                earlier("m_minus_1", "Yesterday's notes"),
                earlier("m_0", "Good morning"),
            ],
        );
        limits.page_messages = 1;
    }
    if ["request_place", "ended_older_than_page"].contains(&sequence) {
        limits.page_ended_requests = 2;
    }
    if sequence == "device_chain" {
        // The recorded service forgets a device while the test looks, and this one before the start.
        limits.device_unused += Duration::from_secs(10 * 60);
    }
    let fills = sequence == "failed_message";
    let bots = [("bot_bento", "Bento"), ("bot_lola", "Lola")]
        .into_iter()
        .filter(|(id, _)| fills || recorded["expected"]["bots"].get(id).is_some())
        .map(|(id, name)| a_bot(id, name, BotActivity::Idle))
        .collect();
    let mut channels = vec![SeedChannel {
        channel_id: ch("ch_bento"),
        name: None,
        bots: vec![bento()],
        read_up_to: history.last().map(|last| last.message_id.clone()),
        history,
    }];
    if fills {
        channels.push(SeedChannel {
            channel_id: ch("ch_lola"),
            name: None,
            bots: vec![lola()],
            history: vec![],
            read_up_to: None,
        });
    }
    if sequence == "bot_made_again" {
        channels.clear();
    }
    let mut bots: Vec<Bot> = bots;
    if sequence == "bot_removed_while_read" {
        limits.page_messages = 2;
        bots = vec![
            a_bot("bot_bento", "Bento", BotActivity::Idle),
            a_bot("bot_pipa", "Pipa", BotActivity::AwaitingApproval),
        ];
        let pipa = || BotId("bot_pipa".into());
        let channel = |id, name: Option<&str>, bots, history: Vec<Message>| SeedChannel {
            channel_id: ch(id),
            name: name.map(text),
            bots,
            read_up_to: history.last().map(|last| last.message_id.clone()),
            history,
        };
        let asked = "Can you print the invitations?";
        let talk = vec![
            a_message("m_1", None, asked),
            a_message("m_2", Some("bot_pipa"), "How many?"),
            a_message("m_3", None, "Forty"),
        ];
        let list = a_message("m_t1", Some("bot_pipa"), "The list is ready");
        channels = vec![
            channel("ch_pipa", None, vec![pipa()], talk),
            channel("ch_team", Some("Equipe"), vec![bento(), pipa()], vec![list]),
        ];
    }
    let seed = Seed {
        bots,
        channels,
        ..seed()
    };
    (seed, limits)
}

/// Writes in the store of a stopped service that its bots were made from the app, that two others were
/// removed, and that Pipa works in a folder that existed.
fn made_from_the_app(world: &World) {
    let sql = rusqlite::Connection::open(world.path()).expect("the store");
    let made =
        "INSERT INTO app_bots (bot_id, generation, folder, acts, publishes, strength, let_go)
         SELECT bot_id, 1, 'a', 'directly', 'asksToSend', 'fastest', removed_at IS NOT NULL
         FROM bots WHERE bot_id = ?1";
    for (ord, id, name) in [("1", "bot_fofa", "Fofa"), ("2", "bot_gota", "Gota")] {
        let channel = id.replace("bot_", "ch_");
        for (row, with) in [
            (
                "INSERT INTO bots (bot_id, name, role, look, pinned, activity, space_id,
                                   removed_seq, removed_at)
                 SELECT ?1, ?2, role, look, pinned, activity, space_id, ?3, '2026-12-21T07:45:00Z'
                 FROM bots LIMIT 1",
                vec![id, name, ord],
            ),
            (
                "INSERT INTO channels (channel_id, space_id) SELECT ?1, space_id FROM spaces",
                vec![&channel],
            ),
            (
                "INSERT INTO channel_bots (channel_id, ord, bot_id) VALUES (?1, 0, ?2)",
                vec![&channel, id],
            ),
        ] {
            sql.execute(row, rusqlite::params_from_iter(with))
                .expect("a removed bot");
        }
    }
    for bot in ["bot_bento", "bot_pipa", "bot_fofa", "bot_gota"] {
        sql.execute(made, [bot]).expect("a bot of the app");
    }
    sql.execute(
        "INSERT INTO notices (notice_id, bot_id, client_id, device_name, folder_name, at)
         VALUES ('notice_1', 'bot_pipa', 'client_phone_1', 'Safari on iPhone', 'festa',
                 '2026-12-20T18:00:00Z')",
        [],
    )
    .expect("a notice");
}

/// Plays a recorded sequence, checks every frame and the final state, and returns the steps as
/// they went with the state they led to.
///
/// With an updater, the service says of the older recordings what it says without one, and of the updates
/// besides.
async fn play(path: &Path, has_updater: bool) -> (Value, Value) {
    let name = stem(path);
    let recorded = read_json(path);
    assert_eq!(recorded["contractVersion"], CONTRACT_VERSION);
    let (seed, limits) = space(&name, &recorded);
    let mut names = Names::default();
    for message in seed.channels.iter().flat_map(|c| &c.history) {
        let id = &message.message_id.0;
        assert!(names.is("message", id, id));
    }
    let timing = Timing {
        // The test's clock jumps hours ahead while a bot writes.
        silence: Duration::from_secs(1 << 30),
        tick: match name.as_str() {
            "device_chain" => Duration::from_millis(5),
            _ => Timing::default().tick,
        },
        ..Timing::default()
    };
    let world = match name.as_str() {
        "device_chain" => World::alone(seed, limits, timing).await,
        "bot_made_again" => {
            let mut world = World::with(seed, limits, timing).await;
            world.stop().await;
            world.tower = Some(Tower::with(&[Ability::MakeBots]));
            world.start().await;
            world
        }
        "bot_removed_while_read" => {
            let mut world = World::with(seed, limits, timing).await;
            world.stop().await;
            made_from_the_app(&world);
            let tower = Tower::with(&[Ability::MakeBots, Ability::RemoveBots]);
            for bot in ["bot_bento", "bot_pipa"] {
                tower.put(bot, State::Kept);
            }
            world.tower = Some(tower);
            world.start().await;
            world
        }
        _ => World::with(seed, limits, timing).await,
    };
    let mut world = world;
    let desk = has_updater.then(|| Desk::new(&world.now));
    if has_updater {
        world.stop().await;
        world.desk.clone_from(&desk);
        world.timing.updater_heard = support::updater::HEARD;
        world.start().await;
    }
    if is_of_updates(&name) {
        world.timing = updating();
    }
    let mut run = Run {
        name: name.clone(),
        world,
        client: None,
        phone: None,
        names,
        held: Held::default(),
        events: BTreeMap::new(),
        early: VecDeque::new(),
        steps: vec![],
        differ: vec![],
        lost: vec![],
        desk,
        others: BTreeMap::new(),
        at: 0,
        devices: BTreeMap::new(),
    };
    if is_of_updates(&name) {
        run.updates_begin().await;
    }
    if name == "device_chain" {
        run.chain_begins().await;
    }
    for (at, step) in recorded["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .enumerate()
    {
        run.at = at;
        run.step(step).await;
    }
    let known = known(&name);
    let differs: Differences = known
        .differs
        .into_iter()
        .map(|(place, value)| (place.to_owned(), value))
        .collect();
    let steps = recorded["steps"].as_array().expect("steps");
    // The recording is of a service that speaks the contract's own version. This one says at each
    // `hello` that it speaks an older one, and which one goes by whether there is an updater.
    let (versions, others): (Differences, Differences) = run
        .differ
        .into_iter()
        .partition(|(place, _)| place.ends_with("/reply/contractVersion"));
    let hellos = steps
        .iter()
        .filter(|step| step["envelope"]["command"]["type"] == "hello")
        .count();
    let told: Vec<Value> = versions.into_iter().map(|(_, told)| told).collect();
    let speaks = if has_updater {
        UPDATES_VERSION
    } else {
        SERVED_VERSION
    };
    assert_eq!(told, vec![json!(speaks); hellos], "{name}: hello");
    // The recorded service has an outside address, which this one does not have yet.
    let (outside, others): (Differences, Differences) = others
        .into_iter()
        .partition(|(place, _)| place.ends_with("/way") || place.ends_with("/reply/address"));
    for (place, here) in &outside {
        let told = if place.ends_with("/way") {
            json!("thisComputer")
        } else {
            Value::Null
        };
        assert_eq!(*here, told, "{name}: {place}");
    }
    assert_eq!(outside.is_empty(), name != "device_chain", "{name}");
    // The recorded service is of version 4, and does not say that who let a device in left. Here the third device
    // hears it when the second is removed, and so does the one below the device that is forgotten.
    let (left, others): (Differences, Differences) = others
        .into_iter()
        .partition(|(place, _)| place.ends_with("/authorRemoved"));
    let trues = left.iter().filter(|(_, here)| *here == json!(true));
    let trues: Vec<&str> = trues.map(|(place, _)| place.as_str()).collect();
    let told: &[&str] = match &name[..] {
        "device_chain" => &[
            "810/event/devices/3/authorRemoved",
            "811/event/devices/1/authorRemoved",
            "811/event/devices/2/authorRemoved",
        ],
        _ => &[],
    };
    assert_eq!(trues, told, "{name}: authors that left");
    assert!(left.iter().all(|(_, here)| here.is_boolean()), "{name}");
    // The older recordings are of a service that told of no device. This one tells every client.
    let (devices, others): (Differences, Differences) = others
        .into_iter()
        .partition(|(place, _)| place.ends_with("/reply/devices"));
    let states = steps
        .iter()
        .filter(|step| step["envelope"]["reply"]["type"] == "stateRead")
        .count();
    let told = if name == "device_chain" { 0 } else { states };
    assert_eq!(devices.len(), told, "{name}: lists of devices");
    for (place, here) in &devices {
        let listed = here.as_array().expect("a list").len();
        let tablet = usize::from(is_of_updates(&name));
        assert_eq!(listed, GUESTS.len() + tablet, "{name}: {place}");
    }
    assert_eq!(others, differs, "{name}: other differences");
    assert_eq!(run.lost, known.lost, "{name}: other events");
    let mut expected = recorded["expected"].clone();
    for (member, value) in known.ends {
        *expected.pointer_mut(member).expect("the member") = value;
    }
    if name == "device_chain" {
        let devices = expected["devices"].as_array_mut().expect("devices");
        // Who let the other two in left.
        for (device, left) in devices.iter_mut().zip([false, true, true]) {
            device["way"] = json!("thisComputer");
            device["authorRemoved"] = json!(left);
        }
    }
    let mut expected = run.names.translate(&expected);
    if !is_of_version_five(&name) && !is_of_updates(&name) {
        // The older recordings are of a service that told of no removed bot.
        assert_eq!(expected["removedBots"].take(), Value::Null, "{name}");
        expected["removedBots"] = json!([]);
    }
    if name != "device_chain" {
        expected["devices"] = run.held.recorded()["devices"].clone();
    }
    if name == "failed_message" {
        // The channel the recording does not have.
        let theirs = run.held.recorded();
        for member in ["bots/bot_lola", "channels/ch_lola"] {
            let (of, id) = member.split_once('/').expect("two names");
            expected[of][id] = theirs[of][id].clone();
        }
    }
    if has_updater && !is_of_updates(&name) {
        assert_eq!(expected["update"].take(), Value::Null, "{name}");
        expected["update"] = run.held.recorded_update();
    }
    let ended = run.held.recorded();
    assert_eq!(ended, expected, "{name}: the client ends elsewhere");
    (json!(run.steps), ended)
}

/// Runs this service does not play. One moves a bot to another folder, which this one does not do yet: it
/// answers with `notOffered`, and the slice that does plays it. The other has a state with one removed bot and
/// pages of two notices, where this one's state holds 30 and its pages 20: `tests/integration/changing.rs` reads those.
const NOT_SERVED: [&str; 2] = ["notice_seen_late", "notices_of_removed_bots"];

/// The recorded sequences this service can play.
fn sequences() -> Vec<PathBuf> {
    let (left_out, played): (Vec<_>, Vec<_>) = files("sequences")
        .into_iter()
        .partition(|path| NOT_SERVED.contains(&stem(path).as_str()));
    assert_eq!(left_out.len(), NOT_SERVED.len(), "{left_out:?}");
    played
}

/// Plays them side by side: each has a service of its own, and mostly waits for the disk.
fn play_all(paths: &[PathBuf], has_updater: impl Fn(&Path) -> bool + Sync) {
    side_by_side(paths, async |path: &PathBuf| {
        play(path, has_updater(path)).await;
    });
}

#[test]
fn every_recorded_sequence_leaves_a_client_in_its_recorded_state() {
    let sequences = sequences();
    play_all(&sequences, |path| is_of_updates(&stem(path)));
    println!("{} sequences", sequences.len());
    assert_eq!(sequences.len(), 17);
}

/// What a client of the versions before is told is the same with an updater, but for what it does not know:
/// the ability, and the member of the state.
#[test]
fn the_older_sequences_go_the_same_on_a_service_with_an_updater() {
    let mut older = sequences();
    older.retain(|path| !is_of_updates(&stem(path)));
    play_all(&older, |_| true);
    assert_eq!(older.len(), 11);
}

/// The same frames, to the contract's own TypeScript client.
#[tokio::test]
#[ignore = "needs Node: run it with `mise run central`"]
async fn the_contracts_own_client_ends_in_the_same_state() {
    for path in sequences() {
        let (steps, ended) = play(&path, is_of_updates(&stem(&path))).await;
        let dir = tempfile::tempdir().expect("a scratch folder");
        let file = dir.path().join("steps.json");
        std::fs::write(&file, steps.to_string()).expect("written");
        let script = r#"
            import { readFileSync } from "node:fs";
            import { pathToFileURL } from "node:url";
            const [replayer, steps] = process.argv.slice(1);
            const { replay } = await import(pathToFileURL(replayer).href);
            console.log(JSON.stringify(replay(JSON.parse(readFileSync(steps, "utf8")))));
        "#;
        let replay = contract().join("../../packages/client-contract-ts/check/replay.ts");
        let out = support::node()
            .args(["--input-type=module", "-e", script])
            .args([&replay, &file])
            .output()
            .await
            .expect("node runs");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{}: {error}", path.display());
        let theirs: Value = serde_json::from_slice(&out.stdout).expect("json");
        assert_eq!(theirs, ended, "{}", path.display());
    }
}

// ---------- single frames ----------

#[tokio::test]
async fn every_command_the_contract_refuses_closes_the_connection_without_a_reply() {
    let manifest = read_json(&contract().join("must-reject/manifest.json"));
    let cases = manifest["cases"].as_object().expect("cases");
    // The service gives a seat back only once the kernel has the client's last packet, which a busy
    // machine delivers late. So there is a seat for every connection this test makes.
    let seats = cases.len() + 1;
    let limits = Limits {
        connections: seats,
        connections_per_client: seats,
        hello_within: HANG,
        ..Limits::default()
    };
    let world = World::with(seed(), limits, Timing::default()).await;
    let mut sent = 0;
    for (name, case) in cases {
        // The others are frames the service sends, not reads.
        if case["envelope"] != "command" {
            continue;
        }
        let path = contract().join(format!("must-reject/{name}.json"));
        let bytes = std::fs::read(path).expect("the case");
        let mut client = world.client("web").await;
        let greeted = client.frames.len();
        let text = OpCode::Data(Data::Text);
        let frame = Frame::message(bytes, text, true);
        client.send_raw(Ws::Frame(frame)).await;
        let closed = client.closed().await;
        assert_eq!(closed, Some((1007, "undecodableFrame".into())), "{name}");
        assert_eq!(client.frames.len(), greeted, "{name} got an answer");
        sent += 1;
    }
    println!("{sent} commands refused");
    assert!(sent >= 47, "only {sent} cases");
    // None of them changed anything.
    let mut client = world.client("web").await;
    assert_eq!(client.state().await.position, Uint64(100));
}

#[tokio::test]
async fn every_recorded_command_of_every_version_gets_exactly_one_reply() {
    let world = World::new().await;
    let mut client = world.client("web").await;
    let mut sent = 0;
    for version in [
        "golden/v1",
        "golden/v2",
        "golden/v3",
        "golden/v4",
        "golden/v5",
        "golden/v6",
        "golden/v7",
        "golden/v8",
    ] {
        for path in files(version) {
            if !stem(&path).starts_with("cmd_") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("the fixture");
            let mut command = CommandEnvelope::from_text(&text).expect("a command");
            if stem(&path) == "cmd_hello_bounds" {
                continue; // Version 0 closes the connection: `hello_serves_version_two...`.
            }
            command.command_id = new_id();
            client.ask_with(&command).await;
            sent += 1;
        }
    }
    let replies = |c: &Client| {
        let reply = |f: &&ServiceFrame| matches!(f, ServiceFrame::Reply(_));
        c.frames.iter().filter(reply).count()
    };
    client.state().await;
    assert_eq!(replies(&client), sent + 2, "the hello, each, and the state");
    println!("{sent} recorded commands answered");
}
