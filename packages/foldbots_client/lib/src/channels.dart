// A channel the owner makes, or one they change: what they filled in, what still misses, and the
// command it becomes. Pure.
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'bots.dart';
import 'collections.dart';
import 'read.dart';
import 'state.dart';

/// The longest name, and the fewest and the most bots of a channel: the contract's bounds.
const channelNameMax = 80;
const channelBotsMin = 2;
const channelBotsMax = 8;

/// Whether the owner can make and change channels here at all.
bool canMakeChannels(ClientState state) =>
    offers(state, AbilityKnown.channels) && state.spaces.isNotEmpty;

/// The channel the owner can change under this id. A bot's own conversation is none.
Channel? editable(ClientState state, ChannelId channelId) {
  final channel = channelById(state, channelId);
  return canMakeChannels(state) && channel?.name != null ? channel : null;
}

/// Bots and channels are as many as there can be, in all the spaces. A bot that was removed is not
/// among them.
bool isFull(ClientState state) => state.channels.length >= conversationsMax;

SpaceId? _spaceOf(ClientState state, Channel? of) =>
    of?.spaceId ?? state.spaces.firstOrNull?.spaceId;

/// The bots that can be in it: those of its space.
List<Bot> botsFor(ClientState state, Channel? of) {
  final space = _spaceOf(state, of);
  return [
    for (final bot in state.bots)
      if (bot.spaceId == null || bot.spaceId == space) bot,
  ];
}

ChannelDraft channelDraft(Channel? of) =>
    ChannelDraft(of: of, name: of?.name ?? '', botIds: of?.botIds ?? const []);

/// The draft that a command came from, for a page that opens while the service has it, or after it
/// was refused.
ChannelDraft askedDraft(Channel? of, Command asked) =>
    channelDraft(of).copyWith(
      name: switch (asked) {
        MakeChannel(:final name) => name,
        EditChannel(:final name) => name,
        _ => null,
      },
      botIds: switch (asked) {
        MakeChannel(:final botIds) => botIds,
        EditChannel(:final botIds) => botIds,
        _ => null,
      },
    );

bool _isSameSet(List<BotId> a, List<BotId> b) =>
    a.length == b.length && a.every(b.contains);
bool _isRenamed(ChannelDraft draft) =>
    tidy(draft.name) != tidy(draft.of?.name ?? '');
bool _hasOtherBots(ChannelDraft draft) =>
    !_isSameSet(draft.botIds, draft.of?.botIds ?? const []);

/// There is something to save, or to lose.
bool isChannelChanged(ChannelDraft draft) =>
    _isRenamed(draft) || _hasOtherBots(draft);

/// Puts the bot in, or takes it out. One more than there is room for stays out.
ChannelDraft toggled(ChannelDraft draft, BotId botId) {
  if (draft.botIds.contains(botId)) {
    return draft.copyWith(
      botIds: [
        for (final id in draft.botIds)
          if (id != botId) id,
      ],
    );
  }
  return draft.botIds.length >= channelBotsMax
      ? draft
      : draft.copyWith(botIds: [...draft.botIds, botId]);
}

/// What still misses: the name, and how many bots at least. One that lost its bots can be given
/// another name without more of them.
({bool name, int bots}) missingIn(ChannelDraft draft) {
  final left = channelBotsMin - draft.botIds.length;
  return (
    name: !isGiven(draft.name),
    bots: (draft.of != null && !_hasOtherBots(draft)) || left < 0 ? 0 : left,
  );
}

/// The other channel of the space that has the name.
Channel? channelNamed(ClientState state, Channel? of, String name) {
  final space = _spaceOf(state, of);
  return state.channels.find(
    (c) =>
        c.channelId != of?.channelId &&
        (c.spaceId ?? space) == space &&
        switch (c.name) {
          null => false,
          final called => sameName(called, name),
        },
  );
}

/// The command that saves it, or null while something misses or nothing changed. An edit says only
/// what changed.
Command? channelCommand(ClientState state, ChannelDraft draft) {
  final missing = missingIn(draft);
  final spaceId = _spaceOf(state, draft.of);
  if (spaceId == null ||
      !canMakeChannels(state) ||
      missing.name ||
      missing.bots > 0 ||
      !isChannelChanged(draft)) {
    return null;
  }
  final name = tidy(draft.name);
  return switch (draft.of) {
    null => MakeChannel(spaceId: spaceId, name: name, botIds: draft.botIds),
    final of => EditChannel(
      channelId: of.channelId,
      name: _isRenamed(draft) ? name : null,
      botIds: _hasOtherBots(draft) ? draft.botIds : null,
    ),
  };
}

/// The channel that a command made, for when the service does not say so: it no longer knows the
/// command, and finds the name taken. A space has one channel of a name, and one with the same bots
/// too is that one.
ChannelId? channelMadeBy(ClientState state, MakeChannel command) => state
    .channels
    .find((c) => c.name == command.name && _isSameSet(c.botIds, command.botIds))
    ?.channelId;

/// The draft after the space changed: without the bots that left, and with what the owner did not
/// touch as it is now.
ChannelDraft followed(ClientState state, ChannelDraft draft) {
  final was = draft.of;
  final isIn = {for (final bot in state.bots) bot.botId};
  final of = was == null ? null : channelById(state, was.channelId) ?? was;
  return ChannelDraft(
    of: of,
    name: was != null && !_isRenamed(draft) ? of?.name ?? '' : draft.name,
    botIds: was != null && !_hasOtherBots(draft)
        ? of?.botIds ?? const []
        : [
            for (final id in draft.botIds)
              if (isIn.contains(id)) id,
          ],
  );
}
