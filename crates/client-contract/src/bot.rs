//! The space and its bots, as the owner sees them.

use crate::bounded::Text;
use crate::bounds::{BOT_JOB_MAX, BOT_NAME_MAX, BOT_ROLE_MAX, SPACE_NAME_MAX};
use crate::open::open_enum;
use crate::scalar::BotId;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The [Space](crate#glossary) as its owner sees it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SpaceProfile {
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
}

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
