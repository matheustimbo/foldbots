//! The bots the owner declares in the configuration, and what the list does to the space.

use crate::reports::set_activity;
use crate::space::{Tx, is_one_line, json, new_id};
use crate::store::StoreError;
use client_contract::bounds::{BOT_JOB_MAX, BOT_NAME_MAX, BOT_ROLE_MAX, BOTS_MAX, CHANNELS_MAX};
use client_contract::*;
use rusqlite::{OptionalExtension, params};
use serde::de::value::MapAccessDeserializer;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::fmt;
use std::marker::PhantomData;
use std::ops::RangeInclusive;

/// The most characters of a bot's id. The node service, whose file names the same bot, takes no
/// longer one.
const BOT_ID_MAX: usize = 32;

/// What the owner's file says of one bot.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DeclaredBot {
    /// The bot's name in every file, for good: another id is another bot.
    pub id: BotId,
    pub name: Text<BOT_NAME_MAX>,
    /// What the bot is for, in its owner's words.
    pub role: Text<BOT_ROLE_MAX>,
    /// What it does, in a word or two.
    pub job: Option<Text<BOT_JOB_MAX>>,
    #[serde(deserialize_with = "look")]
    pub look: Look,
}

/// A `T` written with its fields named. serde takes a struct from a list too, each field by its
/// place, and a place says nothing to who reads the file.
pub(crate) struct Named<T>(pub T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Fields<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Fields<T> {
            type Value = T;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, fields: A) -> Result<T, A::Error> {
                T::deserialize(MapAccessDeserializer::new(fields))
            }
        }
        d.deserialize_map(Fields(PhantomData)).map(Self)
    }
}

fn look<'de, D: Deserializer<'de>>(d: D) -> Result<Look, D::Error> {
    #[derive(Deserialize)]
    #[serde(transparent)]
    struct Declared(#[serde(with = "LookFields")] Look);
    Named::deserialize(d).map(|Named(Declared(look))| look)
}

/// The contract's look, read as the owner's own file: a field it does not have is a mistake.
#[derive(Deserialize)]
#[serde(remote = "Look", deny_unknown_fields)]
struct LookFields {
    shape: Shape,
    color: BotColor,
    eyes: Eyes,
    mouth: Mouth,
    cheek: Cheek,
    temperament: Temperament,
}

/// A list of bots a space can have: each with an id of its own, a name, a role, and a look that is
/// all known.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(try_from = "Vec<Named<DeclaredBot>>")]
pub struct Bots(Vec<DeclaredBot>);

/// What is wrong with a list. It says where, counted from 1, and never what the file holds there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BadBots {
    #[error("`bots` holds more than {BOTS_MAX} bots")]
    TooMany,
    #[error("bot {0} of `bots`: {1}")]
    Bot(usize, &'static str),
    #[error("bots {0} and {1} of `bots` have the same id, capitals aside")]
    SameId(usize, usize),
}

impl TryFrom<Vec<Named<DeclaredBot>>> for Bots {
    type Error = BadBots;

    fn try_from(bots: Vec<Named<DeclaredBot>>) -> Result<Self, BadBots> {
        let bots: Vec<_> = bots.into_iter().map(|Named(bot)| bot).collect();
        bots.try_into()
    }
}

impl TryFrom<Vec<DeclaredBot>> for Bots {
    type Error = BadBots;

    fn try_from(bots: Vec<DeclaredBot>) -> Result<Self, BadBots> {
        if bots.len() > BOTS_MAX {
            return Err(BadBots::TooMany);
        }
        for (at, bot) in (1..).zip(&bots) {
            if let Some(wrong) = wrong_with(bot) {
                return Err(BadBots::Bot(at, wrong));
            }
            let same = |other: &DeclaredBot| other.id.0.eq_ignore_ascii_case(&bot.id.0);
            if let Some(first) = bots[..at - 1].iter().position(same) {
                return Err(BadBots::SameId(first + 1, at));
            }
        }
        Ok(Self(bots))
    }
}

/// The characters that reorder the text around them, as the contract names them for what an owner
/// approves, and two of no width, U+200B and U+FEFF.
const HIDING: [RangeInclusive<char>; 6] = [
    '\u{61C}'..='\u{61C}',
    '\u{200B}'..='\u{200B}',
    '\u{200E}'..='\u{200F}',
    '\u{202A}'..='\u{202E}',
    '\u{2066}'..='\u{2069}',
    '\u{FEFF}'..='\u{FEFF}',
];

/// No control character but a line feed, since a terminal could obey one, and none of [`HIDING`]. It is
/// not all that shows nothing: U+200D, which joins emoji, is taken, and so are rarer ones such as U+2060.
fn is_plain(text: &str) -> bool {
    let bad = |c: char| (c.is_control() && c != '\n') || HIDING.iter().any(|r| r.contains(&c));
    !text.chars().any(bad)
}

fn is_label(text: &str) -> bool {
    is_one_line(text) && is_plain(text)
}

fn wrong_with(bot: &DeclaredBot) -> Option<&'static str> {
    let id = bot.id.0.as_bytes();
    let plain = |b: &u8| b.is_ascii_alphanumeric() || b"-_".contains(b);
    let look = &bot.look;
    let wrongs = [
        (
            !(1..=BOT_ID_MAX).contains(&id.len())
                || !id.iter().all(plain)
                || !id[0].is_ascii_alphanumeric(),
            "its `id` is not 1 to 32 ASCII letters, digits, - and _, starting with a letter or a digit",
        ),
        (
            !is_label(&bot.name),
            "its `name` is blank, or holds a line break, a control character, or one that hides or reorders text",
        ),
        (
            is_blank(&bot.role) || !is_plain(&bot.role),
            "its `role` is blank, or holds a control character, or one that hides or reorders text",
        ),
        (
            bot.job.as_ref().is_some_and(|job| !is_label(job)),
            "its `job` is blank, or holds a line break, a control character, or one that hides or reorders text",
        ),
        (
            matches!(look.shape, Shape::Unknown(_)),
            "no `shape` has that name",
        ),
        (
            matches!(look.color, BotColor::Unknown(_)),
            "no `color` has that name",
        ),
        (
            matches!(look.eyes, Eyes::Unknown(_)),
            "no `eyes` have that name",
        ),
        (
            matches!(look.mouth, Mouth::Unknown(_)),
            "no `mouth` has that name",
        ),
        (
            matches!(look.cheek, Cheek::Unknown(_)),
            "no `cheek` has that name",
        ),
        (
            matches!(look.temperament, Temperament::Unknown(_)),
            "no `temperament` has that name",
        ),
    ];
    wrongs
        .into_iter()
        .find_map(|(wrong, why)| wrong.then_some(why))
}

impl Bots {
    pub fn iter(&self) -> std::slice::Iter<'_, DeclaredBot> {
        self.0.iter()
    }

    /// Makes the space's bots those of the list, whatever an earlier run left. A bot the space does
    /// not have is added, with a channel of its own. One it has gets what the list says of it. One
    /// that is not on the list stays with all it holds, and is paused. Returns how many those are.
    ///
    /// An id the space has with other capitals is refused: the owner means the bot it has, or would
    /// have two that the node service takes for one.
    pub(crate) fn apply(&self, tx: &mut Tx<'_>) -> Result<usize, StoreError> {
        for (at, declared) in (1..).zip(&self.0) {
            match tx.bot(&declared.id)? {
                Some(held) => change(tx, declared, held)?,
                None if has_in_other_capitals(tx, &declared.id)? => {
                    return Err(StoreError::OtherCapitals(at));
                }
                None => add(tx, declared)?,
            }
        }
        for (what, table, most) in [
            ("bots", "bots", BOTS_MAX),
            ("channels", "channels", CHANNELS_MAX),
        ] {
            let found: i64 =
                tx.sql
                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?;
            if found > most as i64 {
                return Err(StoreError::TooMany { what, found, most });
            }
        }
        let mut left = tx.bot_ids()?;
        left.retain(|bot| self.iter().all(|declared| declared.id != *bot));
        for bot in &left {
            set_activity(tx, bot, &BotActivity::Paused)?;
        }
        Ok(left.len())
    }
}

fn has_in_other_capitals(tx: &Tx<'_>, id: &BotId) -> rusqlite::Result<bool> {
    let held = "SELECT 1 FROM bots WHERE bot_id = ?1 COLLATE NOCASE AND bot_id <> ?1";
    let held = tx.sql.query_row(held, [&id.0], |_| Ok(())).optional()?;
    Ok(held.is_some())
}

fn change(tx: &mut Tx<'_>, declared: &DeclaredBot, held: Bot) -> rusqlite::Result<()> {
    let DeclaredBot {
        id,
        name,
        role,
        job,
        look,
    } = declared.clone();
    let bot = Bot {
        name,
        role,
        job,
        look,
        ..held.clone()
    };
    if bot == held {
        return Ok(());
    }
    tx.sql.execute(
        "UPDATE bots SET name = ?2, role = ?3, job = ?4, look = ?5 WHERE bot_id = ?1",
        params![
            id.0,
            bot.name.as_str(),
            bot.role.as_str(),
            bot.job.as_ref().map(|job| job.as_str()),
            json(&bot.look)?
        ],
    )?;
    tx.emit(Event::BotChanged(BotChanged { bot })).map(drop)
}

/// No event says that a bot is new: the contract has none, and no client is connected yet. Each
/// reads the state when it connects.
fn add(tx: &Tx<'_>, bot: &DeclaredBot) -> rusqlite::Result<()> {
    tx.sql.execute(
        "INSERT INTO bots (bot_id, name, role, job, look, pinned, activity)
         VALUES (?1, ?2, ?3, ?4, ?5, FALSE, ?6)",
        params![
            bot.id.0,
            bot.name.as_str(),
            bot.role.as_str(),
            bot.job.as_ref().map(|job| job.as_str()),
            json(&bot.look)?,
            json(&BotActivity::Idle)?
        ],
    )?;
    let channel = new_id("ch");
    tx.sql
        .execute("INSERT INTO channels (channel_id) VALUES (?1)", [&channel])?;
    tx.sql.execute(
        "INSERT INTO channel_bots (channel_id, ord, bot_id) VALUES (?1, 0, ?2)",
        [&channel, &bot.id.0],
    )?;
    Ok(())
}
