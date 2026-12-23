//! The recorded runs of an update, and what a client holds of one.

use super::*;

const PHONE: &str = "client_phone_1";
const TABLET: &str = "client_tablet_1";
/// The client whose run is recorded.
const THIS: &str = "client_web_1";

// ---------- the client's rules, in Rust ----------

/// What the client holds of an update. A lost connection leaves it as it is.
#[derive(Default)]
pub struct Held {
    /// The version that ran when the page read its first state.
    first: Option<RunningVersionId>,
    now: Option<Update>,
    /// The notices read, the oldest first.
    read: Vec<UpdateNotice>,
}

impl Held {
    /// From a state, or from an `updateChanged`.
    pub fn told(&mut self, update: Option<Update>) {
        if let (None, Some(update)) = (&self.first, &update) {
            self.first = Some(update.running.version_id.clone());
        }
        self.now = update;
    }

    /// A page of notices, asked after the one named, or the first page.
    pub fn read(&mut self, after: Option<String>, page: &[UpdateNotice]) {
        match after {
            None => self.read = page.to_vec(),
            Some(after) => {
                if self.read.last().is_some_and(|n| n.notice_id.0 == after) {
                    self.read.extend_from_slice(page);
                }
            }
        }
    }

    pub fn line(&self, client: &Value) -> Value {
        let Some(update) = &self.now else {
            return Value::Null;
        };
        let shown = |n: &&UpdateNotice| *client != n.client_id.0.as_str() || n.waiting > 0;
        let look = |l: &UpdateLook| if l.failed { "failed" } else { "answered" };
        json!({
            "version": update.running.version_id.0,
            "newPage": self.first.as_ref() != Some(&update.running.version_id),
            "phase": update.phase,
            "look": update.look.as_ref().map(look),
            "offer": update.offer.as_ref().map(|o| json!({ "offerId": o.offer_id.0, "needsComputer": o.needs_computer })),
            "last": update.last.as_ref().map(|last| {
                let words = [Some(wire(&last.result)), last.problem.as_ref().map(wire)];
                let words = words.iter().flatten().filter_map(Value::as_str);
                words.collect::<Vec<_>>().join(" ")
            }),
            "notice": update.notice.as_ref().filter(shown).map(|n| {
                let current = self.read.first() == Some(n);
                let behind = self.read.iter().skip(1).map(|n| n.device_name.as_str());
                json!({
                    "noticeId": n.notice_id.0,
                    "device": n.device_name.as_str(),
                    "waiting": n.waiting,
                    "behind": current.then(|| behind.collect::<Vec<_>>()),
                })
            }),
        })
    }
}

// ---------- the runs ----------

fn at(minute: u32) -> Timestamp {
    Timestamp(format!("2026-12-28T14:{minute:02}:00Z"))
}

fn running(day: u32) -> RunningVersion {
    RunningVersion {
        version_id: RunningVersionId(format!("version_{day}")),
        made_at: Timestamp(format!("2026-12-{day}T12:00:00Z")),
    }
}

fn offer(day: u32) -> UpdateOffer {
    UpdateOffer {
        offer_id: offer_id(day),
        made_at: Timestamp(format!("2026-12-{day}T12:00:00Z")),
        changes: list(vec![text("Os bots aceitam fotos grandes.")]),
        more_changes: 0,
        needs_computer: false,
    }
}

fn offer_id(day: u32) -> UpdateOfferId {
    UpdateOfferId(format!("offer_{day}"))
}

/// The version of the 23rd runs, and nobody looked for another.
fn idle() -> Update {
    Update {
        running: running(23),
        phase: UpdatePhase::Idle,
        since: at(0),
        look: None,
        offer: None,
        last: None,
        notice: None,
    }
}

/// The version of the 28th was found.
fn offered() -> Update {
    Update {
        look: Some(UpdateLook {
            at: at(1),
            failed: false,
        }),
        offer: Some(offer(28)),
        ..idle()
    }
}

fn under_way(phase: UpdatePhase, notice: &UpdateNotice) -> Update {
    Update {
        phase,
        since: at(2),
        notice: Some(notice.clone()),
        ..offered()
    }
}

fn ended(result: UpdateResult, problem: Option<UpdateProblem>, notice: &UpdateNotice) -> Update {
    Update {
        last: Some(EndedUpdate {
            offer_id: offer_id(28),
            result,
            problem,
            at: at(20),
        }),
        ..under_way(UpdatePhase::Idle, notice)
    }
}

fn notice(id: u32, by: &str, waiting: u32) -> UpdateNotice {
    UpdateNotice {
        notice_id: UpdateNoticeId(format!("update_notice_{id}")),
        client_id: ClientId(by.into()),
        device_name: text(match by {
            PHONE => "Chrome on Android",
            TABLET => "Safari on iPad",
            _ => "Chrome on Linux",
        }),
        at: at(2),
        waiting,
    }
}

fn changed(seq: u64, update: Update) -> Value {
    receive(seq, Event::UpdateChanged(UpdateChanged { update }))
}

fn start(day: u32) -> Command {
    Command::StartUpdate(StartUpdate {
        offer_id: offer_id(day),
    })
}

fn leave(day: u32) -> Command {
    Command::LeaveUpdate(LeaveUpdate {
        offer_id: offer_id(day),
    })
}

fn dismiss(id: u32) -> Command {
    Command::DismissUpdateNotice(DismissUpdateNotice {
        notice_id: UpdateNoticeId(format!("update_notice_{id}")),
    })
}

fn read_notices(after: Option<u32>) -> Command {
    Command::ReadUpdateNotices(ReadUpdateNotices {
        after: after.map(|id| UpdateNoticeId(format!("update_notice_{id}"))),
    })
}

fn notices_read(notices: Vec<UpdateNotice>) -> Reply {
    Reply::UpdateNoticesRead(UpdateNoticesRead {
        notices: list(notices),
    })
}

/// A connection, up to the state it reads: a bot at `activity`, and what there is to say of an update.
fn connection(n: u32, position: u64, activity: BotActivity, update: Update) -> Vec<Value> {
    let bots = vec![app_bot("bot_bento", "Bento", activity)];
    let own = conversation("ch_bento", None, &["bot_bento"], None);
    let state = StateRead {
        abilities: Some(list(vec![Ability::Updates])),
        update: Some(Box::new(update)),
        ..state_of_bots(position, bots, vec![own])
    };
    let (hello_id, state_id) = (format!("hello-{n}"), format!("state-{n}"));
    vec![
        step("connect"),
        send(&hello_id, hello()),
        reply(&hello_id, welcome()),
        send(&state_id, Command::ReadState),
        reply(&state_id, Reply::StateRead(state)),
    ]
}

/// The state every run here ends in, but for the update and the commands after those of `connections`.
fn expected(
    position: &str,
    activity: &str,
    update: Value,
    connections: u32,
    commands: &[(&str, &str)],
) -> Value {
    let mut outcomes = Map::new();
    for n in 1..=connections {
        outcomes.insert(id(&format!("hello-{n}")).0, json!("answered"));
        outcomes.insert(id(&format!("state-{n}")).0, json!("answered"));
    }
    for (name, outcome) in commands {
        outcomes.insert(id(name).0, json!(outcome));
    }
    json!({
        "clientId": THIS,
        "position": position,
        "ignored": 0,
        "stale": [],
        "bots": { "bot_bento": activity },
        "channels": {
            "ch_bento": { "unread": 0, "readUpTo": null, "lastMessageId": null, "page": null, "ended": null },
        },
        "requests": [],
        "spaceFull": false,
        "liveness": { "pings": 0, "givenUp": 0 },
        "away": null,
        "devices": null,
        "links": {},
        "removedBots": [],
        "notices": {},
        "update": update,
        "made": {},
        "commands": outcomes,
    })
}

/// The owner looks, finds a newer version, and says yes while a bot works. Everything goes on until the
/// change. Then the service is gone: the client still holds that it is changing, which is what it shows
/// in place of a lost connection. It connects again and reads that the new version runs, and that its
/// own page came with the one before. The notice is its own, so it shows none.
pub fn changes_while_away() -> Sequence {
    let own = notice(1, THIS, 0);
    let phase = |phase| under_way(phase, &own);
    let done = Update {
        running: running(28),
        look: None,
        offer: None,
        ..ended(UpdateResult::Updated, None, &own)
    };
    let looking = Update {
        phase: UpdatePhase::Looking,
        ..idle()
    };
    let offered_line = json!({ "offerId": "offer_28", "needsComputer": false });
    let mut steps = connection(1, 1300, BotActivity::Working, idle());
    steps.extend([
        send("look-1", Command::LookForUpdate),
        changed(1301, looking),
        reply("look-1", accepted(false)),
        changed(1302, offered()),
        // It ended less than a minute ago.
        send("look-2", Command::LookForUpdate),
        reply("look-2", accepted(true)),
        send("start-1", start(28)),
        changed(1303, phase(UpdatePhase::Fetching)),
        reply("start-1", accepted(false)),
        changed(1304, phase(UpdatePhase::Building)),
        changed(1305, phase(UpdatePhase::Changing)),
        step("disconnect"),
        holds(json!({ "update": {
            "version": "version_23", "newPage": false, "phase": "changing", "look": "answered",
            "offer": offered_line, "last": null, "notice": null,
        } })),
    ]);
    steps.extend(connection(2, 1310, BotActivity::Idle, done));
    let update = json!({
        "version": "version_28", "newPage": true, "phase": "idle", "look": null, "offer": null,
        "last": "updated", "notice": null,
    });
    sequence(
        "update_changes_while_away",
        "The owner brings a newer version while a bot works. The service goes away for the change, and the client still holds that it is changing. It connects again and reads that the new version runs, with a page that came with the one before.",
        steps,
        Some(expected(
            "1310",
            "idle",
            update,
            2,
            &[
                ("look-1", "accepted"),
                ("look-2", "alreadyApplied"),
                ("start-1", "accepted"),
            ],
        )),
    )
}

/// The answer to `startUpdate` is lost, and the same envelope sent again starts nothing more. The new
/// version cannot be built: nothing changed, the page is still of the version that runs, and the offer
/// stays. The owner tries again and leaves it. That leaves nothing of how the one before ended, and to
/// leave it twice changes nothing.
pub fn fails_and_nothing_changed() -> Sequence {
    let own = notice(1, THIS, 0);
    let failed = Some(UpdateProblem::CannotBuild);
    let mut steps = connection(1, 1400, BotActivity::Idle, offered());
    steps.extend([
        send("start-1", start(28)),
        changed(1401, under_way(UpdatePhase::Fetching, &own)),
        step("disconnect"),
    ]);
    let building = under_way(UpdatePhase::Building, &own);
    steps.extend(connection(2, 1402, BotActivity::Idle, building));
    steps.extend([
        send("start-1", start(28)),
        reply("start-1", accepted(true)),
        changed(1403, ended(UpdateResult::Failed, failed, &own)),
        holds(json!({ "update": {
            "version": "version_23", "newPage": false, "phase": "idle", "look": "answered",
            "offer": { "offerId": "offer_28", "needsComputer": false }, "last": "failed cannotBuild",
            "notice": null,
        } })),
        send("start-2", start(28)),
        changed(1404, under_way(UpdatePhase::Fetching, &own)),
        reply("start-2", accepted(false)),
        send("leave-1", leave(28)),
        changed(1405, under_way(UpdatePhase::Idle, &own)),
        reply("leave-1", accepted(false)),
        send("leave-2", leave(28)),
        reply("leave-2", accepted(true)),
    ]);
    let update = json!({
        "version": "version_23", "newPage": false, "phase": "idle", "look": "answered",
        "offer": { "offerId": "offer_28", "needsComputer": false }, "last": null, "notice": null,
    });
    sequence(
        "update_fails_and_nothing_changed",
        "The answer to the start is lost, and the same envelope again starts nothing more. The new version cannot be built, and the one that runs goes on. The owner starts it again and leaves it: the offer stays, with nothing said of how the one before ended.",
        steps,
        Some(expected(
            "1405",
            "idle",
            update,
            2,
            &[
                ("start-1", "alreadyApplied"),
                ("start-2", "accepted"),
                ("leave-1", "accepted"),
                ("leave-2", "alreadyApplied"),
            ],
        )),
    )
}

/// The owner wants to leave the update when the change began already, and cannot. The new version does
/// not start, and the one before runs again: the page is still the right one. That was the third time,
/// so this version is brought at the computer from now on, and to start it from here is refused.
pub fn goes_back() -> Sequence {
    let own = notice(1, THIS, 0);
    let back = Update {
        offer: Some(UpdateOffer {
            needs_computer: true,
            ..offer(28)
        }),
        ..ended(UpdateResult::WentBack, None, &own)
    };
    let building = under_way(UpdatePhase::Building, &own);
    let mut steps = connection(1, 1500, BotActivity::Idle, building);
    steps.extend([
        send("leave-1", leave(28)),
        changed(1501, under_way(UpdatePhase::Changing, &own)),
        reply("leave-1", rejected(CommandRejection::UpdateChanging)),
        step("disconnect"),
    ]);
    steps.extend(connection(2, 1503, BotActivity::Idle, back));
    steps.extend([
        send("start-1", start(28)),
        reply("start-1", rejected(CommandRejection::NeedsComputer)),
    ]);
    let update = json!({
        "version": "version_23", "newPage": false, "phase": "idle", "look": "answered",
        "offer": { "offerId": "offer_28", "needsComputer": true }, "last": "wentBack", "notice": null,
    });
    sequence(
        "update_goes_back",
        "The owner leaves an update as the change begins, and cannot any more. The new version does not start, and the one before runs again, with the page the client has. This version now needs the computer, and to start it from here is refused.",
        steps,
        Some(expected(
            "1503",
            "idle",
            update,
            2,
            &[
                ("leave-1", "rejected updateChanging"),
                ("start-1", "rejected needsComputer"),
            ],
        )),
    )
}

/// The owner says yes here as the phone did a moment before. One update runs, this device is told that
/// another is under way, and shows who began it. It dismisses the notice, and once more changes nothing.
/// The phone leaves the update, and this device begins it. It shows no notice of its own, and cannot
/// dismiss it. It leaves the update, and the phone and then a tablet begin others: the notice shown is
/// still its own, so it reads those behind, in two pages, and learns of both. When one more waits, it
/// holds none of them until it reads again.
pub fn two_devices() -> Sequence {
    let by_phone = notice(1, PHONE, 0);
    let own = |waiting| notice(2, THIS, waiting);
    let without = |update: Update| Update {
        notice: None,
        ..update
    };
    let fetching = |notice: &UpdateNotice| under_way(UpdatePhase::Fetching, notice);
    let left = |notice: &UpdateNotice| under_way(UpdatePhase::Idle, notice);
    let held = |phase: &str, waiting: u32, behind: Value| {
        json!({ "update": {
            "version": "version_23", "newPage": false, "phase": phase, "look": "answered",
            "offer": { "offerId": "offer_28", "needsComputer": false }, "last": null,
            "notice": { "noticeId": "update_notice_2", "device": "Chrome on Linux", "waiting": waiting, "behind": behind },
        } })
    };
    let mut steps = connection(1, 1600, BotActivity::Idle, offered());
    steps.extend([
        send("start-1", start(28)),
        changed(1601, fetching(&by_phone)),
        reply("start-1", rejected(CommandRejection::UpdateOpen)),
        send("look-1", Command::LookForUpdate),
        reply("look-1", rejected(CommandRejection::UpdateOpen)),
        holds(json!({ "update": {
            "version": "version_23", "newPage": false, "phase": "fetching", "look": "answered",
            "offer": { "offerId": "offer_28", "needsComputer": false }, "last": null,
            "notice": { "noticeId": "update_notice_1", "device": "Chrome on Android", "waiting": 0, "behind": null },
        } })),
        send("dismiss-1", dismiss(1)),
        changed(1602, without(fetching(&by_phone))),
        reply("dismiss-1", accepted(false)),
        send("dismiss-2", dismiss(1)),
        reply("dismiss-2", accepted(true)),
        changed(1603, offered()),
        send("start-2", start(28)),
        changed(1604, fetching(&own(0))),
        reply("start-2", accepted(false)),
        send("dismiss-3", dismiss(2)),
        reply("dismiss-3", rejected(CommandRejection::Invalid)),
        send("leave-1", leave(28)),
        changed(1605, left(&own(0))),
        reply("leave-1", accepted(false)),
        changed(1606, fetching(&own(1))),
        changed(1607, left(&own(1))),
        changed(1608, fetching(&own(2))),
        holds(held("fetching", 2, Value::Null)),
        send("behind-1", read_notices(None)),
        reply(
            "behind-1",
            notices_read(vec![own(2), notice(3, PHONE, 1)]),
        ),
        // The last of the page says that one more waits.
        send("behind-2", read_notices(Some(3))),
        reply("behind-2", notices_read(vec![notice(4, TABLET, 0)])),
        // The same page once more, when the notices held end in its own last one: dropped.
        send("behind-3", read_notices(Some(3))),
        reply("behind-3", notices_read(vec![notice(4, TABLET, 0)])),
        // After a notice that was dismissed.
        send("behind-4", read_notices(Some(1))),
        reply("behind-4", rejected(CommandRejection::NotFound)),
        holds(held("fetching", 2, json!(["Chrome on Android", "Safari on iPad"]))),
        // One more waits, so what it read is not all of them any more.
        changed(1609, left(&own(2))),
        changed(1610, fetching(&own(3))),
    ]);
    sequence(
        "update_two_devices",
        "Two devices start the same update at once: one runs, and the other hears that it is under way, from which device. Each shows the notice of the other and cannot dismiss its own. When two more devices begin one after this one did, it reads the notices behind its own and learns of both, until one more waits and it has to read again.",
        steps,
        Some(expected(
            "1610",
            "idle",
            held("fetching", 3, Value::Null)["update"].take(),
            1,
            &[
                ("start-1", "rejected updateOpen"),
                ("look-1", "rejected updateOpen"),
                ("dismiss-1", "accepted"),
                ("dismiss-2", "alreadyApplied"),
                ("start-2", "accepted"),
                ("dismiss-3", "rejected invalid"),
                ("leave-1", "accepted"),
                ("behind-1", "answered"),
                ("behind-2", "answered"),
                ("behind-3", "answered"),
                ("behind-4", "rejected notFound"),
            ],
        )),
    )
}

/// The owner says yes to the offer on the page as a look from another device finds a newer one. The
/// service brings nothing: the owner did not read of that one. The page shows it, and the owner says
/// yes to it.
pub fn offer_gone() -> Sequence {
    let own = notice(1, THIS, 0);
    let newer = Update {
        offer: Some(offer(29)),
        ..offered()
    };
    let fetching = Update {
        offer: Some(offer(29)),
        ..under_way(UpdatePhase::Fetching, &own)
    };
    let mut steps = connection(1, 1700, BotActivity::Idle, offered());
    steps.extend([
        send("start-1", start(28)),
        changed(1701, newer),
        reply("start-1", rejected(CommandRejection::OfferGone)),
        holds(json!({ "update": {
            "version": "version_23", "newPage": false, "phase": "idle", "look": "answered",
            "offer": { "offerId": "offer_29", "needsComputer": false }, "last": null, "notice": null,
        } })),
        send("start-2", start(29)),
        changed(1702, fetching),
        reply("start-2", accepted(false)),
        send("leave-1", leave(28)),
        reply("leave-1", rejected(CommandRejection::OfferGone)),
    ]);
    let update = json!({
        "version": "version_23", "newPage": false, "phase": "fetching", "look": "answered",
        "offer": { "offerId": "offer_29", "needsComputer": false }, "last": null, "notice": null,
    });
    sequence(
        "update_offer_gone",
        "The owner says yes to an offer as a newer one takes its place. Nothing is brought, the page shows the newer one, and the owner says yes to that. An offer that is gone cannot be left either.",
        steps,
        Some(expected(
            "1702",
            "idle",
            update,
            1,
            &[
                ("start-1", "rejected offerGone"),
                ("start-2", "accepted"),
                ("leave-1", "rejected offerGone"),
            ],
        )),
    )
}
