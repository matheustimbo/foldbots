// The notices of what a device did: put a bot in a folder that already existed, came in, or began an
// update. Pure: the state in, what the
// owner is to be told out.
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'collections.dart';
import 'read.dart';
import 'state.dart';
import 'update.dart';

/// The oldest notice of a bot that was not dismissed.
final class HeldNotice {
  const HeldNotice({
    required this.bot,
    required this.removed,
    required this.notice,
    required this.behind,
  });
  final BotFace bot;

  /// The bot is no longer in the space.
  final bool removed;
  final FolderNotice notice;

  /// Those that wait behind it, oldest first. Null until this client read them as they are now.
  final List<FolderNotice>? behind;
}

/// Changes whenever the one shown, or how many wait behind it, does.
String noticeKey(FolderNotice notice) =>
    '${notice.waiting} ${notice.noticeId.value}';

/// The notice the service shows of a bot, whether it is still in the space or not.
FolderNotice? noticeOf(ClientState state, BotId botId) {
  final bot = botById(state, botId);
  final shown = bot != null
      ? bot.folderNotice
      : state.removedBots?.find((b) => b.botId == botId)?.folderNotice;
  return shown ??
      state.removedNotices.find((n) => n.bot.botId == botId)?.notice;
}

/// The notices this device shows, once for each bot, the oldest first. The device that left one
/// cannot dismiss it, and shows it only while others wait behind it, which another device can have
/// left.
List<HeldNotice> folderNotices(ClientState state) {
  final held = <BotId, HeldNotice>{};
  void hold(BotFace bot, FolderNotice? notice, {required bool removed}) {
    if (notice == null) return;
    held[bot.botId] = HeldNotice(
      bot: bot,
      removed: removed,
      notice: notice,
      behind: _behind(state, bot.botId, notice),
    );
  }

  for (final RemovedBotNotice(:bot, :notice) in state.removedNotices) {
    hold(bot, notice, removed: true);
  }
  for (final Bot(:botId, :name, :job, :look, :folderNotice) in state.bots) {
    final face = BotFace(botId: botId, name: name, job: job, look: look);
    hold(face, folderNotice, removed: false);
  }
  for (final RemovedBot(:botId, :name, :job, :look, :folderNotice)
      in state.removedBots ?? const <RemovedBot>[]) {
    final face = BotFace(botId: botId, name: name, job: job, look: look);
    hold(face, folderNotice, removed: true);
  }
  return sortedBy(
    held.values.where(
      (h) => h.notice.clientId != state.clientId || h.notice.waiting > 0,
    ),
    (a, b) => milliseconds(a.notice.at).compareTo(milliseconds(b.notice.at)),
  );
}

List<FolderNotice>? _behind(
  ClientState state,
  BotId botId,
  FolderNotice notice,
) {
  final read = state.folderNotices[botId]?.notices;
  return read != null &&
          read.isNotEmpty &&
          noticeKey(read.first) == noticeKey(notice)
      ? read.sublist(1)
      : null;
}

/// One thing to tell the owner.
sealed class Notice {
  const Notice();
}

/// A device that came in.
final class DeviceNotice extends Notice {
  const DeviceNotice(this.device);
  final Device device;
}

/// A device began an update.
final class UpdateBegunNotice extends Notice {
  const UpdateBegunNotice(this.notice, {required this.behind});
  final UpdateNotice notice;

  /// How many more are known to come behind it.
  final int behind;
}

/// Another device wrote a routine, which goes on after that device is taken out.
final class RoutineWrittenNotice extends Notice {
  const RoutineWrittenNotice(this.routine, this.notice);
  final Routine routine;
  final RoutineNotice notice;
}

/// The update that this device began did not end well: the page of updates says why.
final class UpdateEndedNotice extends Notice {
  const UpdateEndedNotice(this.how);
  final BadEnd how;
}

/// The bots that one device put in folders of theirs.
final class FolderNotices extends Notice {
  const FolderNotices(this.held, {required this.own});

  /// One of the same device each, the oldest first, and never none.
  final List<HeldNotice> held;

  /// This device left them, so another one dismisses them.
  final bool own;
}

/// One queue. A device that came in, that began an update, or that wrote a routine, goes first: it can be the owner's only
/// alarm, and nothing may hold it back. Then how the owner's own update ended, and the folders, those
/// that one device left as one, at the place of its oldest. What this device cannot dismiss goes last,
/// or it would hold back the rest until another device does. In each of them, from the oldest to the
/// newest. While the service changes its version nothing can be answered, and there is none.
List<Notice> noticeQueue(ClientState state) {
  if (isChanging(state)) return const [];
  final sent = {
    for (final command in state.pending.values)
      if (command is NoticeBots)
        for (final notice in command.notices) notice.noticeId,
  };
  final byDevice = <ClientId, List<HeldNotice>>{};
  for (final held in folderNotices(state)) {
    if (sent.contains(held.notice.noticeId)) continue;
    (byDevice[held.notice.clientId] ??= []).add(held);
  }
  final begun = _updateBegun(state);
  final alarms = sortedBy(<({Timestamp at, Notice notice})>[
    for (final device in newcomers(state))
      (at: device.addedAt, notice: DeviceNotice(device)),
    if (begun != null) (at: begun.notice.at, notice: begun),
    for (final routine in state.routines.byId.values)
      for (final notice in routine.notices)
        if (notice.clientId != state.clientId &&
            !state.pending.values.any(
              (c) => c is DismissRoutineNotice && c.noticeId == notice.noticeId,
            ))
          (at: notice.at, notice: RoutineWrittenNotice(routine, notice)),
  ], (a, b) => milliseconds(a.at).compareTo(milliseconds(b.at)));
  // Its only way out is the page that says why: with no such page it would stand there for ever,
  // before the folders.
  final how = canUpdate(state) ? ownEnd(state) : null;
  final own = byDevice.remove(state.clientId);
  return [
    for (final alarm in alarms) alarm.notice,
    if (how != null) UpdateEndedNotice(how),
    for (final held in byDevice.values) FolderNotices(held, own: false),
    if (own != null) FolderNotices(own, own: true),
  ];
}

/// The notice of an update that this device shows, unless the owner just dismissed it here.
UpdateBegunNotice? _updateBegun(ClientState state) {
  final notice = shownUpdateNotice(state.update, state.clientId);
  if (notice == null ||
      state.pending.values.any(
        (c) => c is DismissUpdateNotice && c.noticeId == notice.noticeId,
      )) {
    return null;
  }
  return UpdateBegunNotice(
    notice,
    behind: updateNoticesBehind(state.update, state.clientId),
  );
}

/// The first notice of each of these bots that this device did not leave, as far as it was read.
List<HeldNotice> ofAnother(List<HeldNotice> held, ClientId? me) => [
  for (final each in held)
    if ([each.notice, ...?each.behind].find((n) => n.clientId != me)
        case final notice?)
      HeldNotice(
        bot: each.bot,
        removed: each.removed,
        notice: notice,
        behind: each.behind,
      ),
];
