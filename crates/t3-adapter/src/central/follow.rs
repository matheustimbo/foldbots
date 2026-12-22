//! Follows one bot's thread for as long as the program runs: what the bot writes and does goes to
//! its owner, and what it asks is refused.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;

use central::Reports;
use central::engine::Key;
use client_contract::BotActivity;
use futures_util::FutureExt;

use super::link::{Link, Place, Trouble};
use super::refuse::Refuser;
use super::say::{clean, quotes};
use super::story::{Note, Story, Why};
use super::teller::Teller;
use crate::client::Subscription;
use crate::rpc::SubscribeTurns;
use crate::turn::{TurnStreamItem, TurnWatch};
use crate::{T3Client, T3Error};

/// How often the connector looks again at what no stream tells: whether the bot is registered, a
/// thread that may have come to be, and a report the service did not take.
const LOOK: Duration = Duration::from_secs(5);

/// The first wait after a trouble, twice as long each time, up to the last.
const FIRST_WAIT: Duration = Duration::from_millis(500);
const LAST_WAIT: Duration = Duration::from_secs(8);

/// The most stream items taken together. A text that grew several times since the last look is
/// then told once.
const AT_ONCE: usize = 256;

/// Follows the bot, and begins again after a panic: one bug must not silence a bot.
pub(super) async fn follow(link: Arc<Link>, place: Arc<Place>, reports: Reports) {
    loop {
        let following = AssertUnwindSafe(keep_on(&link, &place, &reports)).catch_unwind();
        if following.await.is_err() {
            place.say("this program made a mistake while it read the bot, and begins again");
        }
        tokio::time::sleep(LAST_WAIT).await;
    }
}

async fn keep_on(link: &Link, place: &Place, reports: &Reports) {
    let mut teller = Teller::new(reports, place);
    let mut wait = FIRST_WAIT;
    loop {
        let begun = tokio::time::Instant::now();
        let Err(trouble) = read(link, place, &mut teller).await;
        link.after(&trouble).await;
        place.following.once(place.line(&trouble.to_string()));
        teller.activity(BotActivity::Paused).await;
        if begun.elapsed() > 2 * LAST_WAIT {
            wait = FIRST_WAIT;
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(LAST_WAIT);
    }
}

/// Reads the bot's thread until something stands in the way.
async fn read(
    link: &Link,
    place: &Place,
    teller: &mut Teller<'_>,
) -> Result<std::convert::Infallible, Trouble> {
    let client = link.client().await?;
    let mut registered = link.is_registered(&client, place).await?;
    while link.thread(&client, place).await?.is_none() {
        said_registered(place, registered);
        let activity = if registered {
            BotActivity::Idle
        } else {
            BotActivity::Paused
        };
        teller.activity(activity).await;
        tokio::select! {
            () = place.nudge.notified() => {}
            () = tokio::time::sleep(LOOK) => {}
        }
        registered = link.is_registered(&client, place).await?;
    }
    let mut stream = client
        .subscribe(SubscribeTurns {
            thread_id: place.thread.clone(),
        })
        .await
        .map_err(broken)?;
    let mut thread = Thread {
        link,
        place,
        client: &client,
        watch: TurnWatch::new(place.thread.clone()),
        story: Story::new(),
        refuser: Refuser::default(),
        full: None,
    };
    let mut look = tokio::time::interval(LOOK);
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    look.tick().await;
    loop {
        tokio::select! {
            item = stream.next() => thread.take(item, &mut stream, teller)?,
            _ = look.tick() => registered = link.is_registered(&client, place).await?,
        }
        said_registered(place, registered);
        thread.pass_on(registered, teller).await?;
    }
}

fn said_registered(place: &Place, registered: bool) {
    if registered {
        place.following.well();
    } else {
        let line = place.line(&Trouble::NotRegistered.to_string());
        place.following.once(line);
    }
}

fn broken(error: T3Error) -> Trouble {
    Trouble::of("to follow the thread", &error, "")
}

struct Thread<'a> {
    link: &'a Link,
    place: &'a Place,
    client: &'a T3Client,
    watch: TurnWatch,
    story: Story,
    refuser: Refuser,
    /// The text that found the space full, while the turn that writes it is not stopped.
    full: Option<Key>,
}

impl Thread<'_> {
    /// Takes an item of the stream, and those that came with it.
    fn take(
        &mut self,
        item: Option<Result<TurnStreamItem, T3Error>>,
        stream: &mut Subscription<TurnStreamItem>,
        teller: &mut Teller<'_>,
    ) -> Result<(), Trouble> {
        let mut next = Some(item);
        for _ in 0..AT_ONCE {
            let Some(item) = next else { break };
            let ended = || Trouble::Unreachable("the thread's stream ended".into());
            let item = item.ok_or_else(ended)?.map_err(broken)?;
            let changes = self.watch.apply(&item);
            let foreign = |_| Trouble::Unreadable("news of another thread".into());
            for change in changes.map_err(foreign)? {
                if let Some(message) = self.story.take(change) {
                    teller.keep(message);
                }
            }
            self.story.read();
            next = stream.next().now_or_never();
        }
        Ok(())
    }

    /// Tells the owner what is new, and answers what the bot asks.
    async fn pass_on(&mut self, registered: bool, teller: &mut Teller<'_>) -> Result<(), Trouble> {
        for note in self.story.notes() {
            self.place.say(&words(&note));
        }
        let activity = if registered || self.story.is_at_work() {
            self.story.activity()
        } else {
            BotActivity::Paused
        };
        // What a bot begins comes before its words, and that it is done after them.
        if self.story.is_at_work() {
            teller.activity(activity).await;
            teller.tell(&self.story).await;
        } else {
            teller.tell(&self.story).await;
            teller.activity(activity).await;
        }
        self.full = teller.found_full().or(self.full.take());
        if !self.story.is_at_work() {
            self.full = None;
        } else if let Some(key) = &self.full {
            self.link
                .stop(self.client, self.place, key.as_str())
                .await?;
            self.full = None;
        }
        self.refuser
            .refuse(self.link, self.client, self.place, self.watch.pending())
            .await
    }
}

/// What the terminal says of something the app has no place for.
fn words(note: &Note) -> String {
    match note {
        Note::Failed(Why {
            class,
            message,
            asked,
        }) => {
            let class = clean(class.as_str());
            let said = message.as_str();
            let quoted = asked.as_ref().is_some_and(|asked| quotes(said, asked));
            if quoted || said.trim().is_empty() {
                format!("its turn failed ({class})")
            } else {
                format!("its turn failed ({class}): {}", clean(said))
            }
        }
        Note::Held => {
            "a message you wrote waited when T3 Code stopped, and T3 Code holds it until \
            you write another. The bot then answers both"
                .to_owned()
        }
        Note::AnswerUnconfirmed => "T3 Code cannot say whether the bot learned that its request \
            was refused. If it stays at work and does nothing, stop it in T3 Code"
            .to_owned(),
    }
}
