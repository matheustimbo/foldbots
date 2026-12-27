import 'dart:math';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../theme/theme.dart';
import '../../ui/avatar.dart';

/// The colour of a bot, for a mark that says nothing the words beside it do not.
Color inkOf(BuildContext context, Bot? bot) =>
    bot == null ? context.fold.color.hint : context.fold.talk(paintOf(bot.look)).send;

/// How much of a task is done. It says nothing by itself: the words are beside it.
class TaskRing extends StatelessWidget {
  const TaskRing({required this.done, required this.of, required this.color, this.size = 27, super.key});
  final int done;
  final int of;
  final Color color;
  final double size;

  static const _fills = Duration(milliseconds: 500);

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder(
    tween: Tween<double>(end: of == 0 ? 0 : done / of),
    duration: Motion.of(context, _fills),
    curve: Motion.reveal,
    builder: (context, part, _) =>
        CustomPaint(size: Size.square(size), painter: _RingPainter(part, color, context.fold.color.ringTrack)),
  );
}

class _RingPainter extends CustomPainter {
  const _RingPainter(this.part, this.color, this.track);
  final double part;
  final Color color;
  final Color track;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / 27);
    final line = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 3
      ..strokeCap = StrokeCap.round;
    final circle = Rect.fromCircle(center: const Offset(13.5, 13.5), radius: 10.5);
    canvas.drawOval(circle, line..color = track);
    if (part > 0) canvas.drawArc(circle, -pi / 2, 2 * pi * part, false, line..color = color);
  }

  @override
  bool shouldRepaint(_RingPainter old) => old.part != part || old.color != color || old.track != track;
}
