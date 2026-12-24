//! What a bot asks, and the owner's answers to it.

use client_contract::{
    BotId, BotRequestId, DenialNote, EndedRequest, QuestionReply, Replies, RequestRead,
    RequestReply, RequestSummary, Resolution,
};

use super::client::{ACCEPTED, answer, approve};
use super::{Duration, HANG, Owner, list, text};

pub fn picks(labels: &[&str]) -> QuestionReply {
    QuestionReply {
        chosen: list(labels.iter().map(|label| text(label)).collect()),
        own_words: None,
    }
}

pub fn in_words(words: &str) -> QuestionReply {
    QuestionReply {
        own_words: Some(text(words)),
        ..picks(&[])
    }
}

pub fn note(words: &str) -> RequestReply {
    RequestReply::DenyWithNote(DenialNote { note: text(words) })
}

impl Owner {
    pub async fn waiting(&mut self, bot: &str) -> Vec<RequestSummary> {
        let bot = BotId(bot.into());
        let state = self.client.state().await;
        let of_the_bot = state.requests.iter().filter(|r| r.bot_id == bot);
        of_the_bot.cloned().collect()
    }

    /// Waits until `n` requests of the bot wait.
    pub async fn until_waits(&mut self, bot: &str, n: usize) {
        let within = tokio::time::Instant::now() + HANG;
        loop {
            let waiting = self.waiting(bot).await.len();
            if waiting == n {
                return;
            }
            let late = tokio::time::Instant::now() > within;
            assert!(!late, "{waiting} requests wait, and not {n}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Waits until the bot asks something, and reads all of the one opened last.
    pub async fn asked(&mut self, bot: &str) -> RequestRead {
        let within = tokio::time::Instant::now() + HANG;
        loop {
            if let Some(request) = self.waiting(bot).await.last() {
                return self.client.read_request(&request.request_id).await;
            }
            let late = tokio::time::Instant::now() > within;
            assert!(!late, "{bot} asked nothing");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    pub async fn answers(&mut self, asked: &RequestRead, reply: RequestReply) {
        let id = &asked.request.request_id;
        assert_eq!(self.client.ask(answer(id, reply)).await, ACCEPTED);
    }

    pub async fn approves(&mut self, asked: &RequestRead) {
        let once = approve(&asked.approval_token);
        self.answers(asked, once).await;
    }

    pub async fn replies(&mut self, asked: &RequestRead, replies: Vec<QuestionReply>) {
        let reply = RequestReply::Reply(Replies {
            approval_token: asked.approval_token.clone(),
            replies: list(replies),
        });
        self.answers(asked, reply).await;
    }

    pub async fn ended(&mut self, bot: &str) -> Vec<EndedRequest> {
        let channel = self.channel(bot).await;
        self.client.ended(&channel, None).await.requests.to_vec()
    }

    /// Waits until the request no longer waits, and says how it ended.
    pub async fn until_ended(&mut self, bot: &str, id: &BotRequestId) -> Resolution {
        let within = tokio::time::Instant::now() + HANG;
        loop {
            let ended = self.ended(bot).await;
            if let Some(ended) = ended.into_iter().find(|e| e.request.request_id == *id) {
                let waits = self.waiting(bot).await;
                assert!(waits.iter().all(|r| r.request_id != *id), "{id:?} waits on");
                return ended.resolution;
            }
            let late = tokio::time::Instant::now() > within;
            assert!(!late, "{id:?} never ended");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}
