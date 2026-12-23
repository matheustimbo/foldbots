//! Updating FoldBots from a client: the version that runs, a newer one the owner can bring, how far
//! that is, how the last one ended, and which device began it.
//!
//! No client says what is brought. The computer looks in the one place its owner set up, and an
//! [`UpdateOfferId`] only says which offer the owner saw. Nothing here names that place, a commit, a
//! path, or a line of a build's log.

use crate::bounded::{List, Text};
use crate::bounds::{DEVICE_NAME_MAX, UPDATE_CHANGE_MAX, UPDATE_CHANGES_MAX};
use crate::open::open_enum;
use crate::scalar::{ClientId, RunningVersionId, Timestamp, UpdateNoticeId, UpdateOfferId};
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
    /// When this phase began. A client that finds `changing` old, against the `at` of the frame that
    /// brought it, says that it takes longer than it should.
    pub since: Timestamp,
    /// How the last look for a newer version ended. Absent when nobody looked since the service
    /// started. One that got an answer and left no `offer` means that nothing is newer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<UpdateLook>,
    /// The newer version there is. While an update is under way it is the one being brought, and it does
    /// not change. Absent when none is known, and once it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer: Option<UpdateOffer>,
    /// How the last update ended. Absent when there was none, and while one is under way. An update that
    /// was left leaves none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<EndedUpdate>,
    /// The oldest notice that waits. Absent when none does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<UpdateNotice>,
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
    /// What is being done about a newer version. An update is under way from `fetching` to `changing`.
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
        /// The service stops, and starts again in the new version or in the one before. This cannot be
        /// left. A client that loses the connection now says so, and not that it has no connection. It
        /// connects again as always, and reads in the state how it ended.
        Changing = "changing",
    }
);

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
/// them in the bots it holds: every one whose activity is `thinking`, `working`, `writing`,
/// `awaitingApproval`, `asking`, or one it does not know. The number is of now, and no promise about the
/// moment of the change.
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
    /// This one is brought at the computer, and not from a client: it failed three times, it asks what
    /// only somebody at the computer can answer, or the versions the computer follows no longer lead to
    /// it. `startUpdate` gets `needsComputer`.
    pub needs_computer: bool,
}

/// How an update ended.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EndedUpdate {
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
        /// The versions the computer follows no longer lead from the one that runs to this one. The owner
        /// looks at the computer first.
        HistoryChanged = "historyChanged",
        /// The new version asks what only somebody at the computer can answer, which nobody knew before it
        /// was fetched. The offer has `needsComputer` from then on.
        NeedsComputer = "needsComputer",
    }
);

/// A device began an update. The service writes it before anything else happens, so it is there however
/// the update ends, and also when it was left. Every other device shows it, until one of them dismisses
/// it with [`DismissUpdateNotice`](crate::DismissUpdateNotice) or 30 days pass.
///
/// No notice takes the place of another. The wire shows the oldest that waits, and how many wait behind
/// it. A device that begins the same offer again while its notice of it waits leaves no second one.
///
/// As with a [`FolderNotice`](crate::FolderNotice), the device that left the one shown shows it only
/// while others wait behind it, because another device can have left those. It reads them with
/// [`ReadUpdateNotices`](crate::ReadUpdateNotices). An update begun at the computer leaves none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateNotice {
    /// What `dismissUpdateNotice` names it by.
    pub notice_id: UpdateNoticeId,
    /// The device that began the update. It cannot dismiss the notice.
    pub client_id: ClientId,
    /// What that device called itself then. It may have left the list of devices since. A claim, as
    /// in [`Device`](crate::Device).
    pub device_name: Text<DEVICE_NAME_MAX>,
    pub at: Timestamp,
    /// How many wait behind this one.
    pub waiting: u32,
}
