//! The kinds a decoded value holds, as one line: every union tag and enum value met on the way
//! down, in order, with `?` in front of one this build does not know. The TypeScript and Dart
//! checks write the same line with their own exhaustive matches, so a fixture that decodes to
//! different kinds in another language, or to an unknown case, does not go unnoticed.
//!
//! Every match here is exhaustive with no wildcard. That is what makes a new kind stop the
//! build until someone decides how to show it.
//!
//! `client-contract-check` builds this file with a `misuse` cfg to prove that the compiler
//! refuses mixed-up ids and a match that misses a kind.
#![allow(
    unexpected_cfgs,
    reason = "`misuse` is set only by the type-level checks"
)]

use client_contract::{
    Approval, Author, AwayKind, AwayNotice, Bot, BotActivity, BotColor, BotRequest, Channel, Cheek,
    Command, CommandEnvelope, CommandRejection, Decision, Device, DeviceLinkEnding, DeviceWay,
    EntryRefusal, EntryRefused, Event, EventEnvelope, Eyes, FailureReason, Look, Message,
    MessageState, Mouth, Refusal, Reply, ReplyEnvelope, RequestAnswer, RequestDetail, RequestKind,
    RequestReply, RequestSummary, Resolution, Shape, SuspendReason, TaskState, Temperament,
};
use serde_json::{Map, Value};

pub fn command(envelope: &CommandEnvelope) -> String {
    match &envelope.command {
        Command::PostMessage(_) => "postMessage".into(),
        Command::AnswerAuthorization(answer) => {
            format!("answerAuthorization {}", decision(&answer.decision))
        }
        Command::RenameBot(_) => "renameBot".into(),
        Command::ReadMessages(_) => "readMessages".into(),
        Command::MarkRead(_) => "markRead".into(),
        Command::AnswerBotRequest(answer) => {
            format!("answerBotRequest {}", request_reply(&answer.reply))
        }
        Command::Hello(_) => "hello".into(),
        Command::ReadState => "readState".into(),
        Command::ReadRequest(_) => "readRequest".into(),
        Command::DismissAway(_) => "dismissAway".into(),
        Command::Ping => "ping".into(),
        Command::ReadEndedRequests(_) => "readEndedRequests".into(),
        Command::RemoveDevice(_) => "removeDevice".into(),
        Command::NoticeDevice(_) => "noticeDevice".into(),
        Command::MakeDeviceLink => "makeDeviceLink".into(),
        Command::EndDeviceLink(_) => "endDeviceLink".into(),
        Command::Unknown(raw) => unknown(raw, "type"),
    }
}

pub fn event(envelope: &EventEnvelope) -> String {
    match &envelope.event {
        Event::MessageAdded(added) => format!("messageAdded {}", author(&added.author)),
        Event::MessageDelta(_) => "messageDelta".into(),
        Event::TaskStateChanged(changed) => {
            format!("taskStateChanged {}", task_state(&changed.state))
        }
        #[cfg(not(misuse = "missing_arm"))]
        Event::AuthorizationPending(_) => "authorizationPending".into(),
        Event::MessageCreated(created) => format!("messageCreated {}", message(&created.message)),
        Event::MessageAppended(_) => "messageAppended".into(),
        Event::MessageFinished(_) => "messageFinished".into(),
        Event::MessageFailed(failed) => with_failure("messageFailed", failed.reason.as_ref()),
        Event::ChannelPreviewChanged(changed) => {
            format!("channelPreviewChanged {}", author(&changed.preview.author))
        }
        Event::UnreadChanged(_) => "unreadChanged".into(),
        Event::BotChanged(changed) => format!("botChanged {}", bot(&changed.bot)),
        Event::BotActivityChanged(changed) => {
            format!("botActivityChanged {}", activity(&changed.activity))
        }
        Event::BotRequestOpened(opened) => with_kind("botRequestOpened", &opened.request),
        Event::BotRequestResolved(resolved) => {
            format!("botRequestResolved {}", resolution(&resolved.resolution))
        }
        Event::AwayDismissed(_) => "awayDismissed".into(),
        Event::SpaceFullChanged(_) => "spaceFullChanged".into(),
        Event::DevicesChanged(changed) => {
            let mut words = vec!["devicesChanged".to_string()];
            words.extend(changed.devices.iter().map(device));
            words.join(" ")
        }
        Event::DeviceLinkEnded(ended) => format!("deviceLinkEnded {}", ending(&ended.ending)),
        Event::Unknown(raw) => unknown(raw, "type"),
    }
}

pub fn reply(envelope: &ReplyEnvelope) -> String {
    match &envelope.reply {
        Reply::Welcome(_) => "welcome".into(),
        Reply::StateRead(state) => {
            let mut words = vec!["stateRead".to_string()];
            words.extend(state.bots.iter().map(bot));
            words.extend(state.channels.iter().map(channel));
            words.extend(state.requests.iter().map(|r| with_kind("request", r)));
            words.push(away(state.away.as_ref()));
            words.extend(state.devices.iter().flat_map(|d| d.iter()).map(device));
            words.join(" ")
        }
        Reply::MessagesRead(read) => {
            let mut words = vec!["messagesRead".to_string()];
            words.extend(read.messages.iter().map(message));
            words.join(" ")
        }
        Reply::RequestRead(read) => format!(
            "requestRead {} {}",
            read.approval_token.0,
            request(&read.request)
        ),
        Reply::EndedRequestsRead(read) => {
            let mut words = vec!["endedRequestsRead".to_string()];
            words.extend(read.requests.iter().map(|ended| {
                let request = with_kind("request", &ended.request);
                format!("{request} {}", resolution(&ended.resolution))
            }));
            words.join(" ")
        }
        Reply::DevicesRemoved(_) => "devicesRemoved".into(),
        // Never the code: a label is written to the manifest.
        Reply::DeviceLinkMade(_) => "deviceLinkMade".into(),
        Reply::CommandAccepted(_) => "commandAccepted".into(),
        Reply::CommandRejected(rejected) => {
            format!("commandRejected {}", rejection(&rejected.reason))
        }
        Reply::Unknown(raw) => unknown(raw, "type"),
    }
}

pub fn entry_refused(refused: &EntryRefused) -> String {
    let reason = match &refused.reason {
        EntryRefusal::LinkUnknown => "linkUnknown".into(),
        EntryRefusal::LinkUsed => "linkUsed".into(),
        EntryRefusal::LinkExpired => "linkExpired".into(),
        EntryRefusal::TooManyDevices => "tooManyDevices".into(),
        EntryRefusal::TooManyAttempts => "tooManyAttempts".into(),
        EntryRefusal::Invalid => "invalid".into(),
        EntryRefusal::NotPaired => "notPaired".into(),
        EntryRefusal::DeviceRemoved => "deviceRemoved".into(),
        EntryRefusal::DeviceExpired => "deviceExpired".into(),
        EntryRefusal::Unknown(value) => format!("?{}", value.as_str()),
    };
    format!("entryRefused {reason}")
}

fn device(device: &Device) -> String {
    let way = match &device.way {
        DeviceWay::ThisComputer => "thisComputer".into(),
        DeviceWay::Network => "network".into(),
        DeviceWay::Unknown(value) => format!("?{}", value.as_str()),
    };
    format!("device {way}")
}

fn ending(ending: &DeviceLinkEnding) -> String {
    match ending {
        DeviceLinkEnding::Used(_) => "used".into(),
        DeviceLinkEnding::Expired => "expired".into(),
        DeviceLinkEnding::Cancelled => "cancelled".into(),
        DeviceLinkEnding::Replaced => "replaced".into(),
        DeviceLinkEnding::Unknown(raw) => unknown(raw, "how"),
    }
}

fn author(author: &Author) -> String {
    match author {
        Author::Person(_) => "person".into(),
        Author::Bot(_) => "bot".into(),
        Author::Unknown(raw) => unknown(raw, "kind"),
    }
}

fn task_state(state: &TaskState) -> String {
    match state {
        TaskState::Waiting => "waiting".into(),
        TaskState::Running => "running".into(),
        TaskState::Suspended(suspension) => format!("suspended {}", reason(&suspension.reason)),
        TaskState::Finished => "finished".into(),
        TaskState::Unknown(raw) => unknown(raw, "state"),
    }
}

fn bot(bot: &Bot) -> String {
    let job = bot.job.as_ref().map(|job| format!(" for {}", job.as_str()));
    format!(
        "bot {} {}{}",
        look(&bot.look),
        activity(&bot.activity),
        job.unwrap_or_default()
    )
}

fn look(look: &Look) -> String {
    let shape = match &look.shape {
        Shape::Sprout => "sprout".into(),
        Shape::Cat => "cat".into(),
        Shape::Wave => "wave".into(),
        Shape::Flame => "flame".into(),
        Shape::Clover => "clover".into(),
        Shape::Bolt => "bolt".into(),
        Shape::Curl => "curl".into(),
        Shape::Sheet => "sheet".into(),
        Shape::Pebble => "pebble".into(),
        Shape::Arch => "arch".into(),
        Shape::Tent => "tent".into(),
        Shape::Kite => "kite".into(),
        Shape::Ears => "ears".into(),
        Shape::Drop => "drop".into(),
        Shape::Loaf => "loaf".into(),
        Shape::Unknown(value) => format!("?{}", value.as_str()),
    };
    let color = match &look.color {
        BotColor::Iris => "iris".into(),
        BotColor::Peach => "peach".into(),
        BotColor::Mint => "mint".into(),
        BotColor::Sky => "sky".into(),
        BotColor::Leaf => "leaf".into(),
        BotColor::Sun => "sun".into(),
        BotColor::Pitanga => "pitanga".into(),
        BotColor::Sand => "sand".into(),
        BotColor::Grape => "grape".into(),
        BotColor::Ice => "ice".into(),
        BotColor::Unknown(value) => format!("?{}", value.as_str()),
    };
    let eyes = match &look.eyes {
        Eyes::Sparkle => "sparkle".into(),
        Eyes::Moon => "moon".into(),
        Eyes::Star => "star".into(),
        Eyes::Seed => "seed".into(),
        Eyes::Round => "round".into(),
        Eyes::Oval => "oval".into(),
        Eyes::Line => "line".into(),
        Eyes::Block => "block".into(),
        Eyes::Wide => "wide".into(),
        Eyes::Unknown(value) => format!("?{}", value.as_str()),
    };
    let mouth = match &look.mouth {
        Mouth::Smile => "smile".into(),
        Mouth::Double => "double".into(),
        Mouth::Dot => "dot".into(),
        Mouth::None => "none".into(),
        Mouth::Straight => "straight".into(),
        Mouth::Smirk => "smirk".into(),
        Mouth::Frown => "frown".into(),
        Mouth::Unknown(value) => format!("?{}", value.as_str()),
    };
    let cheek = match &look.cheek {
        Cheek::Dashes => "dashes".into(),
        Cheek::Freckles => "freckles".into(),
        Cheek::Spot => "spot".into(),
        Cheek::Heart => "heart".into(),
        Cheek::Plain => "plain".into(),
        Cheek::Glasses => "glasses".into(),
        Cheek::Brows => "brows".into(),
        Cheek::Crease => "crease".into(),
        Cheek::Band => "band".into(),
        Cheek::Unknown(value) => format!("?{}", value.as_str()),
    };
    let temperament = match &look.temperament {
        Temperament::Calm => "calm".into(),
        Temperament::Shy => "shy".into(),
        Temperament::Lively => "lively".into(),
        Temperament::Curious => "curious".into(),
        Temperament::Unknown(value) => format!("?{}", value.as_str()),
    };
    [shape, color, eyes, mouth, cheek, temperament].join(" ")
}

fn activity(activity: &BotActivity) -> String {
    match activity {
        BotActivity::Idle => "idle".into(),
        BotActivity::Thinking => "thinking".into(),
        BotActivity::Working => "working".into(),
        BotActivity::Writing => "writing".into(),
        BotActivity::AwaitingApproval => "awaitingApproval".into(),
        BotActivity::Asking => "asking".into(),
        BotActivity::Done => "done".into(),
        BotActivity::Paused => "paused".into(),
        BotActivity::Error => "error".into(),
        BotActivity::RateLimited => "rateLimited".into(),
        BotActivity::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn channel(channel: &Channel) -> String {
    match &channel.last_message {
        Some(last) => format!("channel {}", author(&last.author)),
        None => "channel -".into(),
    }
}

fn message(message: &Message) -> String {
    let state = match &message.state {
        MessageState::Writing => "writing".into(),
        MessageState::Complete => "complete".into(),
        MessageState::Failed => "failed".into(),
        MessageState::Unknown(value) => format!("?{}", value.as_str()),
    };
    let words = format!("message {} {state}", author(&message.author));
    with_failure(&words, message.failure.as_ref())
}

/// The words, and the reason after them when there is one: version 2 had none.
fn with_failure(words: &str, reason: Option<&FailureReason>) -> String {
    let Some(reason) = reason else {
        return words.into();
    };
    let reason = match reason {
        FailureReason::Stopped => "stopped".into(),
        FailureReason::SpaceFull => "spaceFull".into(),
        FailureReason::TooLong => "tooLong".into(),
        FailureReason::Unreadable => "unreadable".into(),
        FailureReason::Silent => "silent".into(),
        FailureReason::ServiceRestarted => "serviceRestarted".into(),
        FailureReason::Unknown(value) => format!("?{}", value.as_str()),
    };
    format!("{words} {reason}")
}

/// The words, and the request's kind after them when there is one: version 2 had none.
fn with_kind(words: &str, request: &RequestSummary) -> String {
    let Some(kind) = &request.kind else {
        return words.into();
    };
    let kind = match kind {
        RequestKind::RunCommand => "runCommand".into(),
        RequestKind::ReadFiles => "readFiles".into(),
        RequestKind::ChangeFiles => "changeFiles".into(),
        RequestKind::AppPermission => "appPermission".into(),
        RequestKind::AppAccess => "appAccess".into(),
        RequestKind::Questions => "questions".into(),
        RequestKind::Unknown(value) => format!("?{}", value.as_str()),
    };
    format!("{words} {kind}")
}

fn request(request: &BotRequest) -> String {
    let detail = match &request.detail {
        RequestDetail::RunCommand(_) => "runCommand".into(),
        RequestDetail::ReadFiles(_) => "readFiles".into(),
        RequestDetail::ChangeFiles(_) => "changeFiles".into(),
        RequestDetail::AppPermission(_) => "appPermission".into(),
        RequestDetail::AppAccess(_) => "appAccess".into(),
        RequestDetail::Questions(_) => "questions".into(),
        RequestDetail::Unknown(raw) => unknown(raw, "kind"),
    };
    let mut words = vec!["request".to_string(), detail];
    words.extend(request.approvals.iter().map(approval));
    words.extend(request.refusals.iter().map(refusal));
    if let Some(r) = &request.recommended {
        words.push(format!("recommends {} {}", r.question, r.option.as_str()));
    }
    words.join(" ")
}

fn approval(approval: &Approval) -> String {
    match approval {
        Approval::ApproveOnce => "approveOnce".into(),
        Approval::ApproveForSession => "approveForSession".into(),
        Approval::Reply => "reply".into(),
        Approval::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn refusal(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Deny => "deny".into(),
        Refusal::DenyWithNote => "denyWithNote".into(),
        Refusal::CancelTask => "cancelTask".into(),
        Refusal::Dismiss => "dismiss".into(),
        Refusal::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn answer(answer: &RequestAnswer) -> String {
    match answer {
        RequestAnswer::ApproveOnce => "approveOnce".into(),
        RequestAnswer::ApproveForSession => "approveForSession".into(),
        RequestAnswer::Deny => "deny".into(),
        RequestAnswer::DenyWithNote => "denyWithNote".into(),
        RequestAnswer::CancelTask => "cancelTask".into(),
        RequestAnswer::Reply => "reply".into(),
        RequestAnswer::Dismiss => "dismiss".into(),
        RequestAnswer::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn request_reply(reply: &RequestReply) -> String {
    match reply {
        RequestReply::ApproveOnce(a) => format!("approveOnce {}", a.approval_token.0),
        RequestReply::ApproveForSession(a) => format!("approveForSession {}", a.approval_token.0),
        RequestReply::Deny => "deny".into(),
        RequestReply::DenyWithNote(_) => "denyWithNote".into(),
        RequestReply::CancelTask => "cancelTask".into(),
        RequestReply::Reply(r) => format!("reply {}", r.approval_token.0),
        RequestReply::Dismiss => "dismiss".into(),
        RequestReply::Unknown(raw) => unknown(raw, "answer"),
    }
}

fn resolution(resolution: &Resolution) -> String {
    match resolution {
        Resolution::Client(by) => format!("client {}", answer(&by.answer)),
        Resolution::Engine(by) => format!("engine {}", answer(&by.answer)),
        Resolution::Expired => "expired".into(),
        Resolution::Withdrawn => "withdrawn".into(),
        Resolution::TaskCancelled => "taskCancelled".into(),
        Resolution::Unknown(raw) => unknown(raw, "by"),
    }
}

fn away(away: Option<&AwayNotice>) -> String {
    let Some(away) = away else {
        return "away -".into();
    };
    let mut words = vec!["away".to_string()];
    words.extend(away.counts.iter().map(|count| match &count.kind {
        AwayKind::Messages => "messages".into(),
        AwayKind::Requests => "requests".into(),
        AwayKind::TasksFinished => "tasksFinished".into(),
        AwayKind::Failures => "failures".into(),
        AwayKind::Unknown(value) => format!("?{}", value.as_str()),
    }));
    words.join(" ")
}

fn rejection(reason: &CommandRejection) -> String {
    match reason {
        CommandRejection::UnknownCommand => "unknownCommand".into(),
        CommandRejection::UnsupportedVersion => "unsupportedVersion".into(),
        CommandRejection::HelloFirst => "helloFirst".into(),
        CommandRejection::NotFound => "notFound".into(),
        CommandRejection::NotOffered => "notOffered".into(),
        CommandRejection::RequestEnded => "requestEnded".into(),
        CommandRejection::NotShown => "notShown".into(),
        CommandRejection::IdReused => "idReused".into(),
        CommandRejection::Invalid => "invalid".into(),
        CommandRejection::SpaceFull => "spaceFull".into(),
        CommandRejection::TooManyDevices => "tooManyDevices".into(),
        CommandRejection::Busy => "busy".into(),
        CommandRejection::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn decision(decision: &Decision) -> String {
    match decision {
        Decision::Approve => "approve".into(),
        Decision::Deny => "deny".into(),
        Decision::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn reason(reason: &SuspendReason) -> String {
    match reason {
        SuspendReason::AwaitingAuthorization => "awaitingAuthorization".into(),
        SuspendReason::RateLimited => "rateLimited".into(),
        SuspendReason::ServerOffline => "serverOffline".into(),
        SuspendReason::Unknown(value) => format!("?{}", value.as_str()),
    }
}

fn unknown(raw: &Map<String, Value>, tag: &str) -> String {
    format!(
        "?{}",
        raw.get(tag).and_then(Value::as_str).unwrap_or_default()
    )
}

/// Ids are distinct types: this does not compile. `client-contract-check` builds it with
/// `--cfg 'misuse="mixed_ids"'` and expects error E0308.
#[cfg(misuse = "mixed_ids")]
pub fn mixed_ids(channel: client_contract::ChannelId) -> client_contract::BotId {
    channel
}
