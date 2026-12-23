//! Follows one bot's thread for as long as the program runs: what the bot writes and does goes to
//! its owner, and what it asks is refused.

use std::collections::HashSet;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use central::Reports;
use central::engine::Key;
use client_contract::BotActivity;
use futures_util::FutureExt;
use tokio::time::Instant;

use super::link::{Link, Place, Trouble, View};
use super::refuse::Refuser;
use super::sight::{Sight, SubscribeSight};
use super::story::{Note, Story};
use super::teller::Teller;
use crate::client::Subscription;
use crate::ids::ThreadId;
use crate::model::ThreadSummary;
use crate::turn::{FailureClass, TurnWatch};
use crate::{T3Client, T3Error};

/// How often the connector looks again at what no stream tells: whether the bot is registered, a
/// thread that may have come to be, and a report the service did not take.
const LOOK: Duration = Duration::from_secs(5);

/// The first wait after a trouble, twice as long each time, up to the last.
const FIRST_WAIT: Duration = Duration::from_millis(500);
const LAST_WAIT: Duration = Duration::from_secs(8);

/// The longest wait between two tries to put a thread back on the bot's instance.
const LAST_PUT_BACK: Duration = Duration::from_secs(60);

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
        // One that is not of the connection comes again: T3 Code is there, and this program does
        // not understand it.
        place.view.send_replace(match trouble {
            Trouble::Unreadable(_) | Trouble::Refused(_) => View::Blind,
            _ => View::NotYet,
        });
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
    link.find(&client, place).await?;
    let id = loop {
        let id = place.thread();
        if link.thread(&client, &id).await?.is_some() {
            break id;
        }
        // What was open in one that was deleted ends here.
        teller.tell(&Story::over()).await;
        place.view.send_replace(View::Clear);
        said_registered(place, registered);
        let activity = if registered && !place.halted.load(Ordering::SeqCst) {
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
    };
    let mut stream = client
        .subscribe(SubscribeSight {
            thread_id: id.clone(),
        })
        .await
        .map_err(broken)?;
    let mut thread = Thread {
        link,
        place,
        client: &client,
        watch: TurnWatch::new(id.clone()),
        id,
        about: None,
        story: Story::new(),
        refuser: Refuser::default(),
        full: None,
        dealt_with: HashSet::new(),
        put_back_at: None,
    };
    let mut look = tokio::time::interval(LOOK);
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    look.tick().await;
    loop {
        tokio::select! {
            item = stream.next() => thread.take(item, &mut stream, teller)?,
            _ = look.tick() => registered = link.is_registered(&client, place).await?,
        }
        thread.guard(registered).await?;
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
    Trouble::of("to follow the thread", &error)
}

struct Thread<'a> {
    link: &'a Link,
    place: &'a Place,
    client: &'a T3Client,
    id: ThreadId,
    /// The thread itself, as it last stood.
    about: Option<ThreadSummary>,
    watch: TurnWatch,
    story: Story,
    refuser: Refuser,
    /// The text that found the space full, while the turn that writes it is not stopped.
    full: Option<Key>,
    /// The turns and requests this program ended, by T3 Code's ids.
    dealt_with: HashSet<String>,
    /// When the thread may be put back on the bot's instance again, and how long to wait then.
    put_back_at: Option<(Instant, Duration)>,
}

impl Thread<'_> {
    /// Takes an item of the stream, and those that came with it.
    fn take(
        &mut self,
        item: Option<Result<Sight, T3Error>>,
        stream: &mut Subscription<Sight>,
        teller: &mut Teller<'_>,
    ) -> Result<(), Trouble> {
        let mut next = Some(item);
        for _ in 0..AT_ONCE {
            let Some(item) = next else { break };
            let ended = Trouble::Unreachable("the thread's stream ended");
            let sight = item.ok_or(ended)?.map_err(broken)?;
            self.story.sees(&sight);
            if let Some(about) = sight.thread {
                self.about = Some(about);
            }
            let unreadable = Trouble::Unreadable("the thread");
            let changes = match &sight.turns {
                Some(turns) => self.watch.apply(turns).map_err(|_| unreadable)?,
                // One record of an event, which the story knows of.
                None if !sight.snapshot => Vec::new(),
                None => return Err(unreadable),
            };
            for change in changes {
                if let Some(message) = self.story.take(change) {
                    teller.keep(message);
                }
            }
            self.story.read();
            next = stream.next().now_or_never();
        }
        Ok(())
    }

    /// Sees that nothing works for this bot but the bot, and that it waits for nothing that cannot
    /// come.
    async fn guard(&mut self, registered: bool) -> Result<(), Trouble> {
        self.end_foreign_turns().await?;
        self.end_vain_turns().await?;
        let blind = self.story.is_blind();
        if !blind && self.about.is_none() {
            // Nothing was read yet.
            return Ok(());
        }
        let view = if blind { View::Blind } else { View::Clear };
        self.place.view.send_replace(view);
        if blind {
            self.place
                .following
                .once(self.place.line(&Trouble::Unseen.to_string()));
        }
        if registered && !self.story.is_at_work() {
            self.put_back().await?;
        }
        Ok(())
    }

    /// Stops each turn that waits for an answer which cannot come.
    async fn end_vain_turns(&mut self) -> Result<(), Trouble> {
        for (requests, line) in [
            (
                self.story.unread_requests(),
                "it asked its owner something this program does not read, so its turn was stopped",
            ),
            (
                self.unconfirmed(),
                "T3 Code cannot say whether the bot learned that its request was refused, so its \
                 turn was stopped",
            ),
        ] {
            for request in requests {
                if self.dealt_with.contains(&request) {
                    continue;
                }
                self.stop(&request).await?;
                self.place.say(line);
                self.story.settle(&request);
                self.dealt_with.insert(request);
            }
        }
        Ok(())
    }

    fn unconfirmed(&self) -> Vec<String> {
        let requests = self.story.unconfirmed().into_iter();
        requests.map(|id| id.as_str().to_owned()).collect()
    }

    async fn stop(&self, of: &str) -> Result<(), Trouble> {
        self.link.stop(self.client, self.place, &self.id, of).await
    }

    /// Ends each turn on an instance that is not the bot's own, whatever began it. Before one
    /// begins it is taken back, so that nothing of the thread gets there.
    async fn end_foreign_turns(&mut self) -> Result<(), Trouble> {
        let foreign: Vec<_> = self
            .story
            .open_turns()
            .filter(|(run, _)| !self.place.owns(run.instance.as_ref()))
            .map(|(run, began)| (run.id.clone(), began))
            .collect();
        for (run, began) in foreign {
            let what = if began { "begun" } else { "waiting" };
            let known = format!("{what} {}", run.as_str());
            if self.dealt_with.contains(&known) {
                continue;
            }
            let line = if began {
                self.stop(run.as_str()).await?;
                "a turn began in its thread on another provider instance than its own, outside its \
                 confinement, and was stopped. In T3 Code, write in its thread only with its own \
                 instance picked"
            } else if self
                .link
                .take_back(self.client, self.place, &self.id, &run)
                .await?
            {
                "a message in its thread waited for another provider instance than its own, outside \
                 its confinement, and was taken back. In T3 Code, write in its thread only with its \
                 own instance picked"
            } else {
                // It began, or it is gone: the stream tells which.
                self.dealt_with.insert(known);
                continue;
            };
            self.place.say(line);
            self.dealt_with.insert(known);
        }
        Ok(())
    }

    /// Puts the thread on the bot's own instance again when someone picked another. T3 Code runs
    /// there what it begins by itself.
    async fn put_back(&mut self) -> Result<(), Trouble> {
        let Some(about) = &mut self.about else {
            return Ok(());
        };
        let own = &self.place.selection.instance_id;
        let away = about.archived_at.is_some() || about.deleted_at.is_some();
        if away || about.model_selection.instance_id == *own {
            self.put_back_at = None;
            return Ok(());
        }
        let now = Instant::now();
        if self.put_back_at.is_some_and(|(at, _)| now < at) {
            return Ok(());
        }
        match self.link.put_instance(self.client, self.place, about).await {
            Ok(()) => {
                about.model_selection.instance_id = own.clone();
                self.put_back_at = None;
                self.place.say(
                    "someone picked another provider instance for its thread in T3 Code. The thread \
                     was put back on its own, the confined one",
                );
                Ok(())
            }
            Err(Trouble::Busy(_)) => {
                let wait = self.put_back_at.map_or(LOOK, |(_, wait)| wait * 2);
                self.put_back_at = Some((now + wait, wait.min(LAST_PUT_BACK)));
                Ok(())
            }
            Err(trouble) => Err(trouble),
        }
    }

    /// Tells the owner what is new, and answers what the bot asks.
    async fn pass_on(&mut self, registered: bool, teller: &mut Teller<'_>) -> Result<(), Trouble> {
        for note in self.story.notes() {
            self.place.say(&words(&note));
        }
        let about = self.about.as_ref();
        if about.is_some_and(|about| about.deleted_at.is_some()) {
            self.story.end();
            teller.tell(&self.story).await;
            return Err(Trouble::Deleted);
        }
        let archived = about.is_some_and(|about| about.archived_at.is_some());
        let waits = !registered || archived || self.place.halted.load(Ordering::SeqCst);
        let at_work = self.story.is_at_work();
        let activity = if self.story.is_blind() || waits && !at_work {
            BotActivity::Paused
        } else {
            self.story.activity()
        };
        // What a bot begins comes before its words, and that it is done after them.
        if at_work {
            teller.activity(activity).await;
            teller.tell(&self.story).await;
        } else {
            teller.tell(&self.story).await;
            teller.activity(activity).await;
        }
        self.full = teller.found_full().or(self.full.take());
        if !at_work {
            self.full = None;
        } else if let Some(key) = &self.full {
            self.stop(key.as_str()).await?;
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
        Note::Failed(class) => {
            let class = match class {
                FailureClass::Other(_) => FailureClass::Unknown,
                known => known.clone(),
            };
            format!(
                "its turn failed ({}). Its thread in T3 Code says why",
                class.as_str()
            )
        }
        Note::Held => {
            "a message you wrote waited when T3 Code stopped, and T3 Code holds it until \
            you write another. The bot then answers both"
                .to_owned()
        }
        Note::Missed => {
            "this program could not read a part of what it said or did, so the app does \
            not have it. Its thread in T3 Code does"
                .to_owned()
        }
    }
}
