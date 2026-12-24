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
}

impl Held {
    /// From a state, or from an `updateChanged`.
    pub fn told(&mut self, update: Option<Update>) {
        if let (None, Some(update)) = (&self.first, &update) {
            self.first = Some(update.running.version_id.clone());
        }
        self.now = update;
    }

    pub fn line(&self, client: &Value) -> Value {
        let Some(update) = &self.now else {
            return Value::Null;
        };
        let own = |id: &ClientId| *client == id.0.as_str();
        let look = |l: &UpdateLook| if l.failed { "failed" } else { "answered" };
        // Null is somebody at the computer.
        let device = |by: &Option<UpdateDevice>| {
            by.as_ref()
                .map(|by| json!({ "name": by.device_name.as_str(), "own": own(&by.client_id) }))
        };
        let run =
            |run: &UpdateRun| json!({ "runId": run.run_id.0, "by": device(&run.by), "at": run.at });
        json!({
            "version": update.running.version_id.0,
            "newPage": self.first.as_ref() != Some(&update.running.version_id),
            "phase": update.phase,
            "since": update.since,
            "run": update.run.as_ref().map(run),
            "look": update.look.as_ref().map(look),
            "offer": update.offer.as_ref().map(|o| json!({ "offerId": o.offer_id.0, "needsComputer": o.needs_computer })),
            "last": update.last.as_ref().map(|last| {
                let words = [Some(wire(&last.result)), last.problem.as_ref().map(wire)];
                let words = words.iter().flatten().filter_map(Value::as_str);
                json!({ "run": run(&last.run), "ended": words.collect::<Vec<_>>().join(" ") })
            }),
            "left": update.left.as_ref().map(|left| json!({ "run": run(&left.run), "by": device(&left.by) })),
            "notice": update.notices.iter().find(|n| !own(&n.client_id)).map(|n| json!({
                "noticeId": n.notice_id.0,
                "device": n.device_name.as_str(),
                "waiting": n.waiting,
            })),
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
        needs_computer: None,
    }
}

fn offer_id(day: u32) -> UpdateOfferId {
    UpdateOfferId(format!("offer_{day}"))
}

fn run_id(n: u32) -> UpdateRunId {
    UpdateRunId(format!("update_run_{n}"))
}

fn device_name(client: &str) -> &'static str {
    match client {
        PHONE => "Chrome on Android",
        TABLET => "Safari on iPad",
        _ => "Chrome on Linux",
    }
}

fn device(client: &str) -> UpdateDevice {
    UpdateDevice {
        client_id: ClientId(client.into()),
        device_name: text(device_name(client)),
    }
}

fn run_by(n: u32, client: &str, minute: u32) -> UpdateRun {
    UpdateRun {
        run_id: run_id(n),
        by: Some(device(client)),
        at: at(minute),
    }
}

/// The version of the 23rd runs, and nobody looked for another.
fn idle() -> Update {
    Update {
        running: running(23),
        phase: UpdatePhase::Idle,
        since: at(0),
        run: None,
        look: None,
        offer: None,
        last: None,
        left: None,
        notices: list(vec![]),
    }
}

/// The version of the 28th was found.
fn offered() -> Update {
    Update {
        since: at(1),
        look: Some(UpdateLook {
            at: at(1),
            failed: false,
        }),
        offer: Some(offer(28)),
        ..idle()
    }
}

/// `run` in a phase that began at `minute`, with all that `before` held.
fn under_way(before: &Update, run: &UpdateRun, phase: UpdatePhase, minute: u32) -> Update {
    Update {
        phase,
        since: at(minute),
        run: Some(run.clone()),
        ..before.clone()
    }
}

/// The run under way in `before` ended by itself.
fn ended(
    before: &Update,
    result: UpdateResult,
    problem: Option<UpdateProblem>,
    minute: u32,
) -> Update {
    let run = before.run.clone().expect("a run under way");
    Update {
        phase: UpdatePhase::Idle,
        since: at(minute),
        run: None,
        last: Some(EndedUpdate {
            run,
            offer_id: before.offer.clone().expect("the offer it brings").offer_id,
            result,
            problem,
            at: at(minute),
        }),
        left: None,
        ..before.clone()
    }
}

/// The run under way in `before` was left. Nothing it held of an earlier one goes.
fn left(before: &Update, by: Option<&str>, minute: u32) -> Update {
    let run = before.run.clone().expect("a run under way");
    Update {
        phase: UpdatePhase::Idle,
        since: at(minute),
        run: None,
        left: Some(LeftUpdate {
            run,
            by: by.map(device),
            at: at(minute),
        }),
        ..before.clone()
    }
}

fn with(notices: Vec<UpdateNotice>, update: Update) -> Update {
    Update {
        notices: list(notices),
        ..update
    }
}

fn notice(id: u32, by: &str, minute: u32, waiting: u32) -> UpdateNotice {
    UpdateNotice {
        notice_id: UpdateNoticeId(format!("update_notice_{id}")),
        client_id: ClientId(by.into()),
        device_name: text(device_name(by)),
        at: at(minute),
        waiting,
    }
}

fn changed(seq: u64, update: &Update) -> Value {
    let update = Box::new(update.clone());
    receive(seq, Event::UpdateChanged(UpdateChanged { update }))
}

fn start(day: u32) -> Command {
    Command::StartUpdate(StartUpdate {
        offer_id: offer_id(day),
    })
}

fn leave(run: u32) -> Command {
    Command::LeaveUpdate(LeaveUpdate {
        run_id: run_id(run),
    })
}

fn dismiss(id: u32) -> Command {
    Command::DismissUpdateNotice(DismissUpdateNotice {
        notice_id: UpdateNoticeId(format!("update_notice_{id}")),
    })
}

/// What a client holds that read of the offer of the 28th, with `more` in place of what it has there.
fn line(more: Value) -> Value {
    let mut line = json!({
        "version": "version_23",
        "newPage": false,
        "phase": "idle",
        "since": "2026-12-28T14:01:00Z",
        "run": null,
        "look": "answered",
        "offer": { "offerId": "offer_28", "needsComputer": null },
        "last": null,
        "left": null,
        "notice": null,
    });
    for (name, value) in more.as_object().expect("fields") {
        assert!(line.get(name).is_some(), "{name} is no field of the line");
        line[name] = value.clone();
    }
    line
}

fn holds_update(more: Value) -> Value {
    holds(json!({ "update": line(more) }))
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
/// change. Each phase says when it began, and the run when the update did. Then the service is gone: the
/// client still holds that it is changing, which is what it shows in place of a lost connection. It
/// connects again and reads that the new version runs, that the update was its own, and that its own page
/// came with the version before. The notice is its own, so it shows none.
pub fn changes_while_away() -> Sequence {
    let mine = run_by(1, THIS, 2);
    let offered = with(vec![notice(1, THIS, 2, 0)], offered());
    let phase = |phase, minute| under_way(&offered, &mine, phase, minute);
    let changing = phase(UpdatePhase::Changing, 10);
    let done = Update {
        running: running(28),
        look: None,
        offer: None,
        ..ended(&changing, UpdateResult::Updated, None, 12)
    };
    let looking = Update {
        phase: UpdatePhase::Looking,
        since: Timestamp("2026-12-28T14:00:40Z".into()),
        ..idle()
    };
    let run = json!({
        "runId": "update_run_1",
        "by": { "name": "Chrome on Linux", "own": true },
        "at": "2026-12-28T14:02:00Z",
    });
    let mut steps = connection(1, 1300, BotActivity::Working, idle());
    steps.extend([
        send("look-1", Command::LookForUpdate),
        changed(1301, &looking),
        reply("look-1", accepted(false)),
        changed(1302, &with(vec![], offered.clone())),
        // It ended less than a minute ago.
        send("look-2", Command::LookForUpdate),
        reply("look-2", accepted(true)),
        send("start-1", start(28)),
        changed(1303, &phase(UpdatePhase::Fetching, 2)),
        reply("start-1", accepted(false)),
        changed(1304, &phase(UpdatePhase::Building, 5)),
        holds_update(json!({ "phase": "building", "since": "2026-12-28T14:05:00Z", "run": run })),
        changed(1305, &changing),
        step("disconnect"),
        holds_update(json!({ "phase": "changing", "since": "2026-12-28T14:10:00Z", "run": run })),
    ]);
    steps.extend(connection(2, 1310, BotActivity::Idle, done));
    sequence(
        "update_changes_while_away",
        "The owner brings a newer version while a bot works. The service goes away for the change, and the client still holds that it is changing. It connects again and reads that the new version runs, brought by itself, with a page that came with the one before.",
        steps,
        Some(expected(
            "1310",
            "idle",
            line(json!({
                "version": "version_28",
                "newPage": true,
                "since": "2026-12-28T14:12:00Z",
                "look": null,
                "offer": null,
                "last": { "run": run, "ended": "updated" },
            })),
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
/// stays. The owner tries again and leaves it: how the one before ended stays, beside who left this one.
/// To leave it twice changes nothing. The owner starts a third, and what arrives late of the ones before
/// does not leave it.
pub fn fails_and_nothing_changed() -> Sequence {
    let offered = with(vec![notice(1, THIS, 2, 0)], offered());
    let first = |phase, minute| under_way(&offered, &run_by(1, THIS, 2), phase, minute);
    let building = first(UpdatePhase::Building, 5);
    let failed = ended(
        &building,
        UpdateResult::Failed,
        Some(UpdateProblem::CannotBuild),
        20,
    );
    let second = |phase, minute| under_way(&failed, &run_by(2, THIS, 21), phase, minute);
    let leaving = second(UpdatePhase::Leaving, 22);
    let after = left(&leaving, Some(THIS), 23);
    let this = json!({ "name": "Chrome on Linux", "own": true });
    let run = |n: u32, minute: u32| json!({ "runId": run_id(n), "by": this, "at": at(minute) });
    let last = json!({ "run": run(1, 2), "ended": "failed cannotBuild" });
    let was_left = json!({ "run": run(2, 21), "by": this });
    let mut steps = connection(1, 1400, BotActivity::Idle, with(vec![], offered.clone()));
    steps.extend([
        send("start-1", start(28)),
        changed(1401, &first(UpdatePhase::Fetching, 2)),
        step("disconnect"),
    ]);
    steps.extend(connection(2, 1402, BotActivity::Idle, building.clone()));
    steps.extend([
        send("start-1", start(28)),
        reply("start-1", accepted(true)),
        changed(1403, &failed),
        holds_update(json!({ "since": "2026-12-28T14:20:00Z", "last": last })),
        send("start-2", start(28)),
        changed(1404, &second(UpdatePhase::Fetching, 21)),
        reply("start-2", accepted(false)),
        send("leave-1", leave(2)),
        changed(1405, &leaving),
        reply("leave-1", accepted(false)),
        holds_update(json!({
            "phase": "leaving", "since": "2026-12-28T14:22:00Z", "run": run(2, 21), "last": last,
        })),
        send("leave-2", leave(2)),
        reply("leave-2", accepted(true)),
        changed(1406, &after),
        holds_update(json!({ "since": "2026-12-28T14:23:00Z", "last": last, "left": was_left })),
        send("start-3", start(28)),
        changed(
            1407,
            &under_way(&after, &run_by(3, THIS, 24), UpdatePhase::Fetching, 24),
        ),
        reply("start-3", accepted(false)),
        // Of the one that was left, and of the one that failed.
        send("leave-3", leave(2)),
        reply("leave-3", accepted(true)),
        send("leave-4", leave(1)),
        reply("leave-4", rejected(CommandRejection::NotFound)),
    ]);
    sequence(
        "update_fails_and_nothing_changed",
        "The answer to the start is lost, and the same envelope again starts nothing more. The new version cannot be built, and the one that runs goes on. The owner starts it again and leaves it: that one says who left it, and the one before still says how it ended. A leave of either that arrives late does not touch the third.",
        steps,
        Some(expected(
            "1407",
            "idle",
            line(json!({
                "phase": "fetching",
                "since": "2026-12-28T14:24:00Z",
                "run": run(3, 24),
                "last": last,
                "left": was_left,
            })),
            2,
            &[
                ("start-1", "alreadyApplied"),
                ("start-2", "accepted"),
                ("leave-1", "accepted"),
                ("leave-2", "alreadyApplied"),
                ("start-3", "accepted"),
                ("leave-3", "alreadyApplied"),
                ("leave-4", "rejected notFound"),
            ],
        )),
    )
}

/// The owner wants to leave the update when the change began already, and cannot. The new version does
/// not start, and the one before runs again: the page is still the right one. That was the third time,
/// so this version is brought at the computer from now on, and to start it from here is refused. A tablet
/// begins a newer one and leaves it, which does not hide from the owner that theirs went back.
pub fn goes_back() -> Sequence {
    let offered = with(vec![notice(1, THIS, 2, 0)], offered());
    let phase = |phase, minute| under_way(&offered, &run_by(3, THIS, 2), phase, minute);
    let changing = phase(UpdatePhase::Changing, 10);
    let back = Update {
        // The service started again, and nobody looked since.
        look: None,
        offer: Some(UpdateOffer {
            needs_computer: Some(NeedsComputer::FailedThreeTimes),
            ..offer(28)
        }),
        ..ended(&changing, UpdateResult::WentBack, None, 14)
    };
    let newer = Update {
        since: at(30),
        look: Some(UpdateLook {
            at: at(30),
            failed: false,
        }),
        offer: Some(offer(29)),
        notices: list(vec![notice(1, THIS, 2, 1), notice(2, TABLET, 31, 0)]),
        ..back.clone()
    };
    let theirs = under_way(&newer, &run_by(4, TABLET, 31), UpdatePhase::Fetching, 31);
    let last = json!({
        "run": {
            "runId": "update_run_3",
            "by": { "name": "Chrome on Linux", "own": true },
            "at": "2026-12-28T14:02:00Z",
        },
        "ended": "wentBack",
    });
    let mut steps = connection(1, 1500, BotActivity::Idle, phase(UpdatePhase::Building, 5));
    steps.extend([
        send("leave-1", leave(3)),
        changed(1501, &changing),
        reply("leave-1", rejected(CommandRejection::UpdateChanging)),
        step("disconnect"),
    ]);
    steps.extend(connection(2, 1503, BotActivity::Idle, back));
    steps.extend([
        send("start-1", start(28)),
        reply("start-1", rejected(CommandRejection::NeedsComputer)),
        holds_update(json!({
            "since": "2026-12-28T14:14:00Z",
            "look": null,
            "offer": { "offerId": "offer_28", "needsComputer": "failedThreeTimes" },
            "last": last,
        })),
        changed(1504, &theirs),
        changed(1505, &left(&theirs, Some(TABLET), 32)),
    ]);
    let tablet = json!({ "name": "Safari on iPad", "own": false });
    sequence(
        "update_goes_back",
        "The owner leaves an update as the change begins, and cannot any more. The new version does not start, and the one before runs again, with the page the client has. After three times this version needs the computer, and to start it from here is refused. A tablet begins a newer one and leaves it, and the client still holds that its own went back.",
        steps,
        Some(expected(
            "1505",
            "idle",
            line(json!({
                "since": "2026-12-28T14:32:00Z",
                "offer": { "offerId": "offer_29", "needsComputer": null },
                "last": last,
                "left": {
                    "run": { "runId": "update_run_4", "by": tablet, "at": "2026-12-28T14:31:00Z" },
                    "by": tablet,
                },
                "notice": { "noticeId": "update_notice_2", "device": "Safari on iPad", "waiting": 0 },
            })),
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
/// dismiss it. A tablet leaves the update, and the phone begins another, which fails, and then the tablet.
/// The notice of this device is the oldest, and holds back neither of theirs: this device is shown one
/// and dismisses it, and then the other.
pub fn two_devices() -> Sequence {
    let by_phone = under_way(
        &with(vec![notice(1, PHONE, 2, 0)], offered()),
        &run_by(1, PHONE, 2),
        UpdatePhase::Fetching,
        2,
    );
    let dismissed = with(vec![], by_phone.clone());
    let left_by_phone = left(&dismissed, Some(PHONE), 4);
    let own = |waiting| notice(2, THIS, 5, waiting);
    let mine = under_way(
        &with(vec![own(0)], left_by_phone.clone()),
        &run_by(2, THIS, 5),
        UpdatePhase::Fetching,
        5,
    );
    let left_by_tablet = left(&mine, Some(TABLET), 7);
    let phone_again = under_way(
        &with(vec![own(1), notice(3, PHONE, 8, 0)], left_by_tablet.clone()),
        &run_by(3, PHONE, 8),
        UpdatePhase::Fetching,
        8,
    );
    let failed = ended(
        &phone_again,
        UpdateResult::Failed,
        Some(UpdateProblem::NetworkLost),
        9,
    );
    let by_tablet = |notices| {
        under_way(
            &with(notices, failed.clone()),
            &run_by(4, TABLET, 10),
            UpdatePhase::Fetching,
            10,
        )
    };
    let phone = json!({ "name": "Chrome on Android", "own": false });
    let tablet = json!({ "name": "Safari on iPad", "own": false });
    let this = json!({ "name": "Chrome on Linux", "own": true });
    let run =
        |n: u32, by: &Value, minute: u32| json!({ "runId": run_id(n), "by": by, "at": at(minute) });
    let mut steps = connection(1, 1600, BotActivity::Idle, offered());
    steps.extend([
        send("start-1", start(28)),
        changed(1601, &by_phone),
        reply("start-1", rejected(CommandRejection::UpdateOpen)),
        send("look-1", Command::LookForUpdate),
        reply("look-1", rejected(CommandRejection::UpdateOpen)),
        holds_update(json!({
            "phase": "fetching",
            "since": "2026-12-28T14:02:00Z",
            "run": run(1, &phone, 2),
            "notice": { "noticeId": "update_notice_1", "device": "Chrome on Android", "waiting": 0 },
        })),
        send("dismiss-1", dismiss(1)),
        changed(1602, &dismissed),
        reply("dismiss-1", accepted(false)),
        send("dismiss-2", dismiss(1)),
        reply("dismiss-2", accepted(true)),
        // The notice is gone, and who began it is still there.
        holds_update(json!({
            "phase": "fetching", "since": "2026-12-28T14:02:00Z", "run": run(1, &phone, 2),
        })),
        changed(1603, &left_by_phone),
        send("start-2", start(28)),
        changed(1604, &mine),
        reply("start-2", accepted(false)),
        send("dismiss-3", dismiss(2)),
        reply("dismiss-3", rejected(CommandRejection::Invalid)),
        changed(1605, &left_by_tablet),
        holds_update(json!({
            "since": "2026-12-28T14:07:00Z", "left": { "run": run(2, &this, 5), "by": tablet },
        })),
        changed(1606, &phone_again),
        holds_update(json!({
            "phase": "fetching",
            "since": "2026-12-28T14:08:00Z",
            "run": run(3, &phone, 8),
            "left": { "run": run(2, &this, 5), "by": tablet },
            "notice": { "noticeId": "update_notice_3", "device": "Chrome on Android", "waiting": 0 },
        })),
        changed(1607, &failed),
        changed(1608, &by_tablet(vec![own(2), notice(3, PHONE, 8, 1)])),
        send("dismiss-4", dismiss(3)),
        changed(1609, &by_tablet(vec![own(1), notice(4, TABLET, 10, 0)])),
        reply("dismiss-4", accepted(false)),
        holds_update(json!({
            "phase": "fetching",
            "since": "2026-12-28T14:10:00Z",
            "run": run(4, &tablet, 10),
            "last": { "run": run(3, &phone, 8), "ended": "failed networkLost" },
            "notice": { "noticeId": "update_notice_4", "device": "Safari on iPad", "waiting": 0 },
        })),
        send("dismiss-5", dismiss(4)),
        changed(1610, &by_tablet(vec![own(0)])),
        reply("dismiss-5", accepted(false)),
    ]);
    sequence(
        "update_two_devices",
        "Two devices start the same update at once: one runs, and the other hears that it is under way, from which device. Each shows the notices of the others, never its own, and cannot dismiss its own. The notice this device left waits for the others, and holds back none of theirs.",
        steps,
        Some(expected(
            "1610",
            "idle",
            line(json!({
                "phase": "fetching",
                "since": "2026-12-28T14:10:00Z",
                "run": run(4, &tablet, 10),
                "last": { "run": run(3, &phone, 8), "ended": "failed networkLost" },
            })),
            1,
            &[
                ("start-1", "rejected updateOpen"),
                ("look-1", "rejected updateOpen"),
                ("dismiss-1", "accepted"),
                ("dismiss-2", "alreadyApplied"),
                ("start-2", "accepted"),
                ("dismiss-3", "rejected invalid"),
                ("dismiss-4", "accepted"),
                ("dismiss-5", "accepted"),
            ],
        )),
    )
}

/// The owner says yes to the offer on the page as a look from another device finds a newer one. The
/// service brings nothing: the owner did not read of that one. The page shows it, and the owner says
/// yes to it.
pub fn offer_gone() -> Sequence {
    let newer = Update {
        since: at(3),
        look: Some(UpdateLook {
            at: at(3),
            failed: false,
        }),
        offer: Some(offer(29)),
        ..offered()
    };
    let mine = with(vec![notice(1, THIS, 4, 0)], newer.clone());
    let mut steps = connection(1, 1700, BotActivity::Idle, offered());
    steps.extend([
        send("start-1", start(28)),
        changed(1701, &newer),
        reply("start-1", rejected(CommandRejection::OfferGone)),
        holds_update(json!({
            "since": "2026-12-28T14:03:00Z", "offer": { "offerId": "offer_29", "needsComputer": null },
        })),
        send("start-2", start(29)),
        changed(
            1702,
            &under_way(&mine, &run_by(1, THIS, 4), UpdatePhase::Fetching, 4),
        ),
        reply("start-2", accepted(false)),
    ]);
    sequence(
        "update_offer_gone",
        "The owner says yes to an offer as a newer one takes its place. Nothing is brought, the page shows the newer one, and the owner says yes to that.",
        steps,
        Some(expected(
            "1702",
            "idle",
            line(json!({
                "phase": "fetching",
                "since": "2026-12-28T14:04:00Z",
                "run": {
                    "runId": "update_run_1",
                    "by": { "name": "Chrome on Linux", "own": true },
                    "at": "2026-12-28T14:04:00Z",
                },
                "offer": { "offerId": "offer_29", "needsComputer": null },
            })),
            1,
            &[("start-1", "rejected offerGone"), ("start-2", "accepted")],
        )),
    )
}

/// An update begun at the computer: no device began it, and no notice says so. The owner leaves it from
/// here. A look finds that the versions were written again, so the offer needs the computer before
/// anybody tried it.
pub fn at_the_computer() -> Sequence {
    let there = UpdateRun {
        by: None,
        ..run_by(1, THIS, 2)
    };
    let building = under_way(&offered(), &there, UpdatePhase::Building, 5);
    let leaving = under_way(&offered(), &there, UpdatePhase::Leaving, 6);
    let after = left(&leaving, Some(THIS), 7);
    let looking = Update {
        phase: UpdatePhase::Looking,
        since: at(20),
        ..after.clone()
    };
    let found = Update {
        since: at(21),
        look: Some(UpdateLook {
            at: at(21),
            failed: false,
        }),
        offer: Some(UpdateOffer {
            needs_computer: Some(NeedsComputer::HistoryChanged),
            ..offer(29)
        }),
        ..after.clone()
    };
    let run = json!({ "runId": "update_run_1", "by": null, "at": "2026-12-28T14:02:00Z" });
    let mut steps = connection(1, 1800, BotActivity::Idle, building);
    steps.extend([
        holds_update(json!({ "phase": "building", "since": "2026-12-28T14:05:00Z", "run": run })),
        send("leave-1", leave(1)),
        changed(1801, &leaving),
        reply("leave-1", accepted(false)),
        changed(1802, &after),
        send("look-1", Command::LookForUpdate),
        changed(1803, &looking),
        reply("look-1", accepted(false)),
        changed(1804, &found),
        send("start-1", start(29)),
        reply("start-1", rejected(CommandRejection::NeedsComputer)),
    ]);
    sequence(
        "update_at_the_computer",
        "Somebody begins an update at the computer: the client holds that no device did, and shows no notice. The owner leaves it from here. A look finds a version that does not go on from the one that runs: it needs the computer, and why is known before anybody tries it.",
        steps,
        Some(expected(
            "1804",
            "idle",
            line(json!({
                "since": "2026-12-28T14:21:00Z",
                "offer": { "offerId": "offer_29", "needsComputer": "historyChanged" },
                "left": { "run": run, "by": { "name": "Chrome on Linux", "own": true } },
            })),
            1,
            &[
                ("leave-1", "accepted"),
                ("look-1", "accepted"),
                ("start-1", "rejected needsComputer"),
            ],
        )),
    )
}
