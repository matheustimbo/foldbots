import 'package:flutter/widgets.dart';
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import '../theme/theme.dart';

/// A bot's colour, on its face, its name and its requests. One this build does not know is `sand`.
BotPaint paintOf(Look look) => switch (look.color) {
  final BotColorKnown known => BotPaint.values.byName(known.name),
  _ => BotPaint.sand,
};

/// A bot's face. It always sits beside the bot's visible name, so a screen reader skips it.
///
/// The seam of `packages/foldies_flutter`: this file is the only one that changes when it is in. Until
/// then a still paper face in the bot's colour stands there.
class Avatar extends StatelessWidget {
  const Avatar(this.bot, {required this.size, this.still = false, super.key});
  final Bot bot;
  final double size;

  /// Painted once, with no motion and no reactions: a face among many, as in a channel.
  final bool still;

  @override
  Widget build(BuildContext context) => RepaintBoundary(
    child: CustomPaint(
      size: Size.square(size),
      painter: _StillFace(botColors[paintOf(bot.look).index], closed: bot.activity == BotActivityKnown.paused),
    ),
  );
}

class _StillFace extends CustomPainter {
  const _StillFace(this.color, {required this.closed});
  final Color color;
  final bool closed;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / 32);
    canvas.drawRRect(
      RRect.fromLTRBAndCorners(
        3,
        3,
        29,
        29,
        topLeft: const Radius.circular(9),
        topRight: const Radius.circular(9),
        bottomLeft: const Radius.circular(9),
        bottomRight: const Radius.circular(3),
      ),
      Paint()..color = color,
    );
    final ink = Paint()..color = SignColors.ink;
    final height = closed ? 1.2 : 5.2;
    for (final x in const [11.0, 20.0]) {
      canvas.drawOval(Rect.fromCenter(center: Offset(x, 15), width: 3.6, height: height), ink);
    }
  }

  @override
  bool shouldRepaint(_StillFace old) => old.color != color || old.closed != closed;
}
