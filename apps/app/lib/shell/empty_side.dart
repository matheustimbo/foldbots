import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../routes/route.dart';
import '../routes/router.dart';
import '../screens/home/row_words.dart';
import '../screens/table.dart';
import '../store/channels.dart';
import '../store/groups.dart';
import '../store/select.dart';
import '../text/names.dart';
import '../theme/theme.dart';
import '../ui/avatar.dart';
import '../ui/folded.dart';
import '../ui/press.dart';
import '../ui/said.dart';
import '../words/sentences.dart';
import '../words/words.dart';
import 'layout.dart';

/// With nobody waiting, this many bots stand there.
const _free = 3;

/// Beside the list, with no conversation open: who needs the owner stands there, and opens theirs. Before there is a bot,
/// what leads to the first one does.
class EmptySide extends StatelessWidget {
  const EmptySide({super.key});

  @override
  Widget build(BuildContext context) => Select(
    hasNoBotYet,
    builder: (context, none, _) => none ? SideGround(child: noBotYet(beside: true)) : const _WhoStands(),
  );
}

class _WhoStands extends StatelessWidget {
  const _WhoStands();

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    explicitChildNodes: true,
    label: t.empty.label,
    child: SideGround(
      child: Select(
        _standing,
        same: _same,
        builder: (context, side, _) {
          final color = context.fold.color;
          final hint = TextStyles.place.copyWith(color: color.hint, height: 1.4);
          final n = side.waits ? side.rows.length : 0;
          String names(Iterable<Bot> bots) => namesOf([for (final bot in bots) isolate(calledBy(bot))]);
          Widget say(String text, TextStyle style) => Text(text, style: style, textAlign: TextAlign.center);
          return Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Semantics(
                header: true,
                child: say(
                  n == 0 ? t.home.noneWaiting : t.empty.waiting(names(side.rows.map((row) => row.bot)), n),
                  TextStyles.role.copyWith(fontSize: 30, height: 1.2, color: color.text),
                ),
              ),
              const SizedBox(height: 8),
              say(n == 0 ? t.empty.choose : t.empty.chooseWaiting(n), hint),
              if (side.working.isNotEmpty) say(t.empty.working(names(side.working), side.working.length), hint),
              if (side.rows.isNotEmpty) ...[const SizedBox(height: 32), _Cards(side.rows)],
            ],
          );
        },
      ),
    ),
  );
}

/// The ground of the side with nothing open, and its text in the middle.
class SideGround extends StatelessWidget {
  const SideGround({required this.child, super.key});
  final Widget child;

  @override
  Widget build(BuildContext context) => ColoredBox(
    color: context.fold.color.emptySide,
    child: Center(
      child: SingleChildScrollView(padding: const EdgeInsets.symmetric(horizontal: 24, vertical: 24), child: child),
    ),
  );
}

/// A bot that stands there, the conversation that it opens, and what it asks, does or said last.
typedef _Row = ({Bot bot, ChannelId talk, String says});
typedef _Side = ({List<_Row> rows, bool waits, List<Bot> working});

_Side _standing(ClientState state) {
  final groups = groupsOf(state);
  final waits = groups.waiting.isNotEmpty;
  // A bot that asks in two channels stands once, for the first.
  final once = <BotId, _Row>{};
  for (final (:channelId, :botId) in waits ? groups.waiting : groups.working.followedBy(groups.talks)) {
    // One that was removed waits for nobody, and does not stand here.
    final bot = botId == null ? null : botById(state, botId);
    if (bot != null) {
      once.putIfAbsent(bot.botId, () => (bot: bot, talk: channelId, says: _says(state, bot, channelId)));
    }
    if (!waits && once.length == _free) break;
  }
  return (
    rows: once.values.toList(),
    waits: waits,
    working: [for (final row in groups.working) ?botById(state, row.botId!)],
  );
}

String _says(ClientState state, Bot bot, ChannelId talk) {
  for (final request in state.requests) {
    if (request.channelId == talk && request.botId == bot.botId) return inFull(request.summary.value);
  }
  if (isWithoutFolder(bot)) return t.noFolder.hint;
  final last = talkIn(state, talk)?.lastMessage;
  return lastWords(last, owner: state.owner, writer: null, none: activityText(bot.activity));
}

bool _same(_Side a, _Side b) => a.waits == b.waits && listEquals(a.rows, b.rows) && listEquals(a.working, b.working);

/// The bots, each on a sheet: side by side where there is room for that, and else one under the other.
class _Cards extends StatelessWidget {
  const _Cards(this.rows);
  final List<_Row> rows;

  static const double _gap = 16;
  static const double _least = 168;
  static const double _most = 240;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, room) {
      final across = min(rows.length, _free);
      final each = min(_most, (room.maxWidth - _gap * (across - 1)) / across);
      final scale = MediaQuery.textScalerOf(context).scale(16) / 16;
      if (each < _least * min(scale, 1.4)) {
        return ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 460),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: 10,
            children: [for (final row in rows) _Card(row, tall: false, key: ValueKey(row.bot.botId))],
          ),
        );
      }
      return Column(
        mainAxisSize: MainAxisSize.min,
        spacing: _gap,
        children: [
          for (var i = 0; i < rows.length; i += across)
            IntrinsicHeight(
              child: Row(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: _gap,
                children: [
                  for (final row in rows.skip(i).take(across))
                    SizedBox(
                      width: each,
                      child: _Card(row, tall: true, key: ValueKey(row.bot.botId)),
                    ),
                ],
              ),
            ),
        ],
      );
    },
  );
}

class _Card extends StatelessWidget {
  const _Card(this.row, {required this.tall, super.key});
  final _Row row;

  /// The face is over the words, and not beside them.
  final bool tall;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final align = tall ? TextAlign.center : TextAlign.start;
    final words = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: tall ? CrossAxisAlignment.center : CrossAxisAlignment.start,
      children: [
        Said(calledBy(row.bot), lines: 1, style: TextStyles.emptySide.copyWith(color: color.text)),
        const SizedBox(height: 3),
        Said(
          row.says,
          lines: 2,
          align: align,
          style: TextStyles.hint.copyWith(color: color.hint),
        ),
      ],
    );
    return Press(
      label: t.empty.open(spokenName(row.bot)),
      hint: row.says,
      onPress: () => RouterScope.of(context).go(TalkRoute(row.talk), beside: context.shellWidth.beside),
      radius: const BorderRadius.all(Radius.circular(Sizes.letterRadius)),
      focusOutside: true,
      child: Folded(
        color: context.talk.balloon,
        flap: color.wash,
        child: Padding(
          padding: tall ? const EdgeInsets.fromLTRB(16, 24, 16, 20) : const EdgeInsets.fromLTRB(14, 12, 28, 12),
          child: tall
              ? Column(children: [Avatar(row.bot, size: 104), const SizedBox(height: 14), words])
              : Row(
                  spacing: 14,
                  children: [
                    Avatar(row.bot, size: 56),
                    Expanded(child: words),
                  ],
                ),
        ),
      ),
    );
  }
}
