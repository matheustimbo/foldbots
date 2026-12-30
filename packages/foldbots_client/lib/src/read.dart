// What the screens read out of the state. Pure.
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'collections.dart';
import 'history.dart';
import 'state.dart';
import 'status.dart';

/// The first contract version with the notices of folders, and the abilities.
const abilitiesSince = 5;

/// A time of the contract in ms, or null for one that is no time: the contract checks its shape, and
/// not the calendar.
int? instantOf(Timestamp? at) =>
    at == null ? null : DateTime.tryParse(at.value)?.millisecondsSinceEpoch;
int milliseconds(Timestamp? at) => instantOf(at) ?? 0;

Bot? botById(ClientState state, BotId botId) =>
    state.bots.find((b) => b.botId == botId);

Channel? channelById(ClientState state, ChannelId channelId) =>
    state.channels.find((c) => c.channelId == channelId);

/// Whether a message can be for some of the bots of its channel. An older service gives it to all.
bool sendsToSome(ClientState state) =>
    (state.serviceVersion ?? 0) >= abilitiesSince;

/// The service does this part of version 5. One of version 4 names no part, and does none.
bool offers(ClientState state, AbilityKnown ability) =>
    (state.serviceVersion ?? 0) >= abilitiesSince &&
    state.abilities.contains(ability);

/// The devices that came in and that the owner did not dismiss yet, the one that came first first.
List<Device> newcomers(ClientState state) {
  final dismissed = {
    for (final command in state.pending.values)
      if (command is NoticeDevice) command.clientId,
  };
  return [
    for (final d in state.devices ?? const <Device>[])
      if (!d.noticed &&
          d.clientId != state.clientId &&
          !dismissed.contains(d.clientId))
        d,
  ];
}

// Conversations

/// A bot that is gone, and the conversation it left.
RemovedBot? removedIn(ClientState state, ChannelId channelId) =>
    state.removedBots?.find((b) => b.channelId == channelId);

final _still = Expando<Bot>();

/// A bot that is gone, as what it left shows it: with the face of one that does nothing. The same
/// object for the same [of].
Bot _stillOf(Object of, BotId botId, String name, String? job, Look look) =>
    _still[of] ??= Bot(
      botId: botId,
      name: name,
      role: '',
      job: job,
      look: look,
      pinned: false,
      activity: BotActivityKnown.paused,
    );

Bot _removedAsBot(RemovedBot bot) =>
    _stillOf(bot, bot.botId, bot.name, bot.job, bot.look);

/// The bot whose conversation the channel is, or null for a channel with a name of its own.
Bot? directBot(ClientState state, Channel channel) {
  if (channel.name != null || channel.botIds.length != 1) return null;
  final bot = botById(state, channel.botIds.single);
  if (bot != null) return bot;
  final removed = removedIn(state, channel.channelId);
  return removed == null ? null : _removedAsBot(removed);
}

/// Who wrote a message: a bot of the space, or one that was removed from it.
Bot? writerIn(ClientState state, BotId botId) {
  final bot = botById(state, botId);
  if (bot != null) return bot;
  final removed = state.removedBots?.find((b) => b.botId == botId);
  if (removed != null) return _removedAsBot(removed);
  final face = state.faces[botId];
  return face == null
      ? null
      : _stillOf(face, face.botId, face.name, face.job, face.look);
}

final _left = Expando<Channel>();

/// The conversation that a removed bot left. The same object for the same bot.
Channel channelOfRemoved(RemovedBot bot) => _left[bot] ??= Channel(
  channelId: bot.channelId,
  name: null,
  botIds: [bot.botId],
  unread: 0,
  readUpTo: null,
  lastMessage: bot.lastMessage,
);

/// A conversation the owner can open: one of the space, or one that a removed bot left.
Channel? talkIn(ClientState state, ChannelId channelId) {
  final channel = channelById(state, channelId);
  if (channel != null) return channel;
  final removed = removedIn(state, channelId);
  return removed == null ? null : channelOfRemoved(removed);
}

/// The bot's own conversation.
Channel? channelOfBot(ClientState state, BotId botId) => state.channels.find(
  (c) => c.name == null && c.botIds.length == 1 && c.botIds.single == botId,
);

// The home

/// A row of the home. A bot that asks in a channel has a row there for itself, so a row is not known
/// by its conversation alone.
typedef HomeRowId = ({ChannelId channelId, BotId? botId});

/// The home's groups: who needs the owner, who works, and the other conversations. A conversation is
/// in one of them only, but for a channel where several bots ask.
final class HomeRows {
  const HomeRows({
    required this.waiting,
    required this.working,
    required this.talks,
  });
  final List<HomeRowId> waiting;
  final List<HomeRowId> working;
  final List<HomeRowId> talks;

  @override
  bool operator ==(Object other) =>
      other is HomeRows &&
      sameList(waiting, other.waiting) &&
      sameList(working, other.working) &&
      sameList(talks, other.talks);
  @override
  int get hashCode => Object.hash(
    Object.hashAll(waiting),
    Object.hashAll(working),
    Object.hashAll(talks),
  );
}

/// The activities of a bot at work. One that this build cannot name is one of them.
const _working = {
  BotActivityKnown.thinking,
  BotActivityKnown.working,
  BotActivityKnown.writing,
  BotActivityKnown.rateLimited,
};

/// What waits for the owner is what the service holds as open, whatever the owner answered: a
/// request leaves when the service says it ended. One row per bot and channel, the oldest first, and
/// then the bots that stopped.
HomeRows homeRows(ClientState state) {
  final channels = {for (final c in state.channels) c.channelId: c};
  final bots = {for (final b in state.bots) b.botId: b};
  final waiting = <HomeRowId>{
    for (final r in state.requests)
      if (channels.containsKey(r.channelId) && bots.containsKey(r.botId))
        (channelId: r.channelId, botId: r.botId),
  };
  final placed = {for (final row in waiting) row.channelId};
  final working = <HomeRowId>[];
  final pinned = <HomeRowId>[];
  final others = <(HomeRowId, int)>[];
  for (final channelId in state.recent) {
    final channel = channels[channelId];
    if (channel == null || placed.contains(channelId)) continue;
    final bot = channel.name == null && channel.botIds.length == 1
        ? bots[channel.botIds.single]
        : null;
    final row = (channelId: channelId, botId: bot?.botId);
    if (bot?.activity == BotActivityKnown.error) {
      waiting.add(row);
    } else if (bot != null &&
        (bot.activity is BotActivityUnknown ||
            _working.contains(bot.activity))) {
      working.add(row);
    } else if (bot?.pinned == true) {
      pinned.add(row);
    } else {
      others.add((row, _lastAt(channel.lastMessage)));
    }
  }
  // The conversations of removed bots among the others, each where its last message puts it: right
  // before the first that is older.
  for (final bot in state.removedBots ?? const <RemovedBot>[]) {
    final at = milliseconds(bot.lastMessage?.sentAt ?? bot.removedAt);
    final next = others.indexWhere((row) => row.$2 < at);
    final row = (channelId: bot.channelId, botId: bot.botId);
    others.insert(next < 0 ? others.length : next, (row, at));
  }
  return HomeRows(
    waiting: waiting.toList(),
    working: working,
    talks: [...pinned, for (final (row, _) in others) row],
  );
}

int _lastAt(MessagePreview? last) =>
    last == null ? -8640000000000000 : milliseconds(last.sentAt);

/// What a row of the home shows. Two are equal when they show the same.
typedef HomeRow = ({
  Channel channel,

  /// Null for a channel: it shows its bots.
  Bot? bot,

  /// The bot was removed, and its conversation stays to be read.
  bool isRemoved,

  /// The oldest request of the bot there that waits, how many wait, and the owner's answer to it.
  RequestSummary? request,
  int requests,
  Answer? answer,

  /// The bot that wrote the last message, in a channel.
  Bot? lastWriter,

  /// There is something to do from the row, other than to open its conversation.
  bool hasMenu,
});

// Requests

/// The answers a client may offer for a request it read: every refusal it knows, and the approvals
/// only when it knows the kind of the detail, so it can show all of it. `reply` answers questions
/// and nothing else.
({List<ApprovalKnown> approvals, List<RefusalKnown> refusals}) offeredAnswers(
  BotRequest request,
) {
  final detail = request.detail;
  bool fits(ApprovalKnown approval) =>
      detail is! RequestDetailUnknown &&
      (approval == ApprovalKnown.reply) == (detail is Questions);
  return (
    approvals: request.approvals
        .whereType<ApprovalKnown>()
        .where(fits)
        .toList(),
    refusals: request.refusals.whereType<RefusalKnown>().toList(),
  );
}

/// How a request ended, as far as this client knows. Null: it does not know that it did.
({RequestSummary request, Resolution? resolution})? endedRequest(
  ClientState state,
  RequestSummary asked,
) {
  final kept = state.endedPages[asked.channelId]?.requests.find(
    (e) => e.request.requestId == asked.requestId,
  );
  if (kept != null) return (request: kept.request, resolution: kept.resolution);
  final seen = state.ended.find((e) => e.request.requestId == asked.requestId);
  return seen == null
      ? null
      : (request: seen.request, resolution: seen.resolution);
}

// Messages

/// A text of the owner as they wrote it: what is left of it to arrive, and one state for all of it.
final class OutgoingText {
  const OutgoingText({
    required this.id,
    required this.text,
    required this.status,
    this.to,
    this.attachments = const [],
  });
  final CommandId id;
  final String text;

  /// Its pictures, whose bytes [FoldClient.fileHere] has for as long as it keeps them.
  final List<AttachmentRef> attachments;

  /// The bots it is for. Null: all of the channel.
  final List<BotId>? to;
  final Delivery status;

  @override
  bool operator ==(Object other) =>
      other is OutgoingText &&
      other.id == id &&
      other.text == text &&
      other.status == status &&
      sameList(other.to, to) &&
      sameList(other.attachments, attachments);
  @override
  int get hashCode => Object.hash(id, text, status);
}

/// The owner's texts on their way to a channel, oldest first. One part that stopped is the state of
/// its text.
List<OutgoingText> outgoingTexts(ClientState state, ChannelId channelId) {
  final texts = <CommandId, OutgoingText>{};
  for (final part in state.outgoing) {
    if (part.channelId != channelId) continue;
    final before = texts[part.textId];
    final status = switch ((before?.status, part.status)) {
      (final Failed failed, _) => failed,
      (_, final Failed failed) => failed,
      (null || Accepted(), final status) => status,
      (final before?, _) => before,
    };
    texts[part.textId] = OutgoingText(
      id: part.textId,
      text: '${before?.text ?? ''}${part.text}',
      to: part.to,
      attachments: [...?before?.attachments, ...part.attachments],
      status: status,
    );
  }
  return texts.values.toList();
}

/// Whether the owner made a message or an answer of their own that the service did not take, as far
/// as this client knows. To approve or refuse with nothing more is a press, and not a text.
bool hasUnsentText(ClientState state) =>
    state.outgoing.any((o) => o.status is! Accepted) ||
    state.answers.values.any(
      (a) =>
          a.status is! Accepted &&
          (a.reply is Replies || a.reply is DenialNote),
    );

/// The faded messages older than the history held.
List<Message> fadedBefore(ClientState state, ChannelId channelId) {
  final faded = state.faded[channelId] ?? const <Message>[];
  final history = state.histories[channelId];
  if (history == null) return faded;
  final first = history.messages.firstOrNull?.messageId;
  if (!history.hasOlder || faded.isEmpty) return const [];
  final at = faded.indexWhere((m) => m.messageId == first);
  return at <= 0 ? const [] : faded.sublist(0, at);
}

/// The last joined history of each faded one, so that each reader of a state does not join it again.
final _joined = Expando<({History? of, History shown})>();

final _nothing = History(const [], hasOlder: false);

/// The messages to show for a channel: the history held, under what is still being read again.
/// Null: nothing was read yet.
History? shownHistory(ClientState state, ChannelId channelId) {
  final history = state.histories[channelId];
  final all = state.faded[channelId];
  if (all == null || all.isEmpty) {
    return history ?? (all == null ? null : _nothing);
  }
  final last = _joined[all];
  if (last != null && identical(last.of, history)) return last.shown;
  final faded = fadedBefore(state, channelId);
  final History shown;
  if (history == null) {
    shown = History(faded, hasOlder: false);
  } else if (faded.isEmpty) {
    shown = history;
  } else {
    final was = last?.shown;
    final joined = History([
      ...faded,
      ...history.messages,
    ], hasOlder: history.hasOlder);
    // A message that changed in its place is no other order.
    shown = was != null && sameList(was.order.ids, joined.order.ids)
        ? was.withMessages(joined.messages, hasOlder: joined.hasOlder)
        : joined;
  }
  _joined[all] = (of: history, shown: shown);
  return shown;
}

/// The end of a request as a line of the log.
typedef EndedLine = ({
  RequestSummary request,
  Resolution? resolution,

  /// It ended while this client watched.
  bool watched,
});

/// The requests of a channel that ended, by the message each one's line goes after; null: before
/// every message shown. The line goes where the bot asked, which the service says. When it does not,
/// the line goes where this client saw the request end, and else by the times. One whose place is
/// older than what is held is left out until the page with its message is read.
Map<MessageId?, List<EndedLine>> endedLines(
  ClientState state,
  ChannelId channelId,
) {
  final shown = shownHistory(state, channelId);
  final hasOlder = shown?.hasOlder ?? true;
  final watched = {
    for (final e in state.ended)
      if (e.request.channelId == channelId) e.request.requestId: e,
  };
  final kept = state.endedPages[channelId]?.requests ?? const <EndedRequest>[];
  final all = <BotRequestId, (RequestSummary, Resolution?)>{
    for (final e in kept) e.request.requestId: (e.request, e.resolution),
  };
  for (final e in watched.values) {
    all.putIfAbsent(e.request.requestId, () => (e.request, e.resolution));
  }
  final lines = <MessageId?, List<EndedLine>>{};
  for (final (request, resolution) in sortedBy(
    all.values,
    (a, b) =>
        milliseconds(a.$1.openedAt).compareTo(milliseconds(b.$1.openedAt)),
  )) {
    final seen = watched[request.requestId];
    final place = request.place;
    MessageId? after;
    if (place == null && seen != null) {
      after = seen.after;
    } else {
      after = place == null
          ? _newestBefore(shown, milliseconds(request.openedAt))
          : place.after;
      if (after == null || shown?.order.placeOf(after) == null) {
        if (hasOlder) continue;
        after = null;
      }
    }
    (lines[after] ??= []).add((
      request: request,
      resolution: resolution,
      watched: seen != null,
    ));
  }
  return lines;
}

MessageId? _newestBefore(History? shown, int opened) => shown?.messages.reversed
    .find((m) => milliseconds(m.sentAt) <= opened)
    ?.messageId;

/// The oldest ended request held of a channel, when older ones may belong among the messages held:
/// with every message of the channel held, all of them do.
BotRequestId? endedBefore(ClientState state, ChannelId channelId) {
  final page = state.endedPages[channelId];
  final first = page?.requests.firstOrNull?.request;
  final history = state.histories[channelId];
  if (page == null ||
      !page.hasOlder ||
      page.isStale ||
      first == null ||
      history == null) {
    return null;
  }
  final message = history.hasOlder ? history.messages.firstOrNull : null;
  return message == null ||
          milliseconds(first.openedAt) >= milliseconds(message.sentAt)
      ? first.requestId
      : null;
}
