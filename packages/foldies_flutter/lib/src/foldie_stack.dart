import 'dart:math' as math;

import 'package:flutter/widgets.dart';

import 'engine/look.dart';
import 'engine/names.dart';
import 'foldie.dart';
import 'generated/keys.g.dart';
import 'strings_pt_br.dart';

typedef StackBot = ({String id, String name, FoldieLook look, FoldieState state});

/// The channel activity strip: up to [max] faces of [face] px that overlap, then +N in the text
/// colour and font around it. It reads as one group naming each shown bot and its state.
class FoldieStack extends StatelessWidget {
  const FoldieStack({
    super.key,
    required this.bots,
    required this.background,
    this.reducedMotion,
    this.strings = ptBR,
  });

  static const double face = 24;
  static const double advance = 17;
  static const max = 7;
  static const double gap = 6;
  static const double height = 32;
  static const nameLimit = 24;

  /// In display order: whoever waits for an answer first, oldest question at the left.
  final List<StackBot> bots;

  /// The surface behind the stack, drawn as the separation outline between faces.
  final Color background;
  final bool? reducedMotion;
  final FoldieStrings strings;

  @override
  Widget build(BuildContext context) {
    final shown = bots.sublist(0, math.min(max, bots.length));
    final extra = bots.length - shown.length;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: strings.stack([
        for (final bot in shown)
          (
            name: boundedName(bot.name, strings.unnamed, limit: nameLimit),
            state: strings.states[bot.state.index].name,
          ),
      ]),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: height),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: gap,
          children: [
            SizedBox(
              width: shown.isEmpty ? 0 : face + (shown.length - 1) * advance,
              height: face,
              child: Stack(
                clipBehavior: Clip.none,
                children: [
                  for (final (i, bot) in shown.indexed)
                    Positioned(
                      key: ValueKey(bot.id),
                      left: i * advance,
                      child: Foldie(
                        look: bot.look,
                        state: bot.state,
                        name: bot.name,
                        size: face,
                        decorative: true,
                        attention: FoldieAttention.none,
                        gestures: FoldieGestures.none,
                        outline: i == 0 ? null : background,
                        reducedMotion: reducedMotion,
                      ),
                    ),
                ],
              ),
            ),
            if (extra > 0)
              Semantics(
                container: true,
                label: strings.moreLabel(extra),
                excludeSemantics: true,
                child: Text(
                  strings.more(extra),
                  softWrap: false,
                  style: const TextStyle(
                    fontSize: 13,
                    height: 17 / 13,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
