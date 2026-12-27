import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../routes/route.dart';
import '../routes/router.dart';
import '../store/memory.dart';
import '../store/select.dart';
import '../text/names.dart';
import '../theme/theme.dart';
import '../ui/aloud.dart';
import '../ui/avatar.dart';
import '../ui/card.dart';
import '../ui/press.dart';
import '../ui/strip.dart';
import '../words/routines_pt_br.dart';
import '../words/time.dart';
import '../words/words.dart';
import 'layout.dart';

/// Who put a bot in a folder, and when: "Às 14:20, por Telefone azul".
String leftBy(FolderNotice notice, DateTime now) => t.newcomer.by(cameInAt(notice.at, now), _named(notice.deviceName));

String _named(String deviceName) => isolate(switch (displayName(deviceName)) {
  '' => t.devices.unnamed,
  final name => name,
});

String _folder(FolderNotice notice) => isolate(displayName(notice.folderName.value));

/// The first of what waits to be told, what the strip needs beside it, and how many there are. [runs] and [offered]:
/// when the version that runs and the newer one were made, for an update that ended.
/// [bot]: the name of the one a routine is for.
typedef _Told = ({
  Notice notice,
  KnownAuthor? author,
  bool canDeny,
  int count,
  Timestamp? runs,
  Timestamp? offered,
  String? bot,
});

_Told? _first(ClientState state) {
  final queue = noticeQueue(state);
  if (queue.isEmpty) return null;
  final notice = queue.first;
  final update = notice is UpdateEndedNotice ? state.update.now : null;
  return (
    notice: notice,
    author: switch (notice) {
      DeviceNotice(:final device) => switch (authorOf(device, state.devices ?? const [], state.removed)) {
        final KnownAuthor known => known,
        _ => null,
      },
      UpdateBegunNotice() || UpdateEndedNotice() || FolderNotices() || RoutineWrittenNotice() => null,
    },
    canDeny: switch (notice) {
      DeviceNotice() || UpdateBegunNotice() => true,
      // Its page is where it is removed.
      UpdateEndedNotice() || RoutineWrittenNotice() => false,
      FolderNotices(:final held) => ofAnother(held, state.clientId).isNotEmpty,
    },
    // One of an update that the service holds behind the one shown comes as that one goes.
    count: queue.fold(0, (sum, each) => sum + (each is UpdateBegunNotice ? 1 + each.behind : 1)),
    runs: update?.running.madeAt,
    offered: update?.offer?.madeAt,
    bot: notice is RoutineWrittenNotice ? botById(state, notice.routine.plan.botId)?.name : null,
  );
}

bool _sameTold(_Told? a, _Told? b) => a == null || b == null
    ? a == b
    : a.count == b.count &&
          a.canDeny == b.canDeny &&
          a.runs == b.runs &&
          a.offered == b.offered &&
          a.bot == b.bot &&
          identical(a.author?.device, b.author?.device) &&
          switch ((a.notice, b.notice)) {
            (DeviceNotice(device: final a), DeviceNotice(device: final b)) => identical(a, b),
            (UpdateBegunNotice(notice: final a), UpdateBegunNotice(notice: final b)) => a.noticeId == b.noticeId,
            (UpdateEndedNotice(how: final a), UpdateEndedNotice(how: final b)) => a == b,
            (final RoutineWrittenNotice a, final RoutineWrittenNotice b) =>
              identical(a.notice, b.notice) && identical(a.routine.plan, b.routine.plan),
            (final FolderNotices a, final FolderNotices b) => a.own == b.own && sameHeld(a.held, b.held),
            _ => false,
          };

/// The same bots with the same notices: the client makes these anew at each event.
bool sameHeld(List<HeldNotice> a, List<HeldNotice> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    final (one, other) = (a[i], b[i]);
    if (!identical(one.notice, other.notice) ||
        one.removed != other.removed ||
        one.bot.name != other.bot.name ||
        one.bot.look != other.bot.look ||
        !listEquals(one.behind, other.behind)) {
      return false;
    }
  }
  return true;
}

typedef _Words = ({String label, String about, String says, String under});

_Words _wordsOf(_Told told, DateTime now) {
  final count = told.count == 1 ? '' : '${t.newcomer.oneOf(told.count)} ';
  switch (told.notice) {
    case DeviceNotice(:final device):
      final when = cameInAt(device.addedAt, now);
      final author = told.author;
      return (
        label: t.newcomer.label,
        about: device.clientId.value,
        says: t.newcomer.says(isolate(device.name)),
        under: '$count${author == null ? when : t.newcomer.by(when, isolate(author.device.name))}',
      );
    case UpdateBegunNotice(:final notice):
      return (
        label: t.update.notice.label,
        about: notice.noticeId.value,
        says: t.update.notice.began(_named(notice.deviceName)),
        under: '$count${noticedAt(notice.at, now)}',
      );
    case UpdateEndedNotice(:final how):
      final words = t.update.notice;
      final (:says, :hint) = switch (how) {
        BadEnd.failed => (says: words.failed.says, hint: words.failed.hint),
        BadEnd.wentBack => (
          says: words.wentBack.says,
          hint: words.wentBack.hint(switch (told.runs) {
            null => '',
            final runs => versionDate(runs, now, told.offered),
          }),
        ),
      };
      return (label: words.label, about: how.name, says: says, under: '$count$hint');
    case RoutineWrittenNotice(:final routine, :final notice):
      const words = routineWords;
      final name = isolate(displayName(routine.plan.name));
      final isNew = notice.what == RoutineWritingKnown.created;
      final when = scheduleSays(routine.plan.schedule);
      return (
        label: words.one,
        about: notice.noticeId.value,
        says: isNew ? words.noticeNew(name) : words.noticeChanged(name),
        under:
            '$count${words.noticeUnder(
              _named(notice.deviceName), //
              onDayAt(notice.at, now),
              isNew: isNew,
              runs: told.bot == null || when == null ? null : words.noticeRuns(isolate(told.bot!), when),
            )}',
      );
    case FolderNotices(:final held, :final own):
      final words = t.folderNotice;
      final first = held.first;
      final alone = held.length == 1;
      final names = alone ? '' : '${t.newBot.list([for (final each in held) isolate(each.bot.name)])}. ';
      final after = own ? '. ${words.onAnother}' : (alone && first.removed ? '. ${words.gone}' : '');
      final bot = isolate(first.bot.name);
      return (
        label: words.label,
        about: [for (final each in held) each.notice.noticeId.value].join(' '),
        says: !alone
            ? words.several(held.length)
            : (first.removed ? words.worked : words.works)(bot, _folder(first.notice)),
        under: '$count$names${leftBy(first.notice, now)}$after',
      );
  }
}

/// What another device did, until the owner says that they know it: a device that came in, one that began an update, or
/// bots put in folders of theirs. And how the owner's own update ended, which leaves once they read why. One at a time,
/// over the list, and over the conversation when that has the whole screen: `Notices.tsx`.
class NoticesStrip extends StatelessWidget {
  const NoticesStrip({required this.onLast, super.key});

  /// The strip goes away with its last notice, and the focus that was in it needs a place.
  final VoidCallback onLast;

  @override
  Widget build(BuildContext context) => Select(
    _first,
    same: _sameTold,
    builder: (context, told, _) => told == null
        ? const SizedBox.shrink()
        : Now((context, now) {
            final words = _wordsOf(told, now);
            final notice = told.notice;
            void mine() {
              if (told.count == 1) onLast();
              final client = ClientScope.of(context).client;
              switch (notice) {
                case DeviceNotice(:final device):
                  client.noticeDevice(device.clientId);
                case UpdateBegunNotice(:final notice):
                  client.dismissUpdateNotice(notice.noticeId);
                case UpdateEndedNotice():
                  break;
                case FolderNotices(:final held):
                  client.noticeBots(held);
                case RoutineWrittenNotice(:final routine, :final notice):
                  client.dismissRoutineNotice(routine.routineId, notice.noticeId);
              }
            }

            void notMine() {
              final beside = context.shellWidth.beside;
              final router = RouterScope.of(context);
              final unknown = switch (notice) {
                DeviceNotice(:final device) => device.clientId,
                UpdateBegunNotice(:final notice) => notice.clientId,
                UpdateEndedNotice() || FolderNotices() || RoutineWrittenNotice() => null,
              };
              if (unknown != null) OpenDevice.of(context).value = unknown;
              router.go(unknown == null ? FixedRoute.notMine : FixedRoute.devices, beside: beside);
            }

            return Strip(
              label: words.label,
              about: words.about,
              says: words.says,
              under: words.under,
              long: notice is UpdateBegunNotice || notice is UpdateEndedNotice || notice is RoutineWrittenNotice,
              face: notice is FolderNotices ? Avatar(_asBot(notice.held.first), size: 36) : null,
              answers: [
                // The page of updates says why, and takes it away.
                if (notice is UpdateEndedNotice)
                  (
                    says: t.update.notice.why,
                    onPress: () => RouterScope.of(context).go(FixedRoute.update, beside: context.shellWidth.beside),
                  ),
                if (notice is RoutineWrittenNotice)
                  (
                    says: routineWords.see,
                    onPress: () =>
                        RouterScope.of(context)
                            .go(RoutineRoute(notice.routine.routineId), beside: context.shellWidth.beside),
                  ),
                if (switch (notice) {
                      DeviceNotice() => t.newcomer.mine,
                      UpdateBegunNotice() => t.update.notice.mine,
                      UpdateEndedNotice() => null,
                      RoutineWrittenNotice() => routineWords.dismiss,
                      FolderNotices(:final own) => own ? null : t.newcomer.mine,
                    }
                    case final says?)
                  (says: says, onPress: mine),
                if (told.canDeny) (says: t.newcomer.notMine, onPress: notMine),
              ],
              behind: notice is FolderNotices && notice.held.any((each) => each.notice.waiting > 0)
                  ? WaitingBehind(notice.held, key: ValueKey(words.about))
                  : null,
            );
          }),
  );
}

/// The bot of a notice as a face: of one that was removed the app holds no more than that.
Bot _asBot(HeldNotice held) => Bot(
  botId: held.bot.botId,
  name: held.bot.name,
  job: held.bot.job,
  role: '',
  look: held.bot.look,
  pinned: false,
  activity: held.removed ? BotActivityKnown.paused : BotActivityKnown.idle,
);

/// Has the notices that wait behind these read, for as long as it is on screen: `useBehind`.
class ReadsBehind extends StatefulWidget {
  const ReadsBehind(this.held, {required this.child, super.key});
  final List<HeldNotice> held;
  final Widget child;

  @override
  State<ReadsBehind> createState() => _ReadsBehindState();
}

class _ReadsBehindState extends State<ReadsBehind> {
  late final _client = ClientScope.of(context).client;
  final _releases = <BotId, Cancel>{};

  @override
  void initState() {
    super.initState();
    _show();
  }

  @override
  void didUpdateWidget(ReadsBehind old) {
    super.didUpdateWidget(old);
    _show();
  }

  void _show() {
    final now = {for (final each in widget.held) each.bot.botId};
    for (final gone in _releases.keys.toSet().difference(now)) {
      _releases.remove(gone)!();
    }
    for (final botId in now) {
      _releases[botId] ??= _client.showNotices(botId);
    }
  }

  @override
  void dispose() {
    for (final release in _releases.values) {
      release();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// Offers to show the notices that wait behind the ones shown. They are read as the owner asks. Nothing when none waits.
class WaitingBehind extends StatefulWidget {
  const WaitingBehind(this.held, {super.key});
  final List<HeldNotice> held;

  @override
  State<WaitingBehind> createState() => _WaitingBehindState();
}

class _WaitingBehindState extends State<WaitingBehind> {
  bool _open = false;

  @override
  Widget build(BuildContext context) {
    final more = [
      for (final each in widget.held)
        if (each.notice.waiting > 0) each,
    ];
    if (more.isEmpty) return const SizedBox.shrink();
    final color = context.fold.color;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Press(
          onPress: () => setState(() => _open = !_open),
          expanded: _open,
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: Sizes.touch),
            child: Align(
              alignment: AlignmentDirectional.centerStart,
              widthFactor: 1,
              heightFactor: 1,
              child: Text(
                t.folderNotice.waiting(more.fold(0, (sum, each) => sum + each.notice.waiting)),
                style: TextStyles.hintStrong.copyWith(decoration: TextDecoration.underline),
              ),
            ),
          ),
        ),
        if (_open)
          ReadsBehind(
            more,
            child: Padding(
              padding: const EdgeInsets.only(bottom: 6),
              child: Now(
                (context, now) => Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  spacing: 4,
                  children: [
                    for (final HeldNotice(:bot, :behind) in more)
                      for (final notice in behind ?? const <FolderNotice>[])
                        Text(
                          t.folderNotice.waits(isolate(bot.name), _folder(notice), leftBy(notice, now)),
                          style: TextStyles.strip.copyWith(color: color.hint),
                        ),
                    Select(
                      (state) => state.pending.values.any((command) => command is ReadFolderNotices),
                      builder: (context, isReading, _) => isReading
                          ? Semantics(label: t.folderNotice.reading, child: const Dots())
                          : const SizedBox.shrink(),
                    ),
                  ],
                ),
              ),
            ),
          ),
      ],
    );
  }
}

/// The first notice, read aloud as it comes. Not every screen reader reads what a region brings with it, so this is there
/// before, empty. [shown]: the strip is on screen.
class NoticesAloud extends StatefulWidget {
  const NoticesAloud({required this.shown, super.key});
  final bool shown;

  @override
  State<NoticesAloud> createState() => _NoticesAloudState();
}

class _NoticesAloudState extends State<NoticesAloud> {
  bool _there = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) setState(() => _there = true);
    });
  }

  @override
  Widget build(BuildContext context) => Select(
    _first,
    same: _sameTold,
    builder: (context, told, _) {
      if (told == null || !_there || !widget.shown) return const Aloud(null);
      final words = _wordsOf(told, deviceNow());
      return Aloud('${words.says}. ${words.under}');
    },
  );
}
