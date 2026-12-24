import 'package:flutter/foundation.dart';
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import '../text/names.dart';
import '../words/words.dart';
import 'client.dart';

/// The client, with every name and label the service or a bot chose cleaned for display. The client
/// keeps what the service sent; the screens see only this.
///
/// What an event did not touch stays the same object, so a slice of it is not a change.
final class Shown implements Listenable {
  Shown(this.client);
  final Client client;

  ClientState? _raw;
  late ClientState _state;

  ClientState get state {
    final raw = client.state;
    if (!identical(raw, _raw)) {
      _state = _display(raw);
      _raw = raw;
    }
    return _state;
  }

  @override
  void addListener(VoidCallback listener) => client.addListener(listener);
  @override
  void removeListener(VoidCallback listener) => client.removeListener(listener);

  final _spaces = _Each<SpaceProfile>((space) => SpaceProfile(name: displayName(space.name)));
  final _bots = _Each<Bot>(_bot);
  final _channels = _Each<Channel>(_channel);
  final _removed = _Each<RemovedBot>(_removedBot);

  ClientState _display(ClientState raw) => raw.copyWith(
    space: raw.space == null ? null : _spaces.one(raw.space!),
    bots: _bots.all(raw.bots),
    channels: _channels.all(raw.channels),
    removedBots: raw.removedBots == null ? null : _removed.all(raw.removedBots!),
  );
}

/// Cleans each object once, for as long as someone holds it.
final class _Each<T extends Object> {
  _Each(this._clean);
  final T Function(T) _clean;
  final _done = Expando<Object>();

  T one(T raw) => (_done[raw] ??= _clean(raw)) as T;
  List<T> all(List<T> raw) => (_done[raw] ??= List<T>.unmodifiable(raw.map(one))) as List<T>;
}

String? _job(String? job) => switch (displayName(job ?? '')) {
  '' => null,
  final shown => shown,
};

String _name(String name, String unnamed) => switch (displayName(name)) {
  '' => unnamed,
  final shown => shown,
};

Bot _bot(Bot bot) => Bot(
  botId: bot.botId,
  name: _name(bot.name, t.bot.unnamed),
  role: displayName(bot.role),
  job: _job(bot.job),
  look: bot.look,
  pinned: bot.pinned,
  // One that cannot work until the owner does something shows as stopped, whatever keeps it.
  activity: bot.trouble == null || bot.activity == BotActivityKnown.paused ? bot.activity : BotActivityKnown.error,
  spaceId: bot.spaceId,
  paused: bot.paused,
  madeInFile: bot.madeInFile,
  trouble: bot.trouble,
  folderNotice: bot.folderNotice,
);

Channel _channel(Channel channel) => channel.name == null
    ? channel
    : Channel(
        channelId: channel.channelId,
        name: displayName(channel.name!),
        botIds: channel.botIds,
        unread: channel.unread,
        readUpTo: channel.readUpTo,
        lastMessage: channel.lastMessage,
        spaceId: channel.spaceId,
      );

RemovedBot _removedBot(RemovedBot bot) => RemovedBot(
  botId: bot.botId,
  name: _name(bot.name, t.bot.unnamed),
  job: _job(bot.job),
  look: bot.look,
  spaceId: bot.spaceId,
  channelId: bot.channelId,
  removedAt: bot.removedAt,
  lastMessage: bot.lastMessage,
  folderNotice: bot.folderNotice,
);
