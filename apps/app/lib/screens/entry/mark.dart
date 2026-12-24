import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/svg_path.dart';

/// STAND-IN for a public mark in `shell/places.dart`, whose painter is private. The mark of the app, which is the place of
/// the bots: `Mark` of `Places.tsx`.
class Mark extends StatelessWidget {
  const Mark({required this.size, super.key});
  final double size;

  @override
  Widget build(BuildContext context) => CustomPaint(size: Size.square(size), painter: const _MarkPainter());
}

class _MarkPainter extends CustomPainter {
  const _MarkPainter();

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / 32);
    final paper = botColors[BotPaint.peach.index];
    void fill(String d, Color color) => canvas.drawPath(svgPath(d), Paint()..color = color);
    fill('M7 3H25Q29 3 29 7V20L20 29H7Q3 29 3 25V7Q3 3 7 3Z', paper);
    fill('M29 20H23Q20 20 20 23V29Z', Color.lerp(const Color(0xFFFFFFFF), paper, 0.45)!);
    fill(
      'M8.7 13.5a2.3 3.3 0 1 0 4.6 0a2.3 3.3 0 1 0-4.6 0zM17.7 13.5a2.3 3.3 0 1 0 4.6 0a2.3 3.3 0 1 0-4.6 0z',
      SignColors.ink,
    );
    canvas.drawPath(
      svgPath('M12.5 20Q15 22.4 17.5 20'),
      Paint()
        ..color = SignColors.ink
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2
        ..strokeCap = StrokeCap.round,
    );
  }

  @override
  bool shouldRepaint(_MarkPainter old) => false;
}
