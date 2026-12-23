//! The folder a bot works in, as a client may see it: named from the owner's home on, never by its
//! real path.

use crate::bot::BotFace;
use crate::bounded::Text;
use crate::bounds::DEVICE_NAME_MAX;
use crate::open::{Member, UnknownMember, open_enum};
use crate::scalar::{
    BotId, ClientId, FolderName, FolderNoticeId, FolderPath, NewFolderName, Timestamp,
};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};

/// Where a bot is to work, as the owner chose. Only the computer can say whether the folder will
/// do: it answers `folderRefused`, with a [`FolderProblem`].
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FolderChoice {
    Fresh(FreshFolder),
    Make(MakeFolder),
    Use(UseFolder),
    /// A kind this build does not know. Keeps every field that arrived. The service answers
    /// `unknownCommand`.
    #[serde(untagged)]
    Unknown(UnknownMember),
}

/// A new, empty folder inside `FoldBots`, the folder of the owner's home where bots get theirs. One
/// of that name may exist: the computer then puts a number after it, as in `convites-2`, and the
/// answer says the name it has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FreshFolder {
    pub name: NewFolderName,
}

/// A new, empty folder at a path the owner chose. It must not exist (`exists`), and the folder that
/// is to hold it must (`missing`). It is made with the bot, and gone if the bot fails: no command
/// only makes a folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MakeFolder {
    pub path: FolderPath,
}

/// A folder that exists. The bot works on the owner's own files, not on a copy. It takes the
/// ability [`ExistingFolders`](crate::Ability::ExistingFolders), and leaves a [`FolderNotice`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UseFolder {
    pub path: FolderPath,
}

impl<'de> Deserialize<'de> for FolderChoice {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let member = Member::read(d, "kind")?;
        Ok(match member.kind.as_str() {
            "fresh" => Self::Fresh(member.known()?),
            "make" => Self::Make(member.known()?),
            "use" => Self::Use(member.known()?),
            _ => Self::Unknown(member.unknown(crate::bounds::UNKNOWN_FOLDER_CHOICE)?),
        })
    }
}

/// One folder, as [`FoldersRead`](crate::FoldersRead) lists it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FolderEntry {
    /// Its name alone, not its path.
    pub name: FolderName,
    pub state: FolderState,
    /// It is a git project. The page then tells the owner to see what the bot changed before using
    /// git in it. Nothing else about the repository is told.
    pub git: bool,
    /// The bot that has it. There when the state is `takenByBot`, and absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<BotId>,
}

open_enum!(
    /// What the owner can do with a folder of the list. One in a state the client does not know can
    /// be neither opened nor chosen.
    FolderState {
        /// It can be opened, and chosen for a bot.
        Free = "free",
        /// A folder inside it is a bot's. It can be opened, to choose one inside it, and not chosen.
        HoldsBot = "holdsBot",
        /// It can be opened, to choose one inside it, and not chosen, for any other reason: it is of
        /// the first level of the home, for one.
        OpenOnly = "openOnly",
        /// A bot has it. It can be neither opened nor chosen.
        TakenByBot = "takenByBot",
    }
);

/// A device put a bot in a folder that already existed, by making the bot or by changing its
/// folder. Who holds an authorised device can reach the files of every ordinary folder that way, so
/// every other device shows the notice until one of them dismisses it with
/// [`NoticeBots`](crate::NoticeBots). A folder made for the bot leaves none.
///
/// No notice takes the place of another, or whoever moved the bot again could hide where it was. The
/// service keeps those of a bot in the order they happened. The wire shows the oldest one that was
/// not dismissed, and how many wait behind it. To dismiss it brings the next. A bot has at most
/// [`FOLDER_NOTICES_MAX`](crate::bounds::FOLDER_NOTICES_MAX), and then the service refuses to put it
/// in one more folder that exists, with `noticesFull`. A folder made for it still works.
///
/// A notice is there also when the space has one device alone, which cannot dismiss it: the next one
/// the owner authorises shows it. It outlives its device, and the bot's removal: a client finds it
/// on a [`Bot`](crate::Bot), on a [`RemovedBot`](crate::RemovedBot), and in a [`RemovedBotNotice`],
/// and shows every one it is told of, once for each bot.
///
/// A client that shows one with `waiting` above zero offers to show those that wait, which it reads with
/// [`ReadFolderNotices`](crate::ReadFolderNotices). The device that left the one shown shows it only
/// while others wait behind it, because another device can have left those. It says that the one shown
/// is dismissed on another device.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FolderNotice {
    /// What `noticeBots` names it by. Its `at` would not do: two can have the same, when the service's
    /// clock goes back.
    pub notice_id: FolderNoticeId,
    /// The device that put the bot there. It cannot dismiss the notice.
    pub client_id: ClientId,
    /// What that device called itself then. It may have left the list of devices since. A claim, as
    /// in [`Device`](crate::Device).
    pub device_name: Text<DEVICE_NAME_MAX>,
    /// The folder, by its last name alone, as it was then. A removed bot has it nowhere else.
    pub folder_name: FolderName,
    pub at: Timestamp,
    /// How many of the same bot wait behind this one.
    pub waiting: u32,
}

/// The notice of a bot that was removed, with what a client needs to show it and to dismiss it. It
/// travels apart from the removed bots, because a client is told of the last of those alone: whoever
/// put a bot in a folder could remove it, and then others, until no device was told.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemovedBotNotice {
    pub bot: BotFace,
    pub notice: FolderNotice,
}

/// A notice the owner saw, and the bot it is about.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SeenNotice {
    pub bot_id: BotId,
    pub notice_id: FolderNoticeId,
}

open_enum!(
    /// Why the computer does not take a folder for a bot. A client says of one it does not know only
    /// that this folder will not do.
    FolderProblem {
        /// It does not exist, or the one that is to hold it does not.
        Missing = "missing",
        /// It exists, and the owner asked for a new one.
        Exists = "exists",
        /// It is a folder of the first level of the home. The owner chooses one inside it.
        TopFolder = "topFolder",
        /// A bot has it, or has one inside it or around it. `botId` says which.
        TakenByBot = "takenByBot",
        /// The computer never gives it to a bot. A hidden folder gets this whether it exists or
        /// not, so that nobody learns what is there by trying.
        NotAllowed = "notAllowed",
        /// Another user of the computer can write in it, or in one around it.
        OthersCanWrite = "othersCanWrite",
        /// A bot cannot work in it, for any other reason.
        CannotWork = "cannotWork",
    }
);
