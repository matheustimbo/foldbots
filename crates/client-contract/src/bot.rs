//! The space and its bots, as the owner sees them.

use crate::bounded::Text;
use crate::bounds::{BOT_JOB_MAX, BOT_NAME_MAX, BOT_ROLE_MAX, SPACE_NAME_MAX};
use crate::folder::FolderNotice;
use crate::message::MessagePreview;
use crate::open::open_enum;
use crate::scalar::{BotId, ChannelId, FolderPath, SpaceId, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The [Space](crate#glossary) as its owner sees it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SpaceProfile {
    pub name: Text<SPACE_NAME_MAX>,
}

/// One of the owner's [Spaces](crate#glossary), as the list of them shows it. Which one is on the
/// screen is each device's own to remember: no command says it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Space {
    pub space_id: SpaceId,
    pub name: Text<SPACE_NAME_MAX>,
}

/// A [Bot](crate#glossary) as its owner sees it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Bot {
    pub bot_id: BotId,
    pub name: Text<BOT_NAME_MAX>,
    /// What the bot is for, in its owner's words.
    pub role: Text<BOT_ROLE_MAX>,
    /// What the bot does, in a word or two of its owner's: "Invitations". A client shows it before
    /// the name, and the name smaller after it; without it, the name alone. One line and not
    /// [blank](crate::is_blank), which the service sees to. Two bots may have the same. It is the
    /// owner's text: a client shows it as text. Absent when the owner gave none, and
    /// from a service older than version 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<Text<BOT_JOB_MAX>>,
    pub look: Look,
    /// The owner pinned it to the top of the home screen.
    pub pinned: bool,
    pub activity: BotActivity,
    /// The space it is in. No command moves it to another. Absent from a service older than
    /// version 5, whose bots are all in the one space there is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_id: Option<SpaceId>,
    /// The owner paused it, with [`PauseBot`](crate::PauseBot), and did not resume it. The activity
    /// `paused` cannot say so: it also means that the computer cannot be reached. Absent from a
    /// service older than version 5, which does not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<bool>,
    /// The owner wrote it in a file on the computer. The app shows it, pauses it, and puts it in
    /// channels, but neither edits nor removes it: those commands get `madeInFile`. Absent from a
    /// service older than version 5, which does not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_in_file: Option<bool>,
    /// Why it cannot work until the owner does something. Absent when nothing is wrong, and from a
    /// service older than version 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trouble: Option<BotTrouble>,
    /// A device put it in a folder that already existed, and no other dismissed the notice: the oldest
    /// such one. Absent when there is none, and from a service older than version 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_notice: Option<FolderNotice>,
}

open_enum!(
    /// What keeps a bot from working. A client says of one it does not know only that the bot cannot
    /// work.
    BotTrouble {
        /// The computer does not find its folder.
        FolderGone = "folderGone",
        /// The computer could not start it.
        CannotStart = "cannotStart",
    }
);

/// A bot the owner removed. Its conversation stays to be read, with
/// [`ReadMessages`](crate::ReadMessages), and takes no message: `postMessage` gets `notFound`. It
/// is not among the state's `bots`, nor its conversation among the `channels`, and neither counts
/// against their number. Nothing brings it back, and its name is free for another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemovedBot {
    pub bot_id: BotId,
    pub name: Text<BOT_NAME_MAX>,
    /// As in [`Bot`]. Absent when the owner gave none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<Text<BOT_JOB_MAX>>,
    pub look: Look,
    /// The space its conversation is in. One that is not in the list of spaces counts as the first of
    /// them: when the owner removes a space, no event says so of each removed bot.
    pub space_id: SpaceId,
    /// Its own conversation with the owner. What it wrote in a channel stays in that channel.
    pub channel_id: ChannelId,
    pub removed_at: Timestamp,
    /// Always present. The newest message of its conversation. Null when there is none.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(required, schema_with = "crate::scalar::nullable::<MessagePreview>")]
    pub last_message: Option<MessagePreview>,
    /// As in [`Bot`]: a removal does not dismiss it, or whoever put the bot there could hide it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_notice: Option<FolderNotice>,
}

/// The name and the face of a bot that was removed, for the messages it left in a channel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BotFace {
    pub bot_id: BotId,
    pub name: Text<BOT_NAME_MAX>,
    /// As in [`Bot`]. Absent when the owner gave none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<Text<BOT_JOB_MAX>>,
    pub look: Look,
}

/// How a bot works, as the page that edits it shows. The state does not hold it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BotSettings {
    pub folder: FolderPath,
    pub acts: Acts,
    pub publishes: Publishes,
    pub strength: Strength,
}

open_enum!(
    /// Whether a bot asks before it acts on the computer. Either way it reaches only its own folder:
    /// asking is no wall.
    Acts {
        /// It works without asking.
        Directly = "directly",
        /// It asks the owner before each thing it does. Takes the ability `asksFirst`.
        AsksFirst = "asksFirst",
    }
);

open_enum!(
    /// What a bot does with what it could send out of the computer.
    Publishes {
        /// It asks before anything leaves.
        AsksAlways = "asksAlways",
        /// It prepares by itself, and asks to send.
        AsksToSend = "asksToSend",
        /// It sends without asking. Takes the ability `publishOnItsOwn`, and is refused with
        /// `loginMayNotPublish` for a bot that works on the owner's own login.
        OnItsOwn = "onItsOwn",
    }
);

open_enum!(
    /// Which model a bot works with, by what the owner wants of it. No frame names a model.
    Strength {
        Strongest = "strongest",
        Fastest = "fastest",
    }
);

open_enum!(
    /// Whether the service reaches the computer the bots run on. A client takes one it does not know
    /// as `reachable`, and lets the service answer.
    ComputerState {
        Reachable = "reachable",
        /// What asks the computer gets `computerUnreachable`. The rest works.
        Unreachable = "unreachable",
    }
);

open_enum!(
    /// A part of the contract that a service does now, so that parts can arrive one at a time. A
    /// client shows closed what it takes and the service does not list. The service answers
    /// `notOffered` to a command, or to a value in one, whose ability it does not list.
    ///
    /// Every command from version 5 on takes one, but those that work where a state shows a notice:
    /// `noticeBots`, `readFolderNotices`, `readRemovedBotNotices`, and `dismissUpdateNotice`.
    /// The field `to` of `postMessage` takes none either, and works where a channel has more than one bot.
    ///
    /// A service lists `existingFolders`, `editBots`, and `changeFolder` only together with `makeBots`:
    /// the pages that use them begin with `readFolders` and `readBotSettings`.
    Ability {
        /// `makeBot`, with a folder that is `fresh` or that it is to `make`; `readFolders`; and
        /// `readBotSettings`.
        MakeBots = "makeBots",
        /// The choice `use` of a folder, in the commands that choose one.
        ExistingFolders = "existingFolders",
        /// `editBot`, but for its `folder`.
        EditBots = "editBots",
        /// The `folder` of an `editBot`.
        ChangeFolder = "changeFolder",
        /// `pauseBot` and `resumeBot`.
        PauseBots = "pauseBots",
        /// `removeBot` and `readRemovedBots`.
        RemoveBots = "removeBots",
        /// `makeChannel`, `editChannel`, and `removeChannel`.
        Channels = "channels",
        /// `makeSpace`, `renameSpace`, and `removeSpace`.
        Spaces = "spaces",
        /// The value `asksFirst` of [`Acts`].
        AsksFirst = "asksFirst",
        /// The value `onItsOwn` of [`Publishes`].
        PublishOnItsOwn = "publishOnItsOwn",
        /// `lookForUpdate`, `startUpdate`, and `leaveUpdate`: the computer has an updater, and it
        /// answers. From version 6.
        Updates = "updates",
        /// `readTasks`, `readTask`, and `cancelTask`. From version 7.
        Tasks = "tasks",
        /// Every command about a routine, from `readRoutines` to `dismissRoutineNotice`. From version 8. It is of
        /// routines by time alone.
        Routines = "routines",
        /// The `attachments` of a `postMessage`, and `POST /upload`, which gives what they name. From version 10.
        Attachments = "attachments",
    }
);

/// What a bot's avatar looks like and how it moves. Each part comes from a closed set. The
/// client draws the avatar from these values alone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    pub shape: Shape,
    /// The body's colour. Request cards and the bot's name use it too.
    pub color: BotColor,
    pub eyes: Eyes,
    pub mouth: Mouth,
    pub cheek: Cheek,
    pub temperament: Temperament,
}

open_enum!(
    /// The outline of the body.
    Shape {
        Sprout = "sprout",
        Cat = "cat",
        Wave = "wave",
        Flame = "flame",
        Clover = "clover",
        Bolt = "bolt",
        Curl = "curl",
        Sheet = "sheet",
        Pebble = "pebble",
        Arch = "arch",
        Tent = "tent",
        Kite = "kite",
        Ears = "ears",
        Drop = "drop",
        Loaf = "loaf",
    }
);

open_enum!(
    /// A bot's colour.
    BotColor {
        Iris = "iris",
        Peach = "peach",
        Mint = "mint",
        Sky = "sky",
        Leaf = "leaf",
        Sun = "sun",
        Pitanga = "pitanga",
        Sand = "sand",
        Grape = "grape",
        Ice = "ice",
    }
);

open_enum!(
    Eyes {
        Sparkle = "sparkle",
        Moon = "moon",
        Star = "star",
        Seed = "seed",
        Round = "round",
        Oval = "oval",
        /// An upright stroke.
        Line = "line",
        Block = "block",
        Wide = "wide",
    }
);

open_enum!(
    Mouth {
        Smile = "smile",
        Double = "double",
        Dot = "dot",
        /// No mouth is drawn.
        None = "none",
        Straight = "straight",
        Smirk = "smirk",
        Frown = "frown",
    }
);

open_enum!(
    Cheek {
        Dashes = "dashes",
        Freckles = "freckles",
        Spot = "spot",
        Heart = "heart",
        /// No mark is drawn.
        Plain = "plain",
        Glasses = "glasses",
        Brows = "brows",
        /// A darker strip down the left side.
        Crease = "crease",
        /// A lighter band above the eyes.
        Band = "band",
    }
);

open_enum!(
    /// How the avatar moves and reacts to the owner.
    Temperament {
        Calm = "calm",
        Shy = "shy",
        Lively = "lively",
        Curious = "curious",
    }
);

open_enum!(
    /// What a bot is doing now. The avatar shows it. A value this build does not know is shown
    /// as an activity it cannot name, never as `idle`.
    BotActivity {
        /// Nothing in progress. The bot is free.
        Idle = "idle",
        /// The model is reasoning before it acts or writes.
        Thinking = "thinking",
        /// The bot runs a command, reads, or changes files.
        Working = "working",
        /// The bot is writing a message.
        Writing = "writing",
        /// The bot waits for the owner to approve something.
        AwaitingApproval = "awaitingApproval",
        /// The bot waits for the owner to answer a question.
        Asking = "asking",
        /// The bot finished what it was asked.
        Done = "done",
        /// The bot is paused, or the machine it runs on cannot be reached.
        Paused = "paused",
        /// The last thing the bot tried failed.
        Error = "error",
        /// The model's usage limit was reached. The bot waits for it to reset, and the owner
        /// need not act.
        RateLimited = "rateLimited",
    }
);
