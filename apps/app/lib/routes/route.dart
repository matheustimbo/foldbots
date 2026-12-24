import 'package:foldbots_client_contract/foldbots_client_contract.dart';

/// Where the app is. On the web it lives in the hash of the address, so the device's back and a reload
/// both work, and no address ever holds what a link does. A place above another one is its parent:
/// going back leads there. The hashes are those of the React app (`apps/web/src/ui/route.ts`), so a
/// link the owner already has opens the same place.
sealed class AppRoute {
  const AppRoute();

  String get hash;

  /// The place above.
  AppRoute get parent;

  /// The place that [hash] names. One that names nothing is the home.
  static AppRoute of(String hash) {
    if (_talk.firstMatch(hash) case final match?) {
      final channelId = ChannelId(_decoded(match[1]!));
      return match[2] == null ? TalkRoute(channelId) : EditChannelRoute(channelId);
    }
    if (_bot.firstMatch(hash) case final match?) {
      final back = match[3];
      for (final part in BotPart.values) {
        if (part.path == (match[2] ?? '')) {
          return EditBotRoute(part, BotId(_decoded(match[1]!)), back: back == null ? null : ChannelId(_decoded(back)));
        }
      }
    }
    return Place.values.firstWhere((place) => place.hash == hash, orElse: () => Place.home);
  }

  /// The conversation [channelId], or the home without one.
  static AppRoute talkOf(ChannelId? channelId) => channelId == null ? Place.home : TalkRoute(channelId);
}

/// The places with nothing of their own to name.
enum Place implements AppRoute {
  home('#/'),
  settings('#/ajustes'),
  devices('#/ajustes/aparelhos'),
  addDevice('#/ajustes/aparelhos/adicionar'),
  look('#/ajustes/aparencia'),
  newBot('#/novo-bot'),
  botFace('#/novo-bot/rosto'),
  botFolder('#/novo-bot/pasta'),
  newChannel('#/novo-canal'),
  notMine('#/pasta-sua');

  const Place(this.hash);

  @override
  final String hash;

  @override
  AppRoute get parent => switch (this) {
    home || settings || newBot || newChannel || notMine => home,
    devices || look => settings,
    addDevice => devices,
    botFace || botFolder => newBot,
  };
}

/// A conversation.
final class TalkRoute extends AppRoute {
  const TalkRoute(this.channelId);
  final ChannelId channelId;

  @override
  String get hash => '#/c/${Uri.encodeComponent(channelId.value)}';
  @override
  AppRoute get parent => Place.home;
  @override
  bool operator ==(Object other) => other is TalkRoute && other.channelId == channelId;
  @override
  int get hashCode => Object.hash(TalkRoute, channelId);
}

/// The page that changes a channel. It is over its conversation.
final class EditChannelRoute extends AppRoute {
  const EditChannelRoute(this.channelId);
  final ChannelId channelId;

  @override
  String get hash => '${TalkRoute(channelId).hash}/editar';
  @override
  AppRoute get parent => TalkRoute(channelId);
  @override
  bool operator ==(Object other) => other is EditChannelRoute && other.channelId == channelId;
  @override
  int get hashCode => Object.hash(EditChannelRoute, channelId);
}

/// The page that edits a bot, and what opens over it, with what each adds to the address.
enum BotPart {
  all(''),
  face('/rosto'),
  folder('/pasta');

  const BotPart(this.path);
  final String path;
}

final class EditBotRoute extends AppRoute {
  const EditBotRoute(this.part, this.botId, {this.back});
  final BotPart part;
  final BotId botId;

  /// The conversation it was opened from. Null: from the home.
  final ChannelId? back;

  EditBotRoute at(BotPart part) => EditBotRoute(part, botId, back: back);

  @override
  String get hash {
    final from = back;
    return '#/bot/${Uri.encodeComponent(botId.value)}${part.path}'
        '${from == null ? '' : '?c=${Uri.encodeComponent(from.value)}'}';
  }

  @override
  AppRoute get parent => part == BotPart.all ? AppRoute.talkOf(back) : at(BotPart.all);
  @override
  bool operator ==(Object other) =>
      other is EditBotRoute && other.part == part && other.botId == botId && other.back == back;
  @override
  int get hashCode => Object.hash(part, botId, back);
}

extension KindOfPlace on AppRoute {
  bool get isSettings => switch (this) {
    Place.settings || Place.devices || Place.addDevice || Place.look => true,
    _ => false,
  };

  /// The page that makes a bot, and what opens over it.
  bool get isMaking => switch (this) {
    Place.newBot || Place.botFace || Place.botFolder => true,
    _ => false,
  };

  /// The page of a channel: of a new one, or of one that is there.
  bool get isChannelPage => this == Place.newChannel || this is EditChannelRoute;
}

// An id is written with no slash of its own.
final _talk = RegExp(r'^#/c/(.+?)(/editar)?$');
final _bot = RegExp(r'^#/bot/([^/?]+)(/[a-z]+)?(?:\?c=(.+))?$');

/// A person may write an address by hand: one that does not decode names an id that is not there.
String _decoded(String part) {
  try {
    return Uri.decodeComponent(part);
  } on ArgumentError {
    return part;
  }
}
