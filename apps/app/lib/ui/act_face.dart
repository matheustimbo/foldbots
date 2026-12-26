import 'dart:math';

import 'package:flutter/widgets.dart';

import 'still.dart';

/// The ground of a button that takes the width of its card, for an act that asks before it is done.
class ActFace extends StatelessWidget {
  const ActFace({required this.height, required this.child, this.color, this.ring, this.ringWidth = 2, super.key});

  static const radius = BorderRadius.all(Radius.circular(12));

  /// At least.
  final double height;
  final Color? color;

  /// A line around it, in this colour.
  final Color? ring;

  final double ringWidth;
  final Widget child;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      color: color,
      borderRadius: radius,
      border: ring == null ? null : Border.all(color: ring!, width: ringWidth),
    ),
    child: ConstrainedBox(
      constraints: BoxConstraints(minHeight: height),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 4),
        child: Center(widthFactor: 1, heightFactor: 1, child: child),
      ),
    ),
  );
}

/// What is left between what came on screen and the foot and the top of the list.
const _room = 12.0;
const _roomOver = 8.0;

/// Scrolls the list until the whole of what is in [context] is in view, or its start when it is taller. At once, so that
/// nothing moves under a finger.
void reveal(BuildContext context) {
  final list = Scrollable.maybeOf(context);
  final (around, view) = (placeOf(context), placeOf(list?.context));
  if (list == null || around == null || view == null) return;
  final by = around.bottom > view.bottom
      ? min(around.bottom - view.bottom + _room, around.top - view.top - _roomOver)
      : around.top < view.top
      ? around.top - view.top - _roomOver
      : 0.0;
  if (by == 0) return;
  final at = list.position;
  at.jumpTo((at.pixels + by).clamp(at.minScrollExtent, at.maxScrollExtent));
}
