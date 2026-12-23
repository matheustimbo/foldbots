//! Updating FoldBots from a client: the version that runs, a newer one the owner can bring, how far
//! that is, how the last one ended, and which device began it.
//!
//! No client says what is brought. The computer looks in the one place its owner set up, and an
//! [`UpdateOfferId`] only says which offer the owner saw. Nothing here names that place, a commit, a
//! path, or a line of a build's log.

use crate::bounded::{List, Text};
use crate::bounds::{DEVICE_NAME_MAX, UPDATE_CHANGE_MAX, UPDATE_CHANGES_MAX, UPDATE_NOTICES_MAX};
use crate::open::open_enum;
use crate::scalar::{
    ClientId, RunningVersionId, Timestamp, UpdateNoticeId, UpdateOfferId, UpdateRunId,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a client knows of the version that runs and of a newer one. The state has it, and
/// [`UpdateChanged`](crate::UpdateChanged) replaces it whole.
///
/// It fits [`UPDATE_BYTES_MAX`](crate::bounds::UPDATE_BYTES_MAX) at its worst.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    pub running: RunningVersion,
    pub phase: UpdatePhase,
    /// When this phase began, and not the update: that is the `at` of `run`. A client that finds `changing`
    /// old, against the `at` of the frame that brought it, says that it takes longer than it should.
    pub since: Timestamp,
    /// The update that is under way. Absent when none is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<UpdateRun>,
    /// How the last look for a newer version ended. Absent when nobody looked since the service
    /// started. One that got an answer and left no `offer` means that nothing is newer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<UpdateLook>,
    /// The newer version there is. While an update is under way it is the one being brought, and it does
    /// not change. Absent when none is known, and once it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer: Option<UpdateOffer>,
    /// How the last update that was not left ended. Absent when there was none. It stays while another is
    /// under way, and when that one is left, so nobody erases what the owner did not read yet by starting
    /// an update and leaving it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<EndedUpdate>,
    /// The last update, when it was left. It is newer than `last`. Absent once an update ends another way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<LeftUpdate>,
    /// The oldest notice that waits, and behind it the oldest that another device than that one's left. Empty
    /// when none waits.
    ///
    /// A client shows the first here that it did not leave itself. The same two serve every device, so the
    /// event is the same for all.
    pub notices: List<UpdateNotice, UPDATE_NOTICES_MAX>,
}

/// The version of FoldBots that runs now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RunningVersion {
    /// Another one after an update means that the page a client shows came with the version before. It
    /// loads itself again, at once when nothing the owner wrote would be lost, and else when they say.
    pub version_id: RunningVersionId,
    /// When the version was made, not when it was brought. The owner knows a version by this date.
    pub made_at: Timestamp,
}

open_enum!(
    /// What is being done about a newer version. An update is under way in every phase but `idle` and
    /// `looking`, and `run` says which.
    ///
    /// A client offers to look for a version only while this is `idle`, and to start the update then
    /// too, when there is an offer that does not need the computer. It offers to leave the update only
    /// while this is `fetching` or `building`. It takes a phase it does not know as one more of an update
    /// under way, and offers nothing.
    UpdatePhase {
        /// Nothing. `offer`, `look`, and `last` say the rest.
        Idle = "idle",
        /// The computer looks for a newer version.
        Looking = "looking",
        /// The computer brings the new version. Everything works, and the owner can leave the update.
        Fetching = "fetching",
        /// The computer builds it, which takes longest. Everything works, and the owner can leave it.
        Building = "building",
        /// The owner left the update, and the computer is putting an end to it. Everything works. It ends in
        /// `idle`, with `left`.
        Leaving = "leaving",
        /// The service stops, and starts again in the new version or in the one before. This cannot be
        /// left. A client that loses the connection now says so, and not that it has no connection. It
        /// connects again as always, and reads in the state how it ended.
        Changing = "changing",
    }
);

/// One update, from the yes to its end.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateRun {
    /// What `leaveUpdate` names it by. To try the same offer again is another run.
    pub run_id: UpdateRunId,
    /// The device that began it. Absent when it was begun at the computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<UpdateDevice>,
    /// When it began. It never changes.
    pub at: Timestamp,
}

/// The device that did something to an update.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDevice {
    pub client_id: ClientId,
    /// What it called itself then. It may have left the list of devices since. A claim, as in
    /// [`Device`](crate::Device).
    pub device_name: Text<DEVICE_NAME_MAX>,
}

/// A look for a newer version that ended.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateLook {
    pub at: Timestamp,
    /// The computer got no answer from where the versions come. An `offer` from before stays.
    pub failed: bool,
}

/// A newer version, as the owner is told of it before they say yes.
///
/// The update that [`StartUpdate`](crate::StartUpdate) begins stops for no bot. So before the second tap
/// a client says that a bot at work then stops in the middle, and how many are at work now. It counts
/// them in the bots it holds. One is at work when its activity is `thinking`, `working`, `writing`, or
/// one the client does not know. One that waits for the owner, `awaitingApproval` or `asking`, stops too,
/// and is counted apart. The numbers are of now, and no promise about the moment of the change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOffer {
    pub offer_id: UpdateOfferId,
    /// When the version was made.
    pub made_at: Timestamp,
    /// What the owner will notice, a sentence each, in the language of the owner. Shown as plain text:
    /// no markup, and no link. Empty when nothing of it shows.
    pub changes: List<Text<UPDATE_CHANGE_MAX>, UPDATE_CHANGES_MAX>,
    /// How many more there are than `changes` holds.
    pub more_changes: u32,
    /// Why this one is brought at the computer, and not from a client: `startUpdate` gets `needsComputer`.
    /// Absent when a client can start it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs_computer: Option<NeedsComputer>,
}

open_enum!(
    /// Why a newer version is brought at the computer. The computer can know it from the look on. Of one it
    /// does not know, a client says only that this version is brought at the computer.
    NeedsComputer {
        /// Three updates to this version failed or went back. Those that were left do not count.
        FailedThreeTimes = "failedThreeTimes",
        /// It asks what only somebody at the computer can answer.
        NeedsAnswer = "needsAnswer",
        /// It does not go on from the version that runs: the versions the computer follows were written
        /// again. The client warns the owner that somebody else may have done it, and says to look at the
        /// computer before going on.
        HistoryChanged = "historyChanged",
    }
);

/// How an update ended that was not left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EndedUpdate {
    /// Which it was, and who began it. A client tells by it that the update was its own.
    pub run: UpdateRun,
    /// The offer it was of. One that failed can be the offer still, and a newer one can have come.
    pub offer_id: UpdateOfferId,
    pub result: UpdateResult,
    /// Why it failed. There when the result is `failed`, and absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<UpdateProblem>,
    pub at: Timestamp,
}

open_enum!(
    /// How an update ended. `running` is the version that runs since. Of one it does not know, a client
    /// says only that the update ended, and which version runs.
    UpdateResult {
        /// The new version runs.
        Updated = "updated",
        /// It ended before the change. Nothing stopped, and nothing changed.
        Failed = "failed",
        /// The new version did not start, and the one before runs again. No conversation was lost.
        WentBack = "wentBack",
    }
);

open_enum!(
    /// Why an update failed. Of one it does not know, a client says only that it failed.
    UpdateProblem {
        /// The computer has no room for it.
        NoRoom = "noRoom",
        /// The computer lost the network on the way.
        NetworkLost = "networkLost",
        /// The new version could not be built.
        CannotBuild = "cannotBuild",
        /// The computer went off, or the updater stopped, on the way.
        Interrupted = "interrupted",
        /// The new version does not go on from the one that runs. The offer says so in `needsComputer`.
        HistoryChanged = "historyChanged",
        /// The new version asks what only somebody at the computer can answer, which nobody knew before it
        /// was fetched. The offer says so in `needsComputer`.
        NeedsComputer = "needsComputer",
    }
);

/// An update that was left before the change. Nothing stopped, and nothing changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LeftUpdate {
    pub run: UpdateRun,
    /// The device that left it. Absent when it was left at the computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<UpdateDevice>,
    /// When it ended.
    pub at: Timestamp,
}

/// A device began an update. The service writes it before anything else happens, so it is there however
/// the update ends, and also when it was left. The other devices show it, until one of them dismisses it
/// with [`DismissUpdateNotice`](crate::DismissUpdateNotice) or 30 days pass.
///
/// No notice takes the place of another. The device that left one is never shown it, cannot dismiss it, and
/// is not held by it: it is shown the oldest that another device left. A device that begins the same offer
/// again while its notice of it waits leaves no second one. An update begun at the computer leaves none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateNotice {
    /// What `dismissUpdateNotice` names it by.
    pub notice_id: UpdateNoticeId,
    /// The device that began the update.
    pub client_id: ClientId,
    /// What that device called itself then. It may have left the list of devices since. A claim, as
    /// in [`Device`](crate::Device).
    pub device_name: Text<DEVICE_NAME_MAX>,
    /// When it began the update, and the first one when it began the same offer again.
    pub at: Timestamp,
    /// How many wait behind this one, whichever device left them. It is the same number for every device, so
    /// it can count some that the reader left and is not shown.
    pub waiting: u32,
}
