//! Fixtures for updating FoldBots from a client: every phase, the offer, how an update ends, the
//! notice on the other devices, and the commands with their refusals.

use super::bots::{empty_state, longest, longest_id, longest_time, longest_value, rejected};
use super::{Case, Fixture, command, event, list, reply, text};
use client_contract::bounds::{UPDATE_CHANGES_MAX, UPDATE_NOTICES_MAX};
use client_contract::*;
use serde_json::json;

fn offer_id() -> UpdateOfferId {
    UpdateOfferId("offer_28".into())
}

fn notice_id() -> UpdateNoticeId {
    UpdateNoticeId("update_notice_1".into())
}

fn time(day: u32, hour: &str) -> Timestamp {
    Timestamp(format!("2026-12-{day}T{hour}:00Z"))
}

/// Nothing was looked for yet, and nothing is under way.
fn fresh() -> Update {
    Update {
        running: RunningVersion {
            version_id: RunningVersionId("version_23".into()),
            made_at: time(23, "18:00"),
        },
        phase: UpdatePhase::Idle,
        since: time(28, "14:00"),
        run: None,
        look: None,
        offer: None,
        last: None,
        left: None,
        notices: list(vec![]),
    }
}

/// A look ended, and nothing is done since.
fn looked(failed: bool) -> Update {
    let at = time(28, "14:10");
    Update {
        since: at.clone(),
        look: Some(UpdateLook { at, failed }),
        ..fresh()
    }
}

fn offer() -> UpdateOffer {
    UpdateOffer {
        offer_id: offer_id(),
        made_at: time(28, "12:00"),
        changes: list(vec![
            text("Os bots aceitam fotos grandes."),
            text("A lista de canais abre mais rápido."),
            text("Um aviso novo diz quando o computador fica sem espaço."),
            text("O nome de um bot cabe em duas linhas."),
            text("Os anexos mostram o tamanho."),
        ]),
        more_changes: 4,
        needs_computer: None,
    }
}

fn offered() -> Update {
    Update {
        offer: Some(offer()),
        ..looked(false)
    }
}

fn notice() -> UpdateNotice {
    UpdateNotice {
        notice_id: notice_id(),
        client_id: ClientId("cl_phone".into()),
        device_name: text("Chrome on Android"),
        at: time(28, "14:20"),
        waiting: 0,
    }
}

fn device() -> UpdateDevice {
    UpdateDevice {
        client_id: ClientId("cl_phone".into()),
        device_name: text("Chrome on Android"),
    }
}

fn run() -> UpdateRun {
    UpdateRun {
        run_id: UpdateRunId("update_run_1".into()),
        by: Some(device()),
        at: time(28, "14:20"),
    }
}

fn under_way(phase: UpdatePhase) -> Update {
    Update {
        phase,
        since: time(28, "14:25"),
        run: Some(run()),
        notices: list(vec![notice()]),
        ..offered()
    }
}

fn ended(result: UpdateResult, problem: Option<UpdateProblem>) -> Update {
    Update {
        since: time(28, "14:40"),
        run: None,
        last: Some(EndedUpdate {
            run: run(),
            offer_id: offer_id(),
            result,
            problem,
            at: time(28, "14:40"),
        }),
        ..under_way(UpdatePhase::Idle)
    }
}

fn longest_notice(n: usize, waiting: u32) -> UpdateNotice {
    UpdateNotice {
        notice_id: UpdateNoticeId(longest_id("update_notice", n)),
        client_id: ClientId(longest_id("cl", n)),
        device_name: longest(),
        at: longest_time(),
        waiting,
    }
}

fn longest_device(n: usize) -> UpdateDevice {
    UpdateDevice {
        client_id: ClientId(longest_id("cl", n)),
        device_name: longest(),
    }
}

fn longest_run(n: usize) -> UpdateRun {
    UpdateRun {
        run_id: UpdateRunId(longest_id("update_run", n)),
        by: Some(longest_device(n)),
        at: longest_time(),
    }
}

/// Every field there, each at its bound.
fn longest_update() -> Update {
    Update {
        running: RunningVersion {
            version_id: RunningVersionId(longest_id("version", 0)),
            made_at: longest_time(),
        },
        phase: UpdatePhase::Unknown(longest_value()),
        since: longest_time(),
        run: Some(longest_run(0)),
        look: Some(UpdateLook {
            at: longest_time(),
            failed: true,
        }),
        offer: Some(UpdateOffer {
            offer_id: UpdateOfferId(longest_id("offer", 0)),
            made_at: longest_time(),
            changes: list(vec![longest(); UPDATE_CHANGES_MAX]),
            more_changes: u32::MAX,
            needs_computer: Some(NeedsComputer::Unknown(longest_value())),
        }),
        last: Some(EndedUpdate {
            run: longest_run(1),
            offer_id: UpdateOfferId(longest_id("offer", 1)),
            result: UpdateResult::Unknown(longest_value()),
            problem: Some(UpdateProblem::Unknown(longest_value())),
            at: longest_time(),
        }),
        left: Some(LeftUpdate {
            run: longest_run(2),
            by: Some(longest_device(3)),
            at: longest_time(),
        }),
        notices: list(
            (0..UPDATE_NOTICES_MAX)
                .map(|n| longest_notice(n, u32::MAX))
                .collect(),
        ),
    }
}

pub fn all() -> Vec<Fixture> {
    [commands(), events(), replies()]
        .into_iter()
        .flatten()
        .collect()
}

fn commands() -> Vec<Fixture> {
    let start = |offer_id| Command::StartUpdate(StartUpdate { offer_id });
    let leave = |run_id| Command::LeaveUpdate(LeaveUpdate { run_id });
    let dismiss = |notice_id| Command::DismissUpdateNotice(DismissUpdateNotice { notice_id });
    let longest_offer = || UpdateOfferId(longest_id("offer", 0));
    let longest_seen = || UpdateNoticeId(longest_id("update_notice", 0));
    // One that would choose what is brought: every reader drops it.
    let mut chosen = command(
        "cmd_start_update_unknown_field",
        &[Case::UnknownField],
        start(offer_id()),
    );
    chosen.json["command"]["x-unknown-commit"] = json!("0000000000");
    vec![
        command("cmd_look_for_update", &[], Command::LookForUpdate),
        command("cmd_start_update", &[], start(offer_id())),
        chosen,
        command(
            "cmd_start_update_bounds",
            &[Case::LengthBounds],
            start(longest_offer()),
        ),
        command(
            "cmd_leave_update",
            &[],
            leave(UpdateRunId("update_run_1".into())),
        ),
        command(
            "cmd_leave_update_bounds",
            &[Case::LengthBounds],
            leave(UpdateRunId(longest_id("update_run", 0))),
        ),
        command("cmd_dismiss_update_notice", &[], dismiss(notice_id())),
        command(
            "cmd_dismiss_update_notice_bounds",
            &[Case::LengthBounds],
            dismiss(longest_seen()),
        ),
    ]
}

fn events() -> Vec<Fixture> {
    use UpdateProblem::{CannotBuild, HistoryChanged, Interrupted, NetworkLost, NoRoom};
    let changed = |name, cases: &[Case], update| {
        event(
            name,
            cases,
            160,
            Event::UpdateChanged(UpdateChanged {
                update: Box::new(update),
            }),
        )
    };
    let failed = |name, problem| {
        let case = [Case::Enum];
        changed(name, &case, ended(UpdateResult::Failed, Some(problem)))
    };
    let looking = Update {
        phase: UpdatePhase::Looking,
        ..fresh()
    };
    let nothing_shows = Update {
        offer: Some(UpdateOffer {
            changes: list(vec![]),
            more_changes: 0,
            ..offer()
        }),
        ..offered()
    };
    let closed = |why| {
        Some(UpdateOffer {
            needs_computer: Some(why),
            ..offer()
        })
    };
    let at_the_computer = |name, problem, why| {
        let update = Update {
            offer: closed(why),
            ..ended(UpdateResult::Failed, Some(problem))
        };
        changed(name, &[Case::Enum], update)
    };
    // The look alone tells it: no update began.
    let written_again = Update {
        offer: closed(NeedsComputer::HistoryChanged),
        ..offered()
    };
    let begun_there = Update {
        run: Some(UpdateRun { by: None, ..run() }),
        notices: list(vec![]),
        ..under_way(UpdatePhase::Fetching)
    };
    // The one before failed, and says so still.
    let left = |by| Update {
        since: time(28, "14:55"),
        left: Some(LeftUpdate {
            run: UpdateRun {
                run_id: UpdateRunId("update_run_2".into()),
                at: time(28, "14:50"),
                ..run()
            },
            by,
            at: time(28, "14:55"),
        }),
        ..ended(UpdateResult::Failed, Some(NetworkLost))
    };
    let tablet = UpdateDevice {
        client_id: ClientId("cl_tablet".into()),
        device_name: text("Safari on iPad"),
    };
    let other = UpdateNotice {
        notice_id: UpdateNoticeId("update_notice_3".into()),
        client_id: tablet.client_id.clone(),
        device_name: tablet.device_name.clone(),
        at: time(28, "15:00"),
        waiting: 0,
    };
    let two_notices = Update {
        notices: list(vec![
            UpdateNotice {
                waiting: 2,
                ..notice()
            },
            other,
        ]),
        since: time(28, "15:05"),
        last: Some(EndedUpdate {
            run: UpdateRun {
                run_id: UpdateRunId("update_run_3".into()),
                by: Some(tablet),
                at: time(28, "15:00"),
            },
            offer_id: offer_id(),
            result: UpdateResult::Failed,
            problem: Some(NetworkLost),
            at: time(28, "15:05"),
        }),
        ..offered()
    };
    let runs = Update {
        running: RunningVersion {
            version_id: RunningVersionId("version_28".into()),
            made_at: time(28, "12:00"),
        },
        look: None,
        offer: None,
        ..ended(UpdateResult::Updated, None)
    };
    vec![
        changed("evt_update_looking", &[Case::Absent, Case::Enum], looking),
        changed("evt_update_nothing_newer", &[Case::Absent], looked(false)),
        changed("evt_update_look_failed", &[], looked(true)),
        changed("evt_update_offered", &[], offered()),
        changed("evt_update_offered_nothing_shows", &[], nothing_shows),
        changed(
            "evt_update_fetching",
            &[Case::Enum],
            under_way(UpdatePhase::Fetching),
        ),
        changed(
            "evt_update_building",
            &[Case::Enum],
            under_way(UpdatePhase::Building),
        ),
        changed(
            "evt_update_changing",
            &[Case::Enum],
            under_way(UpdatePhase::Changing),
        ),
        changed("evt_update_updated", &[Case::Absent, Case::Enum], runs),
        failed("evt_update_failed_no_room", NoRoom),
        failed("evt_update_failed_network_lost", NetworkLost),
        failed("evt_update_failed_cannot_build", CannotBuild),
        failed("evt_update_failed_interrupted", Interrupted),
        at_the_computer(
            "evt_update_failed_history_changed",
            HistoryChanged,
            client_contract::NeedsComputer::HistoryChanged,
        ),
        at_the_computer(
            "evt_update_failed_needs_computer",
            UpdateProblem::NeedsComputer,
            client_contract::NeedsComputer::NeedsAnswer,
        ),
        at_the_computer(
            "evt_update_failed_three_times",
            CannotBuild,
            client_contract::NeedsComputer::FailedThreeTimes,
        ),
        changed("evt_update_offered_history_changed", &[], written_again),
        changed(
            "evt_update_begun_at_the_computer",
            &[Case::Absent],
            begun_there,
        ),
        changed(
            "evt_update_leaving",
            &[Case::Enum],
            under_way(UpdatePhase::Leaving),
        ),
        changed("evt_update_left", &[], left(Some(device()))),
        changed(
            "evt_update_left_at_the_computer",
            &[Case::Absent],
            left(None),
        ),
        changed("evt_update_two_notices", &[], two_notices),
        changed(
            "evt_update_went_back",
            &[Case::Absent, Case::Enum],
            ended(UpdateResult::WentBack, None),
        ),
        changed(
            "evt_update_unknown_values",
            &[Case::UnknownEnumValue],
            Update {
                phase: UpdatePhase::Unknown(text("x-unknown-phase")),
                since: time(28, "14:50"),
                run: Some(UpdateRun {
                    run_id: UpdateRunId("update_run_2".into()),
                    at: time(28, "14:45"),
                    ..run()
                }),
                offer: closed(client_contract::NeedsComputer::Unknown(text(
                    "x-unknown-reason",
                ))),
                ..ended(
                    UpdateResult::Unknown(text("x-unknown-result")),
                    Some(UpdateProblem::Unknown(text("x-unknown-problem"))),
                )
            },
        ),
        changed(
            "evt_update_bounds",
            &[
                Case::LengthBounds,
                Case::IntegerBounds,
                Case::UnknownEnumValue,
            ],
            longest_update(),
        ),
    ]
}

fn replies() -> Vec<Fixture> {
    use CommandRejection::*;
    let state = |update| {
        Reply::StateRead(StateRead {
            abilities: Some(list(vec![Ability::Updates])),
            update: Some(Box::new(update)),
            ..empty_state()
        })
    };
    vec![
        reply(
            "rpl_state_read_update",
            &[Case::Enum],
            "cmd_read_state",
            state(under_way(UpdatePhase::Building)),
        ),
        reply(
            "rpl_state_read_update_fresh",
            &[Case::Absent],
            "cmd_read_state",
            state(fresh()),
        ),
        reply(
            "rpl_state_read_update_bounds",
            &[Case::LengthBounds, Case::IntegerBounds],
            "cmd_read_state",
            state(longest_update()),
        ),
        rejected("rpl_rejected_offer_gone", "cmd_start_update", OfferGone),
        rejected("rpl_rejected_update_open", "cmd_start_update", UpdateOpen),
        rejected(
            "rpl_rejected_update_changing",
            "cmd_leave_update",
            UpdateChanging,
        ),
        rejected(
            "rpl_rejected_needs_computer",
            "cmd_start_update",
            NeedsComputer,
        ),
    ]
}
