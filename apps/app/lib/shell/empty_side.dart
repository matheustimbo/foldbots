import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../routes/route.dart';
import '../routes/router.dart';
import '../screens/table.dart';
import '../store/channels.dart';
import '../store/groups.dart';
import '../store/select.dart';
import '../text/names.dart';
import '../theme/theme.dart';
import '../ui/avatar.dart';
import '../ui/press.dart';
import '../ui/said.dart';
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
          final hint = TextStyles.hint.copyWith(color: color.hint);
          final n = side.waits ? side.rows.length : 0;
          String names(Iterable<Bot> bots) => namesOf([for (final bot in bots) isolate(calledBy(bot))]);
          Widget say(String text, TextStyle style) => Text(text, style: style, textAlign: TextAlign.center);
          return Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              if (side.rows.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(bottom: 18),
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxWidth: 470),
                    child: Wrap(
                      spacing: 8,
                      runSpacing: 8,
                      alignment: WrapAlignment.center,
                      children: [for (final (bot, talk) in side.rows) _Standing(bot, talk, key: ValueKey(bot.botId))],
                    ),
                  ),
                ),
              Semantics(
                header: true,
                child: say(
                  n == 0 ? t.home.noneWaiting : t.empty.waiting(names(side.rows.map((row) => row.$1)), n),
                  TextStyles.emptySide.copyWith(color: color.text),
                ),
              ),
              const SizedBox(height: 4),
              say(n == 0 ? t.empty.choose : t.empty.chooseWaiting(n), hint),
              if (side.working.isNotEmpty) say(t.empty.working(names(side.working), side.working.length), hint),
              const _Keys(),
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
      child: SingleChildScrollView(padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24), child: child),
    ),
  );
}

typedef _Side = ({List<(Bot, ChannelId)> rows, bool waits, List<Bot> working});

_Side _standing(ClientState state) {
  final groups = groupsOf(state);
  final waits = groups.waiting.isNotEmpty;
  // A bot that asks in two channels stands once, for the first.
  final once = <BotId, (Bot, ChannelId)>{};
  for (final (:channelId, :botId) in waits ? groups.waiting : groups.talks) {
    // One that was removed waits for nobody, and does not stand here.
    final bot = botId == null ? null : botById(state, botId);
    if (bot != null) once.putIfAbsent(bot.botId, () => (bot, channelId));
    if (!waits && once.length == _free) break;
  }
  return (
    rows: once.values.toList(),
    waits: waits,
    working: [for (final row in groups.working) ?botById(state, row.botId!)],
  );
}

bool _same(_Side a, _Side b) => a.waits == b.waits && listEquals(a.rows, b.rows) && listEquals(a.working, b.working);

class _Standing extends StatefulWidget {
  const _Standing(this.bot, this.talk, {super.key});
  final Bot bot;
  final ChannelId talk;

  @override
  State<_Standing> createState() => _StandingState();
}

class _StandingState extends State<_Standing> {
  bool _named = false;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return Stack(
      clipBehavior: Clip.none,
      alignment: Alignment.topCenter,
      children: [
        MouseRegion(
          onEnter: (_) => setState(() => _named = true),
          onExit: (_) => setState(() => _named = false),
          child: Press(
            label: t.empty.open(spokenName(widget.bot)),
            onPress: () => RouterScope.of(context).go(TalkRoute(widget.talk), beside: context.shellWidth.beside),
            radius: const BorderRadius.all(Radius.circular(16)),
            child: Padding(
              padding: const EdgeInsets.all(2),
              child: Avatar(widget.bot, size: context.shellWidth.placesAside ? Sizes.standingWide : Sizes.standing),
            ),
          ),
        ),
        if (_named)
          Positioned(
            bottom: (context.shellWidth.placesAside ? Sizes.standingWide : Sizes.standing) + 4,
            child: IgnorePointer(
              child: ExcludeSemantics(
                child: Container(
                  constraints: const BoxConstraints(maxWidth: 192),
                  padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 3),
                  decoration: BoxDecoration(
                    color: color.text,
                    borderRadius: const BorderRadius.all(Radius.circular(8)),
                  ),
                  child: Said(
                    calledBy(widget.bot),
                    lines: 1,
                    style: TextStyles.situation.copyWith(color: color.emptySide),
                  ),
                ),
              ),
            ),
          ),
      ],
    );
  }
}

/// How the keyboard walks the list: said where there is a mouse, and so a keyboard.
class _Keys extends StatelessWidget {
  const _Keys();

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: RendererBinding.instance.mouseTracker,
    builder: (context, _) => !RendererBinding.instance.mouseTracker.mouseIsConnected
        ? const SizedBox.shrink()
        : Padding(
            padding: const EdgeInsets.only(top: 14),
            child: Text(
              t.empty.keys,
              textAlign: TextAlign.center,
              style: TextStyles.aside.copyWith(color: context.fold.color.faint),
            ),
          ),
  );
}
