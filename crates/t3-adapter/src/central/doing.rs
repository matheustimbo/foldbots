//! What one bot does, over all of its channels: the app shows one thing for a bot, and each of its threads is
//! followed by itself.
//!
//! What it does anywhere comes before that it rests. Of several things at once, what waits for the owner comes
//! first. A bot that rests is `paused` while anything keeps it from one of its channels, and else as it was
//! left where it worked last.

use central::Reports;
use central::engine::Report;
use client_contract::{BotActivity, BotId, ChannelId};
use tokio::sync::Mutex;

#[derive(Debug, Default)]
pub(super) struct Doing(Mutex<Now>);

#[derive(Debug, Default)]
struct Now {
    /// By channel. Where the bot worked last is the last.
    each: Vec<At>,
    /// What the service has.
    told: Option<BotActivity>,
}

/// How much a thing the bot is at counts. 0 is rest.
fn weight(activity: &BotActivity) -> u8 {
    match activity {
        BotActivity::AwaitingApproval => 5,
        BotActivity::Asking => 4,
        BotActivity::Writing => 3,
        BotActivity::Working => 2,
        BotActivity::Thinking => 1,
        _ => 0,
    }
}

/// What the bot does in one channel.
#[derive(Debug)]
struct At {
    channel: ChannelId,
    activity: BotActivity,
    /// It was at work there since this program started.
    worked: bool,
}

impl Now {
    fn is(&mut self, channel: &ChannelId, activity: BotActivity) {
        let known = self.each.iter().position(|at| at.channel == *channel);
        let before = known.map(|at| &self.each[at]);
        let worked = before.is_some_and(|at| at.worked);
        let ends = before.is_some_and(|at| weight(&at.activity) > 0);
        // It is told as done only of a turn that is news, which may have been too quick to be seen at work.
        let done = activity == BotActivity::Done
            && before.is_none_or(|at| at.activity != BotActivity::Done);
        let works = weight(&activity) > 0 || done;
        let now = At {
            channel: channel.clone(),
            activity,
            worked: worked || works,
        };
        match known {
            Some(at) if !works && !ends => self.each[at] = now,
            Some(at) => {
                self.each.remove(at);
                self.each.push(now);
            }
            None => self.each.push(now),
        }
    }

    fn all(&self) -> Option<&BotActivity> {
        let works = self.each.iter().filter(|at| weight(&at.activity) > 0);
        let rests = || self.each.iter().rev();
        // A channel where it did nothing says nothing of how it rests.
        let tells = |at: &&At| at.worked || at.activity != BotActivity::Idle;
        let one = works
            .max_by_key(|at| weight(&at.activity))
            .or_else(|| rests().find(|at| at.activity == BotActivity::Paused))
            .or_else(|| rests().find(tells))
            .or_else(|| rests().next());
        one.map(|at| &at.activity)
    }

    async fn tell(&mut self, reports: &Reports, bot: &BotId) -> bool {
        let Some(all) = self.all().filter(|all| self.told.as_ref() != Some(all)) else {
            return true;
        };
        let all = all.clone();
        let told = reports.report(bot, Report::Activity(all.clone())).await;
        if told.is_ok() {
            self.told = Some(all);
        }
        told.is_ok()
    }
}

impl Doing {
    /// The bot does this in this channel. `false` when the service does not take what comes of it now.
    pub async fn is(
        &self,
        reports: &Reports,
        bot: &BotId,
        channel: &ChannelId,
        activity: BotActivity,
    ) -> bool {
        let mut now = self.0.lock().await;
        now.is(channel, activity);
        now.tell(reports, bot).await
    }

    /// The bot is in this channel no longer.
    pub async fn left(&self, reports: &Reports, bot: &BotId, channel: &ChannelId) -> bool {
        let mut now = self.0.lock().await;
        now.each.retain(|at| at.channel != *channel);
        now.tell(reports, bot).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use BotActivity::{Asking, Done, Error, Idle, Paused, Thinking, Working, Writing};

    #[test]
    fn what_a_bot_does_anywhere_is_what_it_does() {
        let mut now = Now::default();
        for (channel, activity, all) in [
            ("a", Idle, Idle),
            ("a", Working, Working),
            // A channel it never worked in, and one that cannot be read yet.
            ("b", Paused, Working),
            ("a", Error, Paused),
            ("b", Idle, Error),
            ("c", Idle, Error),
            ("b", Thinking, Thinking),
            ("b", Done, Done),
            // Where it worked before tells how that ended once more, as after a reconnection.
            ("a", Paused, Paused),
            ("a", Error, Done),
            ("a", Asking, Asking),
            ("b", Writing, Asking),
            ("a", Done, Writing),
            ("b", Error, Error),
            // A turn that was over before its thread was read: the bot was not seen at work there.
            ("c", Done, Done),
            ("b", Paused, Paused),
            ("b", Error, Done),
        ] {
            now.is(&ChannelId(channel.into()), activity.clone());
            assert_eq!(now.all(), Some(&all), "{channel} is {activity:?}");
        }
    }
}
