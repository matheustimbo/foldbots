import 'dart:math';

import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import 'icon.dart';
import 'menu.dart';
import 'moved.dart';
import 'press.dart';
import 'rows.dart';

/// One of the things a menu offers. Give them to a [SheetRows.bare].
class MenuRow extends StatelessWidget {
  const MenuRow({
    required this.icon,
    required this.name,
    required this.onPress,
    this.says,
    this.off = false,
    super.key,
  });
  final Pic icon;
  final String name;
  final String? says;

  /// Not in this version. A press says so.
  final bool off;
  final VoidCallback onPress;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final way = MenuLayer.of(context).way;
    final delay = 25 + 18 * min(7, RowPlace.maybeOf(context)?.index ?? 0);
    return Moved(
      listens: way,
      away: (_) {
        final time = way.value * MenuLayerState.comes.inMilliseconds - delay;
        final at = Motion.reveal.transform((time / 180).clamp(0, 1));
        return (by: Offset(0, 6 * (1 - at)), scale: 1, turn: 0, veil: 0);
      },
      child: Press(
        onPress: onPress,
        dim: off,
        radius: const BorderRadius.all(Radius.circular(14)),
        hoverColor: color.wash,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 51),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 6),
            child: Row(
              spacing: 13,
              children: [
                PicIcon(icon, size: 21, stroke: 1.75, color: off ? color.hint : color.text),
                Expanded(
                  child: RowWords(name: name, says: says == null ? null : Text(says!), quiet: off),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
