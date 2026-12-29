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
    pub requests: Vec<(RequestSummary, Option<String>)>,
    pub space_full: Option<bool>,
    /// Pings sent, and connections given up.
    pub liveness: (u32, u32),
    pub away: Option<(String, bool)>,
    /// None until a service tells of them.
    pub devices: Option<Vec<Device>>,
    /// The links this client made, and how each ended.
    pub links: BTreeMap<String, String>,
    pub commands: BTreeMap<String, String>,
    /// The bots that were removed, the one removed first first, when a service tells of them.
    pub removed: Option<Vec<HeldRemoved>>,
    /// The notice shown of each bot.
    pub notices: BTreeMap<String, FolderNotice>,
    /// Every notice of a bot, as it was last read.
    all_notices: BTreeMap<String, Vec<FolderNotice>>,
    /// The bot that each command made, and its channel.
    pub made: BTreeMap<String, String>,
    pub computer: Option<ComputerState>,
    /// What it was last told of the updates, and the version it first heard of.
    pub update: Option<Update>,
    /// Every task it heard of on this connection.
    pub tasks: BTreeMap<String, Task>,
    first: Option<RunningVersionId>,
    reads: BTreeMap<String, Option<String>>,
    /// Nothing arrived since the last ping, for so long.
    pinged: Option<u32>,
    /// How much longer than the contract's first wait it waits after a ping: 0, or how many
    /// times that wait doubled.
    doubled: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeldChannel {
    pub unread: u32,
    pub read_up_to: Option<String>,
    pub last_message: Option<String>,
    pub page: Option<Vec<HeldMessage>>,
    /// The requests that ended, the one opened first first.
    pub ended: Option<Vec<EndedRequest>>,
    /// The page of them says that older ones exist.
    pub older_ended: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeldRemoved {
    pub bot: RemovedBot,
    /// What the client holds of its conversation.
    pub page: Option<Vec<HeldMessage>>,
}

impl From<&RemovedBot> for HeldRemoved {
    fn from(bot: &RemovedBot) -> Self {
        Self {
            bot: bot.clone(),
            page: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeldMessage {
    pub id: String,
    pub text: String,
    pub state: MessageState,
    pub failure: Option<FailureReason>,
}

fn wire<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("json")
}

fn message(m: &Message) -> HeldMessage {
    HeldMessage {
        id: m.message_id.0.clone(),
        text: m.text.as_str().to_owned(),
        state: m.state.clone(),
        failure: m.failure.clone(),
    }
}

impl Held {
    pub fn sent(&mut self, envelope: &CommandEnvelope) {
        let before = match &envelope.command {
            Command::ReadMessages(read) => read.before.as_ref().map(|m| m.0.clone()),
            Command::ReadEndedRequests(read) => read.before.as_ref().map(|r| r.0.clone()),
            Command::ReadRemovedBots(read) => read.before.as_ref().map(|b| b.0.clone()),
            Command::Ping => {
                self.liveness.0 += 1;
                self.pinged = Some(0);
                return;
            }
            _ => return,
        };
        self.reads.insert(envelope.command_id.0.clone(), before);
    }

    /// Nothing arrives for `ms`: past the contract's bound after a ping, the client gives up.
    pub fn silence(&mut self, ms: u32) {
        let Some(quiet) = self.pinged.as_mut() else {
            return;
        };
        *quiet += ms;
        if *quiet >= (GIVE_UP_AFTER_MS << self.doubled).min(GIVE_UP_AFTER_MAX_MS) {
            self.liveness.1 += 1;
            self.pinged = None;
            self.doubled = (self.doubled + 1).min(2);
        }
    }

    pub fn take(&mut self, frame: &ServiceFrame) {
        if self.pinged.take().is_some_and(|ms| ms < GIVE_UP_AFTER_MS) {
            self.doubled = 0;
        }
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
                            ended: None,
                            older_ended: false,
                        };
                        (c.channel_id.0.clone(), held)
                    })
                    .collect();
                self.requests = s.requests.iter().map(|r| (r.clone(), None)).collect();
                let shown = |b: &Bot| Some((b.bot_id.0.clone(), b.folder_notice.clone()?));
                self.notices = s.bots.iter().filter_map(shown).collect();
                let removed = s.removed_bots.as_ref();
                self.removed = removed.map(|bots| bots.iter().map(HeldRemoved::from).collect());
                for bot in removed.into_iter().flat_map(|bots| bots.iter()) {
                    self.notice(&bot.bot_id, bot.folder_notice.as_ref());
                }
                for apart in s.removed_bot_notices.iter().flat_map(|all| all.iter()) {
                    self.notice(&apart.bot.bot_id, Some(&apart.notice));
                }
                self.computer = s.computer.clone();
                self.updates(s.update.as_deref());
                self.space_full = s.space_full;
                self.away = s.away.as_ref().map(|a| (a.since.0.clone(), a.dismissed));
                self.devices = s.devices.as_ref().map(|devices| devices.to_vec());
                for how in self.links.values_mut().filter(|how| *how == "open") {
                    *how = "over".into();
                }
                if let Some(open) = &s.open_link_id {
                    self.links.insert(open.0.clone(), "open".into());
                }
                "answered".into()
            }
            Reply::MessagesRead(p) => {
                self.page(id, p);
                "answered".into()
            }
            Reply::EndedRequestsRead(p) => {
                self.ended_page(id, p);
                "answered".into()
            }
            Reply::RequestRead(r) => {
                let kind = wire(&r.request.detail)["kind"].as_str().map(str::to_owned);
                if let Some(held) = self
                    .requests
                    .iter_mut()
                    .find(|(q, _)| q.request_id == r.request.request_id)
                {
                    held.1 = kind;
                }
                "answered".into()
            }
            Reply::DeviceLinkMade(made) => {
                self.links.insert(made.link_id.0.clone(), "open".into());
                "answered".into()
            }
            Reply::BotMade(made) => {
                let made = format!("{} {}", made.bot_id.0, made.channel_id.0);
                self.made.insert(id.to_owned(), made);
                "answered".into()
            }
            Reply::FolderNoticesRead(read) => {
                self.all_notices
                    .insert(read.bot_id.0.clone(), read.notices.to_vec());
                "answered".into()
            }
            Reply::DevicesRemoved(_) | Reply::FoldersRead(_) | Reply::BotSettingsRead(_) => {
                "answered".into()
            }
            Reply::RemovedBotNoticesRead(read) => {
                for apart in read.notices.iter() {
                    self.notice(&apart.bot.bot_id, Some(&apart.notice));
                }
                "answered".into()
            }
            Reply::RemovedBotsRead(read) => {
                self.removed_page(id, read);
                "answered".into()
            }
            Reply::CommandAccepted(a) if a.already_applied => "alreadyApplied".into(),
            Reply::CommandAccepted(_) => "accepted".into(),
            Reply::CommandRejected(r) => {
                format!("rejected {}", wire(&r.reason).as_str().expect("a word"))
            }
            Reply::ChannelMade(_)
            | Reply::SpaceMade(_)
            | Reply::TasksRead(_)
            | Reply::TaskRead(_)
            | Reply::RoutinesRead(_)
            | Reply::RoutineRunsRead(_)
            | Reply::MessageFilesRead(_)
            | Reply::RoutineCreated(_)
            | Reply::Unknown(_) => "answered".into(),
        };
        self.commands.insert(id.to_owned(), outcome);
    }

    /// The notice shown of a bot now, wherever the bot is.
    fn notice(&mut self, bot: &BotId, notice: Option<&FolderNotice>) {
        match notice {
            Some(notice) => self.notices.insert(bot.0.clone(), notice.clone()),
            None => self.notices.remove(&bot.0),
        };
    }

    /// An older page goes before the bot it was read with. One read with none takes the place of all.
    fn removed_page(&mut self, id: &str, read: &RemovedBotsRead) {
        let page: Vec<HeldRemoved> = read.removed_bots.iter().map(HeldRemoved::from).collect();
        let held = self.removed.get_or_insert_default();
        match self.reads.get(id).cloned().flatten() {
            None => *held = page,
            Some(anchor) => {
                if let Some(at) = held.iter().position(|one| one.bot.bot_id.0 == anchor) {
                    held.splice(..at, page);
                }
            }
        }
        for bot in read.removed_bots.iter() {
            self.notice(&bot.bot_id, bot.folder_notice.as_ref());
        }
    }

    fn updates(&mut self, update: Option<&Update>) {
        self.update = update.cloned();
        if self.first.is_none() {
            self.first = update.map(|update| update.running.version_id.clone());
        }
    }

    /// The updates in the form `sequences/` records them.
    pub fn recorded_update(&self) -> Value {
        let Some(now) = &self.update else {
            return Value::Null;
        };
        let own = |client: &ClientId| Some(&client.0) == self.client_id.as_ref();
        let device =
            |by: &UpdateDevice| json!({ "name": by.device_name, "own": own(&by.client_id) });
        let run = |run: &UpdateRun| json!({ "runId": run.run_id, "by": run.by.as_ref().map(device), "at": run.at });
        let said = |word: Value| word.as_str().expect("a word").to_owned();
        let ended = |last: &EndedUpdate| {
            let problem = last.problem.iter().map(|problem| said(wire(problem)));
            let words: Vec<String> = [said(wire(&last.result))]
                .into_iter()
                .chain(problem)
                .collect();
            json!({ "run": run(&last.run), "ended": words.join(" ") })
        };
        let look = |look: &UpdateLook| if look.failed { "failed" } else { "answered" };
        json!({
            "version": now.running.version_id,
            "newPage": self.first.as_ref() != Some(&now.running.version_id),
            "phase": now.phase,
            "since": now.since,
            "run": now.run.as_ref().map(run),
            "look": now.look.as_ref().map(look),
            "offer": now.offer.as_ref().map(|offer| json!({
                "offerId": offer.offer_id,
                "needsComputer": offer.needs_computer,
            })),
            "last": now.last.as_ref().map(ended),
            "left": now.left.as_ref()
                .map(|left| json!({ "run": run(&left.run), "by": left.by.as_ref().map(device) })),
            "notice": now.notices.iter().find(|notice| !own(&notice.client_id)).map(|notice| json!({
                "noticeId": notice.notice_id,
                "device": notice.device_name,
                "waiting": notice.waiting,
            })),
        })
    }

    fn page(&mut self, id: &str, read: &MessagesRead) {
        let channel = self.channels.get_mut(&read.channel_id.0);
        let mut removed = self.removed.iter_mut().flatten();
        let own = match channel {
            Some(channel) => &mut channel.page,
            None => match removed.find(|one| one.bot.channel_id == read.channel_id) {
                Some(one) => &mut one.page,
                None => return,
            },
        };
        let page: Vec<HeldMessage> = read.messages.iter().map(message).collect();
        match self.reads.get(id).cloned().flatten() {
            None => {
                self.stale.remove(&format!("page {}", read.channel_id.0));
                *own = Some(page);
            }
            Some(anchor) => {
                if let Some(held) = own
                    && let Some(at) = held.iter().position(|m| m.id == anchor)
                {
                    held.splice(..at, page);
                }
            }
        }
    }

    fn ended_page(&mut self, id: &str, read: &EndedRequestsRead) {
        let Some(channel) = self.channels.get_mut(&read.channel_id.0) else {
            return;
        };
        let page = read.requests.to_vec();
        match (self.reads.get(id).cloned().flatten(), &mut channel.ended) {
            (None, ended) => {
                *ended = Some(page);
                channel.older_ended = read.has_older;
            }
            (Some(anchor), Some(held)) => {
                let at = held.iter().position(|r| r.request.request_id.0 == anchor);
                if let Some(at) = at {
                    held.splice(..at, page);
                    channel.older_ended = read.has_older;
                }
            }
            (Some(_), None) => {}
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

    fn end(
        &mut self,
        channel: &ChannelId,
        id: &MessageId,
        length: u32,
        (state, failure): (MessageState, Option<FailureReason>),
    ) {
        let Some(m) = self.writing(channel, id) else {
            return;
        };
        if m.text.chars().count() == length as usize {
            m.state = state;
            m.failure = failure;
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
                    (MessageState::Complete, None),
                );
            }
            Event::MessageFailed(e) => {
                let failed = (MessageState::Failed, e.reason.clone());
                self.end(&e.channel_id, &e.message_id, e.length, failed);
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
                match &e.bot.folder_notice {
                    Some(notice) => self.notices.insert(e.bot.bot_id.0.clone(), notice.clone()),
                    None => self.notices.remove(&e.bot.bot_id.0),
                };
                self.bots
                    .insert(e.bot.bot_id.0.clone(), e.bot.activity.clone());
            }
            Event::BotActivityChanged(e) => match self.bots.get_mut(&e.bot_id.0) {
                Some(activity) => *activity = e.activity.clone(),
                None => drop(self.stale.insert("state".into())),
            },
            Event::BotRequestOpened(e) => {
                let known = |(q, _): &(RequestSummary, _)| q.request_id == e.request.request_id;
                if !self.requests.iter().any(known) {
                    self.requests.push((e.request.clone(), None));
                }
            }
            Event::BotRequestResolved(e) => {
                let mut held = self.requests.iter();
                let Some(at) = held.position(|(q, _)| q.request_id == e.request_id) else {
                    self.stale.insert("state".into());
                    return;
                };
                let (request, _) = self.requests.remove(at);
                let channel = self.channels.get_mut(&e.channel_id.0);
                let older = channel.as_ref().is_some_and(|c| c.older_ended);
                if let Some(ended) = channel.and_then(|c| c.ended.as_mut()) {
                    let later = |r: &EndedRequest| r.request.opened_at.0 > request.opened_at.0;
                    let at = ended.iter().position(later).unwrap_or(ended.len());
                    if at == 0 && older && !ended.is_empty() {
                        return; // it comes with the older page
                    }
                    let resolution = e.resolution.clone();
                    ended.insert(
                        at,
                        EndedRequest {
                            request,
                            resolution,
                        },
                    );
                }
            }
            Event::AwayDismissed(e) => {
                if let Some((since, dismissed)) = &mut self.away
                    && *since == e.since.0
                {
                    *dismissed = true;
                }
            }
            Event::ChannelChanged(ChannelChanged { channel }) => {
                let held = self.channels.remove(&channel.channel_id.0);
                let read_up_to = channel.read_up_to.as_ref().map(|m| m.0.clone());
                let last = channel.last_message.as_ref();
                self.channels.insert(
                    channel.channel_id.0.clone(),
                    HeldChannel {
                        unread: channel.unread,
                        read_up_to,
                        last_message: last.map(|m| m.message_id.0.clone()),
                        older_ended: held.as_ref().is_some_and(|c| c.older_ended),
                        ended: held.as_ref().and_then(|c| c.ended.clone()),
                        page: held.and_then(|c| c.page),
                    },
                );
            }
            Event::ChannelRemoved(ChannelRemoved { channel_id }) => {
                self.channels.remove(&channel_id.0);
            }
            Event::BotRemoved(BotRemoved { bot }) => {
                self.bots.remove(&bot.bot_id.0);
                let page = self.channels.remove(&bot.channel_id.0);
                let live = page.is_some();
                self.notice(&bot.bot_id, bot.folder_notice.as_ref());
                let removed = self.removed.get_or_insert_default();
                let known = removed.iter_mut().find(|one| one.bot.bot_id == bot.bot_id);
                match known {
                    Some(one) => one.bot = bot.clone(),
                    None if live => removed.push(HeldRemoved {
                        bot: bot.clone(),
                        page: page.and_then(|channel| channel.page),
                    }),
                    // Removed before those it holds: it comes with their page.
                    None => {}
                }
            }
            Event::ComputerChanged(e) => self.computer = Some(e.computer.clone()),
            Event::UpdateChanged(e) => self.updates(Some(&e.update)),
            Event::TaskChanged(e) => self.task(&e.task),
            // The tests of routines hold them by the events themselves, against what is read.
            Event::RoutineChanged(_) | Event::RoutineRemoved(_) | Event::RoutineRunChanged(_) => {}
            // So do the tests of files.
            Event::MessageFilesChanged(_) => {}
            Event::SpaceFullChanged(e) => self.space_full = Some(e.full),
            // The recorded states hold no list of spaces.
            Event::SpacesChanged(_) => {}
            Event::DevicesChanged(e) => self.devices = Some(e.devices.to_vec()),
            Event::DeviceLinkEnded(e) => {
                if let Some(how) = self.links.get_mut(&e.link_id.0) {
                    *how = match &e.ending {
                        DeviceLinkEnding::Used(used) => format!("used {}", used.client_id.0),
                        other => wire(other)["how"].as_str().expect("a word").into(),
                    };
                }
            }
            other => panic!("not an event this version knows: {other:?}"),
        }
    }

    /// Takes a task, and holds the service to what no decoder checks.
    fn task(&mut self, task: &Task) {
        let is_over = |task: &Task| task.state == TaskState::Finished;
        assert_eq!(is_over(task), task.outcome.is_some(), "{task:?}");
        if let Some(before) = self.tasks.insert(task.task_id.0.clone(), task.clone()) {
            assert!(!is_over(&before), "it ended before: {before:?}, {task:?}");
            assert_ne!(before, *task, "nothing changed");
            let same = |a: &Task, b: &Task| {
                (&a.created_at, &a.message_id, &a.bot_id)
                    == (&b.created_at, &b.message_id, &b.bot_id)
            };
            assert!(same(&before, task), "{before:?}, {task:?}");
            assert!(before.attempt <= task.attempt, "{before:?}, {task:?}");
        }
        let place = |task: &Task| (task.bot_id.clone(), task.channel_id.clone());
        let mut open = self.tasks.values().filter(|one| !is_over(one));
        assert!(
            open.all(|one| one.task_id == task.task_id || place(one) != place(task)),
            "two open in one channel: {:?}",
            self.tasks
        );
    }

    /// The state in the form `sequences/` records it.
    pub fn recorded(&self) -> Value {
        let page = |page: &Vec<HeldMessage>| -> Value {
            page.iter()
                .map(|m| json!({ "messageId": m.id, "text": m.text, "state": m.state, "failure": m.failure }))
                .collect()
        };
        let ended = |ended: &Vec<EndedRequest>| -> Value {
            ended
                .iter()
                .map(|r| {
                    json!({
                        "requestId": r.request.request_id,
                        "kind": r.request.kind,
                        "place": r.request.place,
                        "resolution": wire(&r.resolution)["by"],
                    })
                })
                .collect()
        };
        let own = |n: &FolderNotice| Some(&n.client_id.0) == self.client_id.as_ref();
        let mut notices = self.notices.clone();
        notices.retain(|_, n| !own(n) || n.waiting > 0);
        let notice = |(bot, n): (String, FolderNotice)| {
            let all = self.all_notices.get(&bot);
            let current = all.filter(|all| all.first() == Some(&n));
            let behind = current.map(|all| all[1..].iter().map(|n| n.folder_name.0.clone()));
            let line = json!({
                "noticeId": n.notice_id,
                "folder": n.folder_name.0,
                "waiting": n.waiting,
                "behind": behind.map(Iterator::collect::<Vec<_>>),
            });
            (bot, line)
        };
        let notices: serde_json::Map<_, _> = notices.into_iter().map(notice).collect();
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
                "ended": c.ended.as_ref().map(ended),
            }))).collect::<serde_json::Map<_, _>>(),
            "requests": self.requests.iter()
                .map(|(r, detail)| json!({
                    "requestId": r.request_id,
                    "kind": r.kind,
                    "place": r.place,
                    "detail": detail,
                }))
                .collect::<Vec<_>>(),
            "spaceFull": self.space_full,
            "liveness": { "pings": self.liveness.0, "givenUp": self.liveness.1 },
            "away": self.away.as_ref()
                .map(|(since, dismissed)| json!({ "since": since, "dismissed": dismissed })),
            "devices": self.devices,
            "links": self.links,
            "removedBots": self.removed.as_ref().map(|bots| bots.iter()
                .map(|one| json!({
                    "botId": one.bot.bot_id,
                    "channelId": one.bot.channel_id,
                    "notice": one.bot.folder_notice.as_ref().map(|n| n.folder_name.0.clone()),
                    "page": one.page.as_ref().map(page),
                }))
                .collect::<Vec<_>>()),
            "notices": notices,
            "made": self.made,
            "update": self.recorded_update(),
            "commands": self.commands,
        })
    }
}
