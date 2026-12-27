import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/groups.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/carry.dart';
import '../../ui/moved.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';
import 'home_list.dart';

/// The bots that the owner pinned, over the list: three to a line. Each leads to the conversation that its row does.
class Favorites extends StatelessWidget {
  const Favorites(this.list, {super.key});
  final HomeListState list;

  static const _inLine = 3;

  @override
  Widget build(BuildContext context) => Select<List<(Bot, ChannelId)>>(
    favoritesOf,
    same: listEquals,
    builder: (context, favorites, _) => favorites.isEmpty
        ? const SizedBox.shrink()
        : Padding(
            padding: const EdgeInsets.fromLTRB(17, 0, 17, 22),
            child: LayoutBuilder(
              builder: (context, room) => Wrap(
                alignment: WrapAlignment.spaceAround,
                runSpacing: 10,
                children: [
                  for (final (i, (bot, channelId)) in favorites.indexed)
                    SizedBox(
                      width: room.maxWidth / min(_inLine, favorites.length),
                      child: _Favorite(list, bot, channelId, at: i, key: ValueKey(channelId)),
                    ),
                ],
              ),
            ),
          ),
  );
}

class _Favorite extends StatelessWidget {
  const _Favorite(this.list, this.bot, this.channelId, {required this.at, super.key});
  final HomeListState list;
  final Bot bot;
  final ChannelId channelId;
  final int at;

  @override
  Widget build(BuildContext context) => Moved(
    listens: list.moves,
    away: list.moves.ofHead,
    veil: context.fold.color.listBackground,
    child: Center(
      child: Builder(
        builder: (context) => Press(
          label: spokenName(bot),
          radius: const BorderRadius.all(Radius.circular(Sizes.rowRadius)),
          onPress: () => list.open(channelId, from: context, place: FacePlace.favorite),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 6),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              spacing: 4,
              children: [
                CarryPoint(
                  id: bot.botId.value,
                  place: FacePlace.favorite,
                  child: _Breathes(
                    after: Duration(milliseconds: 6400 - at * 1630 % 6400),
                    child: Avatar(bot, size: Sizes.favorite),
                  ),
                ),
                Said(calledBy(bot), lines: 2, style: TextStyles.group.copyWith(color: context.fold.color.text)),
              ],
            ),
          ),
        ),
      ),
    ),
  );
}

/// Every eight seconds it rises a little and tilts, and is still for the rest: then nothing asks for a frame.
class _Breathes extends StatefulWidget {
  const _Breathes({required this.after, required this.child});

  /// The first time, so that not all do it at once.
  final Duration after;
  final Widget child;

  @override
  State<_Breathes> createState() => _BreathesState();
}

class _BreathesState extends State<_Breathes> with SingleTickerProviderStateMixin {
  static const _still = Duration(milliseconds: 6400);
  late final _way = AnimationController(vsync: this, duration: const Duration(milliseconds: 1600));
  Timer? _next;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Out of sight, or with less motion, it does not.
    final breathes = TickerMode.valuesOf(context).enabled && !Motion.isReduced(context);
    if (!breathes) {
      _next?.cancel();
      _next = null;
      _way.value = 0;
    } else if (_next == null) {
      _wait(widget.after);
    }
  }

  void _wait(Duration time) => _next = Timer(time, () {
    unawaited(
      _way.forward(from: 0).then((_) {
        if (mounted && _next != null) _wait(_still);
      }),
    );
  });

  @override
  void dispose() {
    _next?.cancel();
    _way.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Moved(
    listens: _way,
    away: (_) {
      final at = Curves.easeInOut.transform(along(_way.value, const [(0, 0), (0.4, 1), (1, 0)]));
      return (by: Offset(0, -2 * at), scale: 1, turn: -3 * at * pi / 180, veil: 0);
    },
    child: widget.child,
  );
}
