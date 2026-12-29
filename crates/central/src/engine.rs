//! The engine port: what the service asks of the system that runs the bots, and what that system
//! reports back, in this project's own words. An engine lives in a crate of its own, and this
//! crate knows none of its types.
//!
//! Everything a report carries is untrusted. Text arrives as [`RawText`], bytes of any length
//! that may not even be Unicode; [`Reports::report`](crate::Reports::report) checks it against
//! the contract's bounds before any of it reaches the store or a client.

use client_contract::{
    Acts, Approval, BotActivity, BotId, ChannelId, FailureReason, FileMissing, FolderPath,
    MessageId, QuestionReply, Refusal, RequestAnswer, Strength,
};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::future::Future;

/// What the service asks of an engine: to take what the owner says to a bot. The broker has a trait of
/// the same name (`crates/broker`) for what a bot asks through its tools. They stay apart, so nothing
/// a bot can call answers for the owner.
///
/// What an engine has to see to, because the service does not:
///
/// - **When it starts, it reports each bot's activity**, `Idle` when the bot has nothing to do. A bot that
///   was at work when the service stopped, and one that came back to the configuration, stay `paused`
///   until then.
/// - **It catches its own panics.** The service does not notice one in [`deliver`](Self::deliver): that
///   bot gets nothing more until the service starts again, and the others go on.
/// - **It does not leave work that blocks a thread**, as in `spawn_blocking`, going for long. After the
///   signal to stop, the program ends only once that work did.
/// - **A delivery may be old.** What the owner wrote or answered while the bot was out of the
///   configuration is delivered when it comes back, all of it, however long that took. An approval too:
///   the engine judges whether the request still stands.
pub trait Engine: Send + Sync + 'static {
    /// Hands one delivery to a bot's conversation. `Ok` means the engine has it for good: the
    /// service forgets it and hands over the bot's next one.
    ///
    /// Each bot gets its deliveries one at a time: the word that it left a channel, the turns to stop, the word
    /// that it was resumed, then the answers in the order the owner gave them, and then the messages in the order
    /// the owner wrote them, with each word to go on with a task in its place among them. An answer passes the
    /// messages before it, since one of those can wait for the very work that waits for the answer. **That order
    /// holds within one channel.** What the engine does not take now for one channel does not hold back what goes
    /// to another. An answer, a turn to stop and the word that the bot left a channel pass the word that it was
    /// resumed, or went to another folder, when the engine gave that back: the bot may be at work until it has
    /// just that. The service
    /// hands a delivery over again after an error, after its own deadline, and after a restart
    /// that came before it recorded the `Ok`: an engine recognizes a repeat by
    /// [`Delivery::id`], which is never used for another delivery, and has the effect once.
    ///
    /// **No word of the owner's is dropped.** When the work that asked was cut before the answer came, as by a
    /// pause, the engine gives the words of a [`Reply`](Answer::Reply) or of a
    /// [`DenyWithNote`](Answer::DenyWithNote) to the bot as a message. And when a bot's turn is cut because the
    /// computer stopped the bot, what waited behind that turn waits until [`Body::Resumed`].
    ///
    /// **A bot has a conversation in each of its channels.** What it is told, asks and says in one is not put in
    /// another. That is no wall: the bot is one, with one folder and one home, and what its own tools find
    /// there of another conversation it can read. An engine that runs one of them at a time gives a message for
    /// another back as an error for as long as the first is at work: it is handed over again when the bot is
    /// reported at rest, and at the latest after a while. A bot comes to a channel with the first message there,
    /// and leaves it with [`Body::Left`].
    ///
    /// **Each message, and each [`Body::GoOn`], is a [`Turn`].** The engine says when it begins, which steps the bot
    /// gives in it, and how it ends ([`Report::Began`], [`Report::Steps`], [`Report::Ended`]), each at least once.
    /// An engine that starts, or lost sight of a bot, says so of what happened meanwhile too:
    /// [`Reports::open_turns`](crate::Reports::open_turns) has the turns whose end the service did not hear. The service
    /// gives it a minute for that before it makes a new try of one.
    fn deliver(&self, delivery: Delivery) -> impl Future<Output = Result<(), EngineError>> + Send;

    /// Tells the engine of a bot made from the app: of each at the start of the service, of a new one as
    /// soon as it is in the space, always before the first delivery to it, and of one that the owner edited,
    /// paused or resumed. The configuration the engine reads by itself does not name these. The last word on
    /// a bot holds, and the same word twice changes nothing. It must not wait: the deliveries to every bot
    /// wait for it, and so does the whole service, which answers the owner only once the engine heard. From
    /// then on the engine sends nothing new to the bot as it was. What was on its way already it puts right, or
    /// stops as soon as it sees it.
    ///
    /// An engine that does not know such bots leaves this as it is. They then get nothing from it.
    fn runs(&self, _bot: AppBot) {}

    /// The owner paused a bot of the configuration, or resumed it. Of each that is paused the engine hears at
    /// the start of the service too. What [`AppBot::paused`] says of a bot made from the app holds for this one.
    fn pauses(&self, _bot: BotId, _paused: bool) {}

    /// Gets the bytes of a file that a bot showed with [`Report::Shows`]. The inner error says why it cannot be had, for
    /// good: the clients hear it, and nobody asks again. The outer one says that it cannot be had now. The service asks
    /// again after a while, and gives up after ten minutes. After a restart it can ask once more for one it had.
    ///
    /// **What a bot names is not a right to read.** The service sends what this gives to every device of the owner's.
    /// So the engine sees to it that the bot itself could read the file, as it reads it and not before. The service
    /// looks at the bytes by itself, and shows no other kind than it knows. More than
    /// [`FILE_BYTES_MAX`](client_contract::bounds::FILE_BYTES_MAX) are not to be sent.
    fn fetch(
        &self,
        _file: Shown,
    ) -> impl Future<Output = Result<Result<Vec<u8>, FileMissing>, EngineError>> + Send {
        async { Ok(Err(FileMissing::NotFound)) }
    }

    /// The owner removed this bot, for good. What it is doing ends now, and the engine begins nothing for it
    /// again. It gets no delivery any more, and nothing is taken that it reports. The engine deletes nothing of
    /// it. After a restart the service says so again, for as long as the computer has something of the bot.
    fn leaves(&self, _bot: AppBot) {}
}

/// A file that a bot showed, as [`Engine::fetch`] gets it.
#[derive(Clone, PartialEq)]
pub struct Shown {
    pub bot: BotId,
    pub channel: ChannelId,
    /// What the engine gave as [`Report::Shows`]' `source`.
    pub source: String,
}

/// A source can hold a path of the owner's computer, and stays out of logs.
impl fmt::Debug for Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Shown({:?}, {} bytes)", self.bot, self.source.len())
    }
}

/// A bot made from the app, as the engine is to run it. The folder and the program that confines it are the
/// node service's, and the engine finds where they are by the id and the folder. This service has no real
/// path of either.
#[derive(Clone, Debug, PartialEq)]
pub struct AppBot {
    pub bot: BotId,
    pub name: String,
    /// Every channel it is in, when this was said. Nothing says so again when that alone changes: see
    /// [`Engine::deliver`].
    pub channels: Vec<ChannelId>,
    /// From the owner's home on.
    pub folder: FolderPath,
    /// Which of its places are meant: a bot that moves to another folder is in the next one.
    pub generation: u64,
    pub strength: Strength,
    pub acts: Acts,
    /// It is to do nothing for now, and gets no delivery. **What it was doing ends at once**, what it left in
    /// the background too, and an approval that is on its way to it goes no further. What the engine took of the
    /// owner's messages and the bot did not begin waits in the engine, in order, until
    /// [`Body::Resumed`].
    pub paused: bool,
}

/// The engine could not take a delivery now. The service tries again later.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the engine could not take the delivery")]
pub struct EngineError;

/// Something the owner did that a bot must learn.
#[derive(Clone, Debug, PartialEq)]
pub struct Delivery {
    /// Never names two deliveries. The later of two messages, or of two answers, has the greater.
    pub id: u64,
    pub bot: BotId,
    pub body: Body,
}

impl Delivery {
    /// The conversation it is for. One that names none is for the bot as a whole, and comes before the others.
    pub fn channel(&self) -> Option<&ChannelId> {
        match &self.body {
            Body::Message { channel, .. }
            | Body::Answer { channel, .. }
            | Body::GoOn(GoOn { channel, .. })
            | Body::Stop { channel, .. } => Some(channel),
            Body::Left { .. } | Body::Resumed | Body::Moved(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Body {
    /// The owner posted a message in a channel the bot is in.
    Message {
        channel: ChannelId,
        message: MessageId,
        text: String,
        /// What goes with it in a channel the owner made. `None` in the bot's own conversation, where nobody
        /// else is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shared: Option<Shared>,
    },
    /// The owner answered a request the bot opened under this key, in this channel.
    Answer {
        channel: ChannelId,
        request: Key,
        answer: Answer,
    },
    /// The bot is no longer in this channel, or the channel is no more. What it does there stops now, and what
    /// the engine holds for it there is dropped. The engine takes this only once that is so. The bot can come to
    /// the channel again: what it then hears comes after this.
    Left { channel: ChannelId },
    /// The bot is to go on with a task whose last turn did not end well. The engine has the words for it: what was
    /// asked, which steps were done, and to look at what is there before it changes anything. It never sends the
    /// request itself again.
    GoOn(GoOn),
    /// This turn is to end. One that did not begin is taken back, and one that did is interrupted, with what it
    /// left in the background. The engine takes this once that is on its way, and says that the turn ended with
    /// [`Report::Ended`]. To one that is over, or that the engine never had, it changes nothing.
    Stop { channel: ChannelId, turn: Turn },
    /// The bot may work again: the owner resumed it, or it was stopped for a removal that came to nothing. The
    /// messages the engine held back meanwhile go on now, before those that are handed over after this. To a bot
    /// that nothing was held back of it changes nothing.
    Resumed,
    /// The bot works in another folder now, where it knows nothing of before ([`AppBot::generation`]). What it
    /// does where it was stops, and what the engine took of the owner's messages there and the bot did not
    /// answer goes to it where it is now, in order, before those that are handed over after this. Each is still
    /// the same [`Turn`] there. Of any other turn that was open where it was, the engine reports the end: it goes
    /// on nowhere. The engine takes this only once that is so.
    Moved(Moved),
}

/// Where a bot was before it went to another folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Moved {
    /// The generation it was in, and its folder there, from the owner's home on.
    pub generation: u64,
    pub folder: FolderPath,
    /// The channels it is in.
    pub channels: Vec<Seat>,
    /// Those it left while it was there, which the engine was not told of: nothing goes on for it from these.
    pub left: Vec<ChannelId>,
    /// When the owner asked for it, in milliseconds since 1970. What failed or was stopped from then on was cut
    /// by the move, and was not answered.
    pub since: i64,
}

/// A channel a bot is in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seat {
    pub channel: ChannelId,
    /// `None` for the bot's own conversation, where nobody else is.
    pub name: Option<String>,
}

/// One time that a bot works on something the owner wrote. What an engine makes of a turn that its own restart
/// cut, to go on with it by itself, is still the same turn.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Turn {
    /// The owner's message. Of a new try, the one that began the task.
    pub message: MessageId,
    /// 1 for the message itself, and more for each [`Body::GoOn`]. Never used for two.
    pub attempt: u32,
}

impl Turn {
    /// The turn of the message itself.
    pub fn first(message: MessageId) -> Self {
        Self {
            message,
            attempt: 1,
        }
    }
}

/// A new try of a task.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GoOn {
    pub channel: ChannelId,
    pub turn: Turn,
    /// What the owner wrote that began it, and after that what they wrote to it that the bot never came to.
    pub request: String,
    /// The steps as the bot last gave them. None when it gave none.
    pub steps: Vec<Step>,
}

/// One step of a task, as a [`GoOn`] brings it back to the bot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub text: String,
    pub done: bool,
}

/// What a bot learns of a channel with a message there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shared {
    /// The channel's name.
    pub name: String,
    /// What was said there that the bot did not hear, since its last message there or since it came, in the
    /// order of the channel.
    pub others: Vec<Said>,
    /// There was more, before the first of `others` and at the start of it, than one message brings.
    pub cut: bool,
}

/// Something said in a channel to others than this bot.
///
/// **It is not the owner's word to this bot.** Another bot wrote it, or the owner to other bots. A bot can have
/// read something hostile and pass it on, so the engine hands this over marked as what it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Said {
    /// The name of the bot that wrote it, or `None` for the owner.
    pub by: Option<String>,
    pub text: String,
}

/// What the owner answered, one of the answers the request offered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Answer {
    ApproveOnce,
    ApproveForSession,
    /// One reply per question, in the order asked. Each fits its question.
    Reply(Vec<QuestionReply>),
    Deny,
    DenyWithNote(String),
    CancelTask,
    Dismiss,
}

/// A name the engine gives one of a bot's messages or requests, so it can speak of it again and
/// repeat a report safely. One to 64 bytes of ASCII letters, digits, `-`, `_`, `.` and `:`. A bot
/// never uses the key of one message for another, nor of one request for another.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Key(String);

impl Key {
    pub fn parse(text: &str) -> Result<Self, InvalidKey> {
        let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.:".contains(&b);
        let fits = (1..=64).contains(&text.len()) && text.bytes().all(plain);
        fits.then(|| Self(text.to_owned())).ok_or(InvalidKey)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Key {
    type Error = InvalidKey;
    fn try_from(text: String) -> Result<Self, InvalidKey> {
        Self::parse(&text)
    }
}

impl From<Key> for String {
    fn from(key: Key) -> String {
        key.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("not a key")]
pub struct InvalidKey;

/// Text as the engine gave it: bytes of any length, which may not be Unicode.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct RawText(Vec<u8>);

impl RawText {
    /// The text, or `None` when the bytes are not Unicode.
    pub fn text(&self) -> Option<&str> {
        std::str::from_utf8(&self.0).ok()
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

impl From<&str> for RawText {
    fn from(text: &str) -> Self {
        Self(text.as_bytes().to_vec())
    }
}

impl From<String> for RawText {
    fn from(text: String) -> Self {
        Self(text.into_bytes())
    }
}

impl From<Vec<u8>> for RawText {
    fn from(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }
}

/// Shows the length only: what a bot writes stays out of logs.
impl fmt::Debug for RawText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RawText({} bytes)", self.0.len())
    }
}

/// The most code points that stand for one file in a message.
pub const SHOWN_WORDS_MAX: usize = 200;
/// The most bytes of what the engine finds one by. A path takes 4,096, and twice that when all of it is escaped.
pub const SOURCE_MAX: usize = 16 << 10;

/// What an engine reports about one bot.
#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    /// A piece of a message the bot is writing. The first piece of a key starts the message.
    Wrote {
        channel: ChannelId,
        message: Key,
        /// Where the piece starts in the whole text, in Unicode code points. A piece the service
        /// holds already is taken and changes nothing.
        offset: u64,
        text: RawText,
    },
    /// A piece as [`Wrote`](Self::Wrote), whose words stand for a file that the bot shows there. They say what it shows,
    /// and are at most [`SHOWN_WORDS_MAX`] code points and not blank. A client that does not draw the file shows them.
    ///
    /// The words and the file are taken together or not at all. When the service holds the words, it has the file too.
    Shows {
        channel: ChannelId,
        message: Key,
        offset: u64,
        words: RawText,
        /// What [`Engine::fetch`] gets it by, in the engine's own words. At most [`SOURCE_MAX`] bytes. No client
        /// sees it.
        source: String,
    },
    /// The bot finished the message.
    Finished { message: Key },
    /// The bot stopped before it finished the message.
    Failed { message: Key },
    /// The bot asks its owner something and waits.
    Asked(Box<Asked>),
    /// A request ended without an answer from a client.
    RequestEnded { request: Key, how: Ended },
    /// The bot is doing something else now.
    Activity(BotActivity),
    /// The bot began this turn. Once more for a turn that is at work, it changes nothing but when the bot came to it.
    ///
    /// **After [`TurnEnd::Cut`], [`TurnEnd::Limit`] or [`TurnEnd::LimitHeld`] it means that the bot went on with the turn
    /// by itself**, and it calls off the new try. So an engine that starts does not say it again of a turn that stands
    /// still. One that saw a new try and an answer of the owner's since it last told says that of the new try first, or
    /// the [`Steps`](Self::Steps) of a try that stands still: the service calls off a try that it takes for one that did
    /// not begin.
    Began { turn: Turn, at: BeganAt },
    /// The bot gave the steps of what it does in this turn: all of them, in place of those it gave before. `at` is of
    /// the piece of work in which it gave them, also when the turn went on in another one since.
    Steps {
        turn: Turn,
        at: BeganAt,
        title: RawText,
        steps: Vec<GivenStep>,
    },
    /// The turn is over, or cannot begin. What the bot wrote in it was reported before.
    Ended {
        turn: Turn,
        at: BeganAt,
        how: TurnEnd,
    },
}

/// When the bot came to its last piece of work in a turn, by the engine's clock, in milliseconds since 1970. A turn that
/// goes on after a cut or a limit has a later one from then on, and the same report once more has the same.
///
/// **By this alone the service knows which of two turns was later.** It can hear of them in any order, and of an old one
/// again. `None` is one that the engine does not know, or of a turn that did not begin. It is before any that is known.
/// An engine that never says when is taken at the order it tells in. A [`TurnEnd::Cut`] with `None`, of a turn that was not
/// said to have begun, is of one that the bot never came to. When the clock is set back, a turn can seem earlier than it
/// was.
pub type BeganAt = Option<i64>;

/// One step, in the bot's own words. That it is done is the bot's word too.
#[derive(Clone, Debug, PartialEq)]
pub struct GivenStep {
    pub text: RawText,
    pub done: bool,
}

/// How a [`Turn`] ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnEnd {
    /// The bot ended it by itself.
    Completed,
    /// It failed, as when the bot's process ended.
    Failed,
    /// Something outside the bot cut it, as a restart of the engine, and the engine does not seem to go on with it. When
    /// it does after all, it says so of the same turn, which counts until the service has made a new try. The service
    /// tells the engine to [stop](Body::Stop) this turn just before that.
    ///
    /// This says by itself that the turn had begun. An engine that starts and finds a turn so says no
    /// [`Report::Began`] before.
    ///
    /// An engine does not say this of a turn that it knows will go on. It waits a while first, 30 seconds from each
    /// connection in the one there is. When the turn goes on later than that, this is said and [`Report::Began`]
    /// follows. Of a turn with no steps the service has let go by then, and what the owner asked in it never becomes
    /// a task.
    Cut,
    /// Somebody stopped it: [`Body::Stop`], a pause, the owner's answer to a request, or a person in the engine's
    /// own app.
    Stopped,
    /// The login the bot works on is at its usage limit. The service makes a new try of a task after a while, and
    /// tells the engine to [stop](Body::Stop) this turn just before. An engine that goes on with it by itself until
    /// then says that it [began](Report::Began) again, and there is no new try.
    Limit,
    /// It is **not over**: the bot did not begin it, and the engine holds it with all that waits there until
    /// [`Body::Resumed`]. Then it begins as the same turn.
    Held,
    /// It is **not over**: the login is at its usage limit, and the engine goes on with the same turn by itself once
    /// the limit is over. [`Report::Began`] says so then, and nothing else does. When the engine gives that up,
    /// [`TurnEnd::Limit`] follows.
    ///
    /// This says by itself that the turn had begun. An engine that starts while the turn stands so reports its
    /// steps and this, with no [`Report::Began`] before.
    LimitHeld,
}

/// A request as the engine reports it.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub request: Key,
    pub channel: ChannelId,
    /// The bot's one line.
    pub summary: RawText,
    pub reason: Option<RawText>,
    pub ask: Ask,
    /// The answers the engine takes that let the bot go on: `reply` for questions and nothing
    /// else, `approveOnce` or `approveForSession` for anything else.
    pub approvals: Vec<Approval>,
    /// The answers the engine takes that stop or skip it. At least one, so every client has an
    /// answer it can give.
    pub refusals: Vec<Refusal>,
    /// The option the bot recommends, where it asks questions. On anything else, or when it names
    /// no option of the request, the service drops it and takes the request without it.
    pub recommended: Option<Recommended>,
}

/// One option of one question.
#[derive(Clone, Debug, PartialEq)]
pub struct Recommended {
    /// The question's place in the list, from 0.
    pub question: usize,
    /// The option's label.
    pub option: RawText,
}

/// What a bot asks. What the service calls a fact in the contract (a command line, a path) must
/// be exactly what the engine will run or touch when the owner approves.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    RunCommand {
        command: RawText,
        directory: Option<RawText>,
        destination: Vec<RawText>,
    },
    ReadFiles {
        paths: Vec<RawText>,
    },
    ChangeFiles {
        files: Vec<AskedChange>,
    },
    AppPermission {
        app: Option<RawText>,
        action: RawText,
    },
    AppAccess {
        app: Option<RawText>,
        action: RawText,
    },
    Questions(Vec<AskedQuestion>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct AskedChange {
    pub path: RawText,
    pub added: u32,
    pub removed: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AskedQuestion {
    pub header: RawText,
    pub prompt: RawText,
    /// Each option's label and what more there is to say about it.
    pub options: Vec<(RawText, RawText)>,
    pub multiple: bool,
    pub own_words: bool,
    pub required: bool,
}

/// How a request ended without an answer from a client.
#[derive(Clone, Debug, PartialEq)]
pub enum Ended {
    /// The owner answered in the engine's own app.
    Answered(RequestAnswer),
    /// Nobody answered in time.
    Expired,
    /// The bot no longer needs an answer.
    Withdrawn,
    /// The work the bot asked for was cancelled.
    TaskCancelled,
}

/// Where a message stands that an engine reports under a key, as
/// [`Reports::message`](crate::Reports::message) says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Written {
    /// The service holds nothing under the key. No client saw any of it.
    NotHeld,
    /// It is being written. The next piece starts at `have`, in Unicode code points from the start of
    /// what was written under this key.
    Writing { have: u64 },
    /// It finished, and the owner has it whole.
    Finished,
    /// It ended before it was whole, and takes no more.
    ///
    /// `serviceRestarted` and `silent` (no new piece for ten minutes) say that the service cut it and
    /// not the bot, so the engine may still have the rest. A text longer than one message holds
    /// is several of them, and only the last was cut: the first `whole` code points stand in messages
    /// that are complete. So the engine sends the text **from `whole` on**, under another key, where
    /// its offsets start from 0 again. All of the text would be there twice. The message that was cut
    /// is not in `whole`, not even when it was full: the owner sees it as failed, and then its text again.
    ///
    /// What it sends again can be cut too. So the keys are a chain that the engine makes the same way at
    /// each start, such as `k`, `k.2`, `k.3`, and it asks each in turn. The first answer of these ends
    /// the chain:
    ///
    /// - [`NotHeld`](Self::NotHeld): the rest goes under this key.
    /// - [`Finished`](Self::Finished): nothing is missing.
    /// - [`Writing`](Self::Writing): the engine started again and the service did not, so nothing cut this
    ///   key. The rest goes on under it, from `have`. Under the next key it would be there twice.
    /// - `Failed` for any other reason, or for none that is known: the text ended there. Going on to the
    ///   next key would show its end twice.
    ///
    /// Each `whole` counts code points from where its own key began, so the engine adds them up along
    /// the chain. With `k.2` every time, the second cut loses the rest: that key has ended
    /// ([`Refused::Ended`]). With a key made at random, the text is there again at each start.
    ///
    /// A [`Key`] holds 64 bytes, so the engine leaves room for the suffix. The service sees nothing special in
    /// `k.2`, so the engine gives no other message a key of that form.
    Failed {
        /// None when it failed under a version of the service that kept none.
        reason: Option<FailureReason>,
        whole: u64,
    },
}

/// Why the service did not take a report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    /// It names a bot, a channel of that bot, a message, or a request the service does not hold.
    #[error("names something the service does not hold")]
    Unknown,
    /// The message or the request it names has ended. Nothing more is taken for it. Of a request that
    /// is asked again, this also says that no answer of the owner is on its way: the engine has it, or
    /// there never was one.
    #[error("the message or the request has ended")]
    Ended,
    /// The owner answered the request that is asked again, and the answer will be delivered.
    #[error("the owner answered the request, and the answer will be delivered")]
    Answered,
    /// The piece starts past the end of the text the service holds, `have` code points long. The
    /// engine sends what is missing first.
    #[error("the piece starts past the {have} code points held")]
    Gap { have: u64 },
    /// The text is not Unicode, or the message is longer than the service takes. The message
    /// ends as failed: a hole in it could not be shown.
    #[error("the text cannot be taken, and the message failed")]
    Unshowable,
    /// The bot has too many messages being written.
    #[error("too many messages being written")]
    TooMany,
    /// The service denies the request, and the owner never sees it. The engine tells the bot it
    /// was denied.
    #[error("denied: {0}")]
    Denied(Denial),
    /// An activity or an answer the service does not know, or steps that no client could show.
    #[error("a value the service does not know")]
    Invalid,
    /// The space holds as many bytes as it may, so the service takes no more text and no new
    /// request. A message being written ends as failed. The owner's messages are refused too. Room
    /// comes back when someone raises the bound: the service deletes no message on its own.
    #[error("the space is full")]
    Full,
    /// The service could not record it, or is stopping. The same report can be sent again.
    #[error("not taken now")]
    Unavailable,
}

/// Why the service denied a request before the owner saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Denial {
    /// Something in it is past the contract's bound. What an owner approves is never cut.
    #[error("past a bound")]
    PastABound,
    /// Something in it is not Unicode text, or a command line or a path holds U+0000.
    #[error("not text")]
    NotText,
    /// It asks nothing: an empty command line, path, list of paths, or list of questions.
    #[error("asks nothing")]
    AsksNothing,
    /// A question's options repeat a label.
    #[error("a label twice")]
    LabelTwice,
    /// The answers it takes do not fit what it asks, repeat, or leave the owner no refusal.
    #[error("answers that do not fit")]
    Answers,
    /// The bot, or the space, has as many requests open as it may.
    #[error("too many open requests")]
    TooManyOpen,
    /// The bot used the key for another request.
    #[error("a key used before")]
    KeyReused,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_a_short_plain_word() {
        for good in ["a", "msg-1", "A_b.9:z", &"x".repeat(64)] {
            assert!(Key::parse(good).is_ok(), "{good:?}");
        }
        for bad in ["", "a b", "a/b", "é", "a\n", &"x".repeat(65)] {
            assert_eq!(Key::parse(bad), Err(InvalidKey), "{bad:?}");
        }
    }

    /// The store keeps a delivery as text, and picks the next one by how that text begins.
    #[test]
    fn a_word_on_a_turn_is_kept_as_it_was() {
        let turn = Turn {
            message: MessageId("m".into()),
            attempt: 2,
        };
        let channel = ChannelId("c".into());
        let go_on = Body::GoOn(GoOn {
            channel: channel.clone(),
            turn: turn.clone(),
            request: "fix it".into(),
            steps: vec![Step {
                text: "read".into(),
                done: true,
            }],
        });
        let stop = Body::Stop {
            channel: channel.clone(),
            turn,
        };
        for (body, begins) in [(go_on, r#"{"GoOn":"#), (stop, r#"{"Stop":"#)] {
            let kept = serde_json::to_string(&body).expect("text");
            assert!(kept.starts_with(begins), "{kept}");
            let read: Body = serde_json::from_str(&kept).expect("a body");
            assert_eq!(read, body);
            let bot = BotId("b".into());
            let delivery = Delivery { id: 1, bot, body };
            assert_eq!(delivery.channel(), Some(&channel));
        }
    }

    #[test]
    fn what_a_bot_writes_stays_out_of_debug_output() {
        let shown = format!("{:?}", RawText::from("a secret"));
        assert_eq!(shown, "RawText(8 bytes)");
    }
}
