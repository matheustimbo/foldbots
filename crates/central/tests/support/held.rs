//! What a client holds, by the rules the contract states on `EventEnvelope`, on the events, and
//! on the replies: the same state the contract's own replays reach.

use client_contract::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Held {
    pub client_id: Option<String>,
    pub position: Option<u64>,
    pub ignored: u64,
    pub stale: BTreeSet<String>,
    pub bots: BTreeMap<String, BotActivity>,
    pub channels: BTreeMap<String, HeldChannel>,
    /// Oldest first, with the kind of the detail once read.
    pub requests: Vec<(String, Option<String>)>,
    pub away: Option<(String, bool)>,
    pub commands: BTreeMap<String, String>,
    reads: BTreeMap<String, Option<String>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeldChannel {
    pub unread: u32,
    pub read_up_to: Option<String>,
    pub last_message: Option<String>,
    pub page: Option<Vec<HeldMessage>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeldMessage {
    pub id: String,
    pub text: String,
    pub state: MessageState,
}

fn wire<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("json")
}

fn message(m: &Message) -> HeldMessage {
    HeldMessage {
        id: m.message_id.0.clone(),
        text: m.text.as_str().to_owned(),
        state: m.state.clone(),
    }
}

impl Held {
    pub fn sent(&mut self, envelope: &CommandEnvelope) {
        if let Command::ReadMessages(read) = &envelope.command {
            let before = read.before.as_ref().map(|m| m.0.clone());
            self.reads.insert(envelope.command_id.0.clone(), before);
        }
    }

    pub fn take(&mut self, frame: &ServiceFrame) {
        match frame {
            ServiceFrame::Reply(r) => self.reply(&r.command_id.0, &r.reply),
            ServiceFrame::Event(e) if self.position.is_some_and(|p| e.seq.0 <= p) => {
                self.ignored += 1;
            }
            ServiceFrame::Event(e) => {
                self.position = Some(e.seq.0);
                self.event(&e.event);
            }
        }
    }

    fn reply(&mut self, id: &str, reply: &Reply) {
        let outcome = match reply {
            Reply::Welcome(w) => {
                self.client_id = Some(w.client_id.0.clone());
                "answered".to_owned()
            }
            Reply::StateRead(s) => {
                self.position = Some(s.position.0);
                self.stale.clear();
                self.bots = s
                    .bots
                    .iter()
                    .map(|b| (b.bot_id.0.clone(), b.activity.clone()))
                    .collect();
                self.channels = s
                    .channels
                    .iter()
                    .map(|c| {
                        let held = HeldChannel {
                            unread: c.unread,
                            read_up_to: c.read_up_to.as_ref().map(|m| m.0.clone()),
                            last_message: c.last_message.as_ref().map(|m| m.message_id.0.clone()),
                            page: None,
                        };
                        (c.channel_id.0.clone(), held)
                    })
                    .collect();
                self.requests = s
                    .requests
                    .iter()
                    .map(|r| (r.request_id.0.clone(), None))
                    .collect();
                self.away = s.away.as_ref().map(|a| (a.since.0.clone(), a.dismissed));
                "answered".into()
            }
            Reply::MessagesRead(p) => {
                self.page(id, p);
                "answered".into()
            }
            Reply::RequestRead(r) => {
                let kind = wire(&r.request.detail)["kind"].as_str().map(str::to_owned);
                if let Some(held) = self
                    .requests
                    .iter_mut()
                    .find(|(q, _)| *q == r.request.request_id.0)
                {
                    held.1 = kind;
                }
                "answered".into()
            }
            Reply::CommandAccepted(a) if a.already_applied => "alreadyApplied".into(),
            Reply::CommandAccepted(_) => "accepted".into(),
            Reply::CommandRejected(r) => {
                format!("rejected {}", wire(&r.reason).as_str().expect("a word"))
            }
            Reply::Unknown(_) => "answered".into(),
        };
        self.commands.insert(id.to_owned(), outcome);
    }

    fn page(&mut self, id: &str, read: &MessagesRead) {
        let Some(channel) = self.channels.get_mut(&read.channel_id.0) else {
            return;
        };
        let page: Vec<HeldMessage> = read.messages.iter().map(message).collect();
        match self.reads.get(id).cloned().flatten() {
            None => {
                self.stale.remove(&format!("page {}", read.channel_id.0));
                channel.page = Some(page);
            }
            Some(anchor) => {
                if let Some(held) = &mut channel.page
                    && let Some(at) = held.iter().position(|m| m.id == anchor)
                {
                    held.splice(..at, page);
                }
            }
        }
    }

    /// The channel an event names, or the note that the client lost an event.
    fn channel(&mut self, id: &ChannelId) -> Option<&mut HeldChannel> {
        if !self.channels.contains_key(&id.0) {
            self.stale.insert("state".into());
        }
        self.channels.get_mut(&id.0)
    }

    fn writing(&mut self, channel: &ChannelId, id: &MessageId) -> Option<&mut HeldMessage> {
        let page = self.channel(channel)?.page.as_mut()?;
        page.iter_mut()
            .find(|m| m.id == id.0 && m.state == MessageState::Writing)
    }

    fn end(&mut self, channel: &ChannelId, id: &MessageId, length: u32, state: MessageState) {
        let Some(m) = self.writing(channel, id) else {
            return;
        };
        if m.text.chars().count() == length as usize {
            m.state = state;
        } else {
            self.stale.insert(format!("page {}", channel.0));
        }
    }

    fn event(&mut self, event: &Event) {
        match event {
            Event::MessageCreated(e) => {
                let held = message(&e.message);
                if let Some(channel) = self.channel(&e.message.channel_id)
                    && let Some(page) = &mut channel.page
                {
                    page.retain(|m| m.id != held.id);
                    page.push(held);
                }
            }
            Event::MessageAppended(e) => {
                let Some(m) = self.writing(&e.channel_id, &e.message_id) else {
                    return;
                };
                let length = m.text.chars().count();
                let offset = e.offset as usize;
                if offset == length {
                    m.text.push_str(&e.text);
                } else if offset + e.text.chars().count() > length {
                    self.stale.insert(format!("page {}", e.channel_id.0));
                }
            }
            Event::MessageFinished(e) => {
                self.end(
                    &e.channel_id,
                    &e.message_id,
                    e.length,
                    MessageState::Complete,
                );
            }
            Event::MessageFailed(e) => {
                self.end(&e.channel_id, &e.message_id, e.length, MessageState::Failed);
            }
            Event::ChannelPreviewChanged(e) => {
                if let Some(channel) = self.channel(&e.channel_id) {
                    channel.last_message = Some(e.preview.message_id.0.clone());
                }
            }
            Event::UnreadChanged(e) => {
                if let Some(channel) = self.channel(&e.channel_id) {
                    channel.unread = e.unread;
                    channel.read_up_to = e.read_up_to.as_ref().map(|m| m.0.clone());
                }
            }
            Event::BotChanged(e) => {
                self.bots
                    .insert(e.bot.bot_id.0.clone(), e.bot.activity.clone());
            }
            Event::BotActivityChanged(e) => match self.bots.get_mut(&e.bot_id.0) {
                Some(activity) => *activity = e.activity.clone(),
                None => drop(self.stale.insert("state".into())),
            },
            Event::BotRequestOpened(e) => {
                let id = &e.request.request_id.0;
                if !self.requests.iter().any(|(q, _)| q == id) {
                    self.requests.push((id.clone(), None));
                }
            }
            Event::BotRequestResolved(e) => {
                let before = self.requests.len();
                self.requests.retain(|(q, _)| *q != e.request_id.0);
                if self.requests.len() == before {
                    self.stale.insert("state".into());
                }
            }
            Event::AwayDismissed(e) => {
                if let Some((since, dismissed)) = &mut self.away
                    && *since == e.since.0
                {
                    *dismissed = true;
                }
            }
            other => panic!("not an event of version 2: {other:?}"),
        }
    }

    /// The state in the form `sequences/` records it.
    pub fn recorded(&self) -> Value {
        let page = |page: &Vec<HeldMessage>| -> Value {
            page.iter()
                .map(|m| json!({ "messageId": m.id, "text": m.text, "state": m.state }))
                .collect()
        };
        json!({
            "clientId": self.client_id,
            "position": self.position.map_or(String::new(), |p| p.to_string()),
            "ignored": self.ignored,
            "stale": self.stale,
            "bots": self.bots,
            "channels": self.channels.iter().map(|(id, c)| (id.clone(), json!({
                "unread": c.unread,
                "readUpTo": c.read_up_to,
                "lastMessageId": c.last_message,
                "page": c.page.as_ref().map(page),
            }))).collect::<serde_json::Map<_, _>>(),
            "requests": self.requests.iter()
                .map(|(id, detail)| json!({ "requestId": id, "detail": detail }))
                .collect::<Vec<_>>(),
            "away": self.away.as_ref()
                .map(|(since, dismissed)| json!({ "since": since, "dismissed": dismissed })),
            "commands": self.commands,
        })
    }
}
