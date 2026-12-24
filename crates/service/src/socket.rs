//! The node's socket: what the service of the app asks it ([`node_protocol`]), and what it answers.
//!
//! Two things say who is heard. The socket is in the folder of the node's own records, which only this
//! user can enter and no jail shows ([`private_socket`]); and a caller of another user is not read.
//!
//! A question waits for its turn in [`Door`], and the node answers it between two others
//! ([`Node::answer`]). Its [`Limit`] counts from when its line was read, and the door keeps to it by
//! itself, so a caller hears [`TooLong`](node_protocol::No::TooLong) also while the node starts or a
//! disk holds it. A question whose turn comes too late is not begun.
//!
//! No sentence of the node's goes through here: each refusal becomes a word of the protocol
//! ([`spoken`]), and what names places is told on the terminal ([`Node::said`]).

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use node_protocol::{
    ANSWER_MAX, Answer, BotAt, CONNECTIONS_MAX, QUESTION_MAX, QUESTION_WITHIN, Question, Recorded,
    SOCKET_NAME, Standing,
};
use private_socket::{Entry, SocketError};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{Semaphore, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::timeout_at;

use broker::{Engine, Provision};

use crate::Node;
use crate::app::{Change, Limit, Listed, Make, No, late};
use crate::folders::{Ground, Links, Plan, unseen};
use crate::records::State;

/// How many folders are listed at a time. A disk that does not answer holds one of them each.
const LISTINGS: usize = 4;

/// How long a caller may take to read its answer.
const READ_WITHIN: Duration = Duration::from_secs(5);

/// The socket while the node runs. Its entry goes with it.
pub struct Door {
    entry: Entry,
    accepting: JoinHandle<()>,
    asked: mpsc::Receiver<Asked>,
    listings: Arc<Semaphore>,
}

impl Drop for Door {
    fn drop(&mut self) {
        self.accepting.abort();
        self.entry.remove();
    }
}

/// A question that waits for its answer.
pub struct Asked {
    pub question: Question,
    pub limit: Limit,
    reply: oneshot::Sender<Answer>,
}

impl Asked {
    /// A caller that went, or was told that it took too long, hears nothing.
    pub fn answer(self, answer: Answer) {
        let _ = self.reply.send(answer);
    }
}

impl Door {
    /// Binds the socket in the folder `node` of `home`. Another node that has it is an error.
    pub fn open(home: &Path) -> Result<Door, SocketError> {
        let bound = private_socket::bind(&home.join("node"), SOCKET_NAME)?;
        let (ask, asked) = mpsc::channel(CONNECTIONS_MAX);
        Ok(Door {
            entry: bound.entry,
            accepting: tokio::spawn(accept(
                rustix::process::geteuid().as_raw(),
                bound.listener,
                ask,
            )),
            asked,
            listings: Arc::new(Semaphore::new(LISTINGS)),
        })
    }

    /// The next question.
    pub async fn next(&mut self) -> Option<Asked> {
        self.asked.recv().await
    }

    /// Lists what `asked` asks for beside the node, which goes on. Why the home cannot be looked at is
    /// for `say`.
    pub(crate) fn list(&self, asked: Asked, listing: Listing, say: impl Fn(&str) + Send + 'static) {
        let listings = self.listings.clone();
        tokio::spawn(async move {
            let Ok(Ok(turn)) = timeout_at(asked.limit.work.into(), listings.acquire_owned()).await
            else {
                return;
            };
            let limit = asked.limit;
            let listed = tokio::task::spawn_blocking(move || {
                let _turn = turn;
                listing.run(limit)
            });
            if let Ok((answer, why)) = listed.await {
                if let Some(why @ (No::Refused(_) | No::TooLong(_))) = why {
                    say(&format!("the folders of the home, for the app: {why}"));
                }
                asked.answer(answer);
            }
        });
    }
}

/// Hears the callers of the user `owner` alone.
async fn accept(owner: u32, listener: UnixListener, ask: mpsc::Sender<Asked>) {
    let room = Arc::new(Semaphore::new(CONNECTIONS_MAX));
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            // Out of descriptors, most likely. It passes, and the loop must not spin on it.
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        if !of(owner, &stream) {
            continue;
        }
        let Ok(turn) = room.clone().try_acquire_owned() else {
            continue;
        };
        let ask = ask.clone();
        tokio::spawn(async move {
            let _turn = turn;
            converse(stream, ask).await;
        });
    }
}

/// Whether the caller at the other end of `stream` is of the user `owner`.
fn of(owner: u32, stream: &UnixStream) -> bool {
    stream.peer_cred().is_ok_and(|peer| peer.uid() == owner)
}

/// Answers the questions of one connection, one after another.
async fn converse(stream: UnixStream, ask: mpsc::Sender<Asked>) {
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read);
    while let Some(line) = line(&mut read).await {
        let limit = Limit::start();
        let answer = match Question::read(&line) {
            None => no(node_protocol::No::NotUnderstood),
            Some(question) => {
                let (reply, answer) = oneshot::channel();
                let asked = Asked {
                    question,
                    limit,
                    reply,
                };
                // The queue may be full of questions the node did not come to.
                let answered = async {
                    ask.send(asked).await.ok()?;
                    answer.await.ok()
                };
                let answer = timeout_at(limit.end.into(), answered).await;
                // The node goes, or did not come to it.
                answer
                    .ok()
                    .flatten()
                    .unwrap_or(no(node_protocol::No::TooLong))
            }
        };
        let until = Instant::now() + READ_WITHIN;
        let written = timeout_at(until.into(), write.write_all(&encoded(&answer))).await;
        if !matches!(written, Ok(Ok(()))) {
            return;
        }
    }
}

/// The next line, without its end. None ends the connection: it closed, or its line is too long or
/// took too long.
async fn line(read: &mut (impl AsyncBufReadExt + Unpin)) -> Option<Vec<u8>> {
    // Between two questions a caller may be idle for as long as it likes.
    if read.fill_buf().await.ok()?.is_empty() {
        return None;
    }
    let until = Instant::now() + QUESTION_WITHIN;
    let whole = async {
        let mut line = Vec::new();
        loop {
            let some = read.fill_buf().await.ok()?;
            if some.is_empty() {
                return None;
            }
            let end = some.iter().position(|b| *b == b'\n');
            let taken = end.map_or(some.len(), |end| end + 1);
            if line.len() + taken > QUESTION_MAX {
                return None;
            }
            line.extend_from_slice(&some[..taken]);
            read.consume(taken);
            if end.is_some() {
                line.pop();
                return Some(line);
            }
        }
    };
    timeout_at(until.into(), whole).await.ok()?
}

fn encoded(answer: &Answer) -> Vec<u8> {
    let line = |answer: &Answer| {
        let mut line = serde_json::to_vec(answer).unwrap_or_default();
        line.push(b'\n');
        line
    };
    let whole = line(answer);
    match whole.len() <= ANSWER_MAX {
        true => whole,
        false => line(&no(node_protocol::No::Unfinished)),
    }
}

fn no(why: node_protocol::No) -> Answer {
    Answer::No { why }
}

/// `no` as the socket says it: its word, and none of its sentence.
fn spoken(no: &No) -> node_protocol::No {
    use node_protocol::No as Word;
    match no {
        No::NoApp => Word::NoApp,
        No::Invalid(_) => Word::NotUnderstood,
        No::InFile => Word::InFile,
        No::Unknown => Word::NoSuchBot,
        No::Unreadable(_) => Word::Unreadable,
        No::OtherGeneration(generation) => Word::OtherGeneration {
            generation: *generation,
        },
        No::Exists => Word::OtherSettings,
        No::Open(state) => Word::InState {
            state: state_of(state),
        },
        No::Stopped => Word::InState {
            state: node_protocol::State::Leaving,
        },
        No::DoesNotRun(_) => Word::InState {
            state: node_protocol::State::Kept,
        },
        No::ForbidFirst => Word::ForbidFirst,
        No::Folder(unfit) => Word::Folder {
            problem: unfit.problem,
            bot: unfit.bot.clone(),
        },
        No::NoNewFolder => Word::NotOffered,
        No::LoginMayNotPublish => Word::LoginMayNotPublish,
        No::CannotGoBack => Word::CannotGoBack,
        No::Full(_) => Word::Full,
        No::Refused(_) | No::NotStarted(_) => Word::NotStarted,
        No::StillRuns | No::Stays(_) => Word::Unfinished,
        No::TooLong(_) => Word::TooLong,
    }
}

/// Whether `no` says more than its word, and so is told on the terminal.
fn says_more(no: &No) -> bool {
    matches!(
        no,
        No::Unreadable(_)
            | No::DoesNotRun(_)
            | No::Folder(_)
            | No::Full(_)
            | No::Refused(_)
            | No::NotStarted(_)
            | No::StillRuns
            | No::Stays(_)
            | No::TooLong(_)
    )
}

fn state_of(state: &State) -> node_protocol::State {
    use node_protocol::State as Word;
    match state {
        State::Held => Word::Held,
        State::Kept => Word::Kept,
        State::Changing { .. } => Word::Changing,
        State::Leaving { forgetting: false } => Word::Leaving,
        State::Leaving { forgetting: true } => Word::Forgetting,
        State::Undoing { .. } => Word::Undoing,
    }
}

/// A list of folders to be made, away from the node.
pub(crate) struct Listing {
    plan: Plan,
    links: Links,
    path: Option<String>,
    after: Option<String>,
}

impl Listing {
    /// The answer, and why on the terminal when it is a refusal.
    fn run(self, limit: Limit) -> (Answer, Option<No>) {
        let Some(linked) = self.links.by(limit.work) else {
            return (no(node_protocol::No::TooLong), Some(late()));
        };
        // The answer names the folder that will not do, and this is none's fault.
        let unknown = linked.as_ref().as_ref().err();
        let unknown = unknown.map(|why| No::Refused(unseen(why)));
        let listed = Ground::new(self.plan, &linked)
            .map_err(No::Refused)
            .and_then(|ground| {
                ground
                    .list(self.path.as_deref(), self.after.as_deref(), limit.work)
                    .map_err(No::Folder)
            });
        match listed {
            Ok(Some((folders, more))) => (Answer::Folders { folders, more }, None),
            Ok(None) => (no(node_protocol::No::TooLong), None),
            Err(why) => (no(spoken(&why)), unknown.or(Some(why))),
        }
    }
}

impl<E: Engine + Provision> Node<E> {
    /// Answers `question` by `limit`. What its answer does not say is in [`Node::said`].
    pub async fn answer(&mut self, question: Question, limit: Limit) -> Answer {
        if Instant::now() >= limit.work {
            return no(node_protocol::No::TooLong);
        }
        let (bot, done) = match question {
            Question::List => {
                let bots = self.list().into_iter().map(|bot| self.standing(bot));
                return match self.takes_bots() {
                    true => Answer::Bots {
                        bots: bots.collect(),
                    },
                    false => no(node_protocol::No::NoApp),
                };
            }
            Question::Folders { path, after } => {
                return match self.listing(path, after) {
                    Err(why) => no(spoken(&why)),
                    Ok(listing) => {
                        let listed = tokio::task::block_in_place(|| listing.run(limit));
                        listed.0
                    }
                };
            }
            Question::Forbid { places } => {
                let done = self.forbid(places, limit).await;
                (None, done.map(|()| Answer::Done))
            }
            Question::Make {
                at,
                folder,
                publishes,
            } => {
                let ask = Make {
                    bot: at.bot.clone(),
                    generation: at.generation,
                    folder,
                    publishes,
                };
                let made = match self.forbidden() {
                    Ok(()) => self.make_within(ask, limit).await,
                    Err(why) => Err(why),
                };
                (Some(at.bot), made.map(Answer::Placed))
            }
            Question::Change {
                at,
                folder,
                publishes,
            } => {
                let to = Change { folder, publishes };
                let changed = self.change_within(&at.bot, at.generation, to, limit).await;
                (Some(at.bot), changed.map(Answer::Placed))
            }
            Question::Stop(BotAt { bot, generation }) => {
                let done = self.stop_within(&bot, generation, limit).await;
                (Some(bot), done.map(|()| Answer::Done))
            }
            Question::Keep(BotAt { bot, generation }) => {
                let done = self.keep(&bot, generation).await;
                (Some(bot), done.map(|()| Answer::Done))
            }
            Question::TakeBack(BotAt { bot, generation }) => {
                let done = self.take_back_within(&bot, generation, limit).await;
                (Some(bot), done.map(|()| Answer::Done))
            }
            Question::Forget(BotAt { bot, generation }) => {
                let done = self.forget_within(&bot, generation, limit).await;
                (Some(bot), done.map(|()| Answer::Done))
            }
        };
        done.unwrap_or_else(|why| {
            if says_more(&why) {
                self.say(match bot {
                    Some(bot) => format!("bot {bot}, asked for from the app: {why}"),
                    None => format!("the folders the app forbids: {why}"),
                });
            }
            no(spoken(&why))
        })
    }

    /// What lists the folders in `path`, or why it is not to be.
    pub(crate) fn listing(
        &self,
        path: Option<String>,
        after: Option<String>,
    ) -> Result<Listing, No> {
        self.forbidden()?;
        let (plan, links) = self.plan()?;
        Ok(Listing {
            plan,
            links,
            path,
            after,
        })
    }

    fn standing(&self, bot: Listed) -> Standing {
        let recorded = bot.record.map(|record| Recorded {
            generation: record.now.generation,
            state: state_of(&record.state),
            folder: self.relative(&record.now.folder),
            publishes: record.now.publishes,
        });
        let stands = bot.runs.err().map(|why| match (&why, &recorded) {
            // It is on its way out, or was stopped: its state says which.
            (No::Stopped, Some(recorded)) => node_protocol::No::InState {
                state: recorded.state,
            },
            _ => spoken(&why),
        });
        Standing {
            bot: bot.bot,
            recorded,
            stands,
        }
    }
}

#[cfg(test)]
mod tests;
