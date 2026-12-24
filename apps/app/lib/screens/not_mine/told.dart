import 'package:flutter/foundation.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../text/names.dart';
import '../../words/words.dart';

/// A bot that the page tells of.
typedef ToldBot = ({
  BotId botId,
  String name,
  String folder,

  /// It is no longer in the space.
  bool isRemoved,
  bool isPaused,

  /// Its conversation, when there is one to read.
  ChannelId? talk,
});

/// What the page says. Two are equal when it says the same, so an event that changes none of it builds nothing again.
@immutable
final class Told {
  const Told._({
    required this.held,
    required this.all,
    required this.bots,
    required this.isOwn,
    required this.device,
    required this.deviceName,
    required this.isDeviceIn,
    required this.at,
    required this.canPause,
  });

  /// Of [notices], as [state] has things now.
  factory Told.of(ClientState state, FolderNotices notices) {
    // What this device did itself is no news: the page is about what another did after that, once it is read.
    final others = ofAnother(notices.held, state.clientId);
    final held = others.isEmpty ? notices.held : others;
    final first = held.first.notice;
    return Told._(
      held: held,
      all: notices.held,
      bots: [
        for (final HeldNotice(:bot, :removed, :notice) in held)
          (
            botId: bot.botId,
            name: bot.name,
            folder: displayName(notice.folderName.value),
            isRemoved: removed,
            isPaused: botById(state, bot.botId)?.paused ?? false,
            talk: channelOfBot(state, bot.botId)?.channelId,
          ),
      ],
      isOwn: notices.own,
      device: first.clientId,
      deviceName: switch (displayName(first.deviceName)) {
        '' => t.devices.unnamed,
        final name => name,
      },
      isDeviceIn: state.devices?.any((d) => d.clientId == first.clientId) ?? false,
      at: first.at,
      canPause: mayPause(state),
    );
  }

  /// The notices the page is about, and all that the service shows of the same bots.
  final List<HeldNotice> held;
  final List<HeldNotice> all;
  final List<ToldBot> bots;

  /// This device left them, so another one dismisses them.
  final bool isOwn;

  /// The device that did it.
  final ClientId device;
  final String deviceName;
  final bool isDeviceIn;
  final Timestamp at;
  final bool canPause;

  /// Changes with what the owner is about to dismiss.
  String get about => held.map((h) => '${h.bot.botId.value} ${h.notice.noticeId.value}').join('\n');

  static bool _isSame(List<HeldNotice> a, List<HeldNotice> b) =>
      a.length == b.length &&
      a.indexed.every((each) {
        final (i, one) = each;
        final other = b[i];
        return one.bot.botId == other.bot.botId &&
            one.bot.name == other.bot.name &&
            noticeKey(one.notice) == noticeKey(other.notice) &&
            listEquals(_ids(one.behind), _ids(other.behind));
      });

  static List<FolderNoticeId>? _ids(List<FolderNotice>? notices) => notices?.map((n) => n.noticeId).toList();

  @override
  bool operator ==(Object other) =>
      other is Told &&
      _isSame(other.held, held) &&
      _isSame(other.all, all) &&
      listEquals(other.bots, bots) &&
      other.isOwn == isOwn &&
      other.device == device &&
      other.deviceName == deviceName &&
      other.isDeviceIn == isDeviceIn &&
      other.at == at &&
      other.canPause == canPause;
  @override
  int get hashCode => Object.hash(about, isOwn, device, deviceName, isDeviceIn, at, canPause);
}

/// The first notice of a folder that waits for the owner.
FolderNotices? firstFolderNotice(ClientState state) => noticeQueue(state).whereType<FolderNotices>().firstOrNull;
