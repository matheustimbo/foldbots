import 'package:flutter/foundation.dart';
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import '../words/words.dart';
import 'channels.dart';
import 'client.dart';

/// The home's groups: who needs the owner, who works, and the other conversations. A conversation is in
/// one of them only.
enum RowGroup { waiting, working, talks }

/// One row of the home. Two rows of the same things are equal, so an event that changed another
/// conversation changes no row.
@immutable
final class TalkRow {
  const TalkRow({required this.bot, required this.channel, this.requests = const [], this.removed = false});

  /// Null for a channel with a name of its own.
  final Bot? bot;
  final Channel channel;

  /// What the bot asks in it, the oldest first. A row that waits with none is of a bot that stopped.
  final List<RequestSummary> requests;

  /// The bot was removed, and its conversation stays to be read.
  final bool removed;

  @override
  bool operator ==(Object other) =>
      other is TalkRow &&
      identical(other.bot, bot) &&
      identical(other.channel, channel) &&
      other.removed == removed &&
      listEquals(other.requests, requests);
  @override
  int get hashCode => Object.hash(identityHashCode(bot), identityHashCode(channel), removed, requests.length);
}

@immutable
final class Groups {
  const Groups({required this.waiting, required this.working, required this.talks});
  final List<TalkRow> waiting;
  final List<TalkRow> working;
  final List<TalkRow> talks;

  List<TalkRow> of(RowGroup group) => switch (group) {
    RowGroup.waiting => waiting,
    RowGroup.working => working,
    RowGroup.talks => talks,
  };
}

/// Whether the bot shows as at work. An activity this build cannot name is still work: it is never idle.
bool isAtWork(BotActivity activity) => switch (activity) {
  BotActivityKnown.thinking || BotActivityKnown.working || BotActivityKnown.writing => true,
  BotActivityKnown.rateLimited || BotActivityUnknown() => true,
  _ => false,
};

ClientState? _from;
Groups? _last;

/// What waits for the owner is what the service holds as open, whatever the owner answered: a request
/// leaves when the service says it ended. One row per bot and channel, the oldest first, and then the
/// bots that stopped.
///
/// It keeps its last answer: while no list it reads changed, it gives the same object.
Groups groupsOf(ClientState state) {
  final (from, last) = (_from, _last);
  if (from != null &&
      last != null &&
      identical(from.requests, state.requests) &&
      identical(from.bots, state.bots) &&
      identical(from.channels, state.channels) &&
      identical(from.recent, state.recent) &&
      identical(from.removedBots, state.removedBots)) {
    return last;
  }
  _from = state;
  return _last = _groups(state);
}

Groups _groups(ClientState state) {
  final bots = {for (final bot in state.bots) bot.botId: bot};
  final channels = {for (final channel in state.channels) channel.channelId: channel};
  final asking = <(ChannelId, BotId), TalkRow>{};
  for (final request in state.requests) {
    final key = (request.channelId, request.botId);
    final (bot, channel) = (bots[request.botId], channels[request.channelId]);
    if (asking[key] case final row?) {
      row.requests.add(request);
    } else if (bot != null && channel != null) {
      asking[key] = TalkRow(bot: bot, channel: channel, requests: [request]);
    }
  }
  final waiting = asking.values.toList();
  final placed = {for (final row in waiting) row.channel.channelId};
  final working = <TalkRow>[];
  final pinned = <TalkRow>[];
  final others = <TalkRow>[];
  for (final channelId in state.recent) {
    final channel = channels[channelId];
    if (channel == null || placed.contains(channelId)) continue;
    final direct = channel.name == null && channel.botIds.length == 1;
    final bot = !direct ? null : bots[channel.botIds.single] ?? directBot(state, channel);
    final row = TalkRow(bot: bot, channel: channel);
    if (bot == null) {
      others.add(row);
    } else if (bot.activity == BotActivityKnown.error) {
      waiting.add(row);
    } else if (isAtWork(bot.activity)) {
      working.add(row);
    } else {
      (bot.pinned ? pinned : others).add(row);
    }
  }
  return Groups(waiting: waiting, working: working, talks: [...pinned, ..._withRemoved(state, others)]);
}

int _at(Timestamp? at) => at == null ? -1 : DateTime.tryParse(at.value)?.millisecondsSinceEpoch ?? -1;

/// The conversations of removed bots among the others, each where its last message puts it: right
/// before the first that is older.
List<TalkRow> _withRemoved(ClientState state, List<TalkRow> talks) {
  for (final bot in state.removedBots ?? const <RemovedBot>[]) {
    final at = _at(bot.lastMessage?.sentAt ?? bot.removedAt);
    final next = talks.indexWhere((row) => _at(row.channel.lastMessage?.sentAt) < at);
    talks.insert(
      next < 0 ? talks.length : next,
      TalkRow(bot: stillOf(bot), channel: channelOfRemoved(bot), removed: true),
    );
  }
  return talks;
}

/// "Convites", "Convites e Site", "Convites e mais 2".
String namesOf(List<String> names) => switch (names) {
  [] => '',
  [final one] => one,
  [final one, final two] => t.names.two(one, two),
  [final first, ...] => t.names.more(first, names.length - 1),
};
