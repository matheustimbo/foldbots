import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import '../words/words.dart';
import 'client.dart';

/// How a channel shows: one with a single bot and no name is that bot's conversation.

Bot? botById(ClientState state, BotId botId) {
  for (final bot in state.bots) {
    if (bot.botId == botId) return bot;
  }
  return null;
}

Channel? channelById(ClientState state, ChannelId channelId) {
  for (final channel in state.channels) {
    if (channel.channelId == channelId) return channel;
  }
  return null;
}

/// The bot that was removed and left the conversation [channelId].
RemovedBot? removedIn(ClientState state, ChannelId channelId) {
  for (final bot in state.removedBots ?? const <RemovedBot>[]) {
    if (bot.channelId == channelId) return bot;
  }
  return null;
}

/// The bot whose conversation the channel is, or null for a channel with a name of its own.
Bot? directBot(ClientState state, Channel channel) {
  if (channel.name != null || channel.botIds.length != 1) return null;
  final bot = botById(state, channel.botIds.single);
  if (bot != null) return bot;
  final removed = removedIn(state, channel.channelId);
  return removed == null ? null : stillOf(removed);
}

final _still = Expando<Bot>();

/// A bot that is gone, as what it left shows it: with the face of one that does nothing. The same
/// object for the same bot.
Bot stillOf(RemovedBot bot) => _still[bot] ??= Bot(
  botId: bot.botId,
  name: bot.name,
  role: '',
  job: bot.job,
  look: bot.look,
  pinned: false,
  activity: BotActivityKnown.paused,
);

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
Channel? channelOfBot(ClientState state, BotId botId) {
  for (final channel in state.channels) {
    if (channel.name == null && channel.botIds.length == 1 && channel.botIds.single == botId) return channel;
  }
  return null;
}

String channelName(ClientState state, Channel channel) {
  final bot = directBot(state, channel);
  if (bot != null) return bot.name;
  final name = channel.name ?? '';
  return name.isEmpty ? t.channel.unnamed : t.channel.named(name);
}
