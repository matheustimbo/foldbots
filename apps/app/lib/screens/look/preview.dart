import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';

/// The list in [theme], whatever theme the page is in.
class ThemePreview extends StatelessWidget {
  const ThemePreview(this.theme, {required this.line, super.key});
  final FoldTheme theme;

  /// The colour of the line around it.
  final Color line;

  @override
  Widget build(BuildContext context) => AspectRatio(
    aspectRatio: _ThemePainter.width / _ThemePainter.height,
    child: CustomPaint(painter: _ThemePainter(theme, line)),
  );
}

/// Each row of the little list: where it is, whose colour it has and how long its name is.
const _rows = [
  (32.0, BotPaint.sky, 28.0),
  (52.0, BotPaint.peach, 22.0),
  (72.0, BotPaint.iris, 32.0),
  (92.0, BotPaint.leaf, 24.0),
];
const _places = [BotPaint.peach, BotPaint.sun, BotPaint.iris, BotPaint.mint];

class _ThemePainter extends CustomPainter {
  const _ThemePainter(this.theme, this.line);
  static const width = 100.0;
  static const height = 132.0;
  final FoldTheme theme;
  final Color line;

  @override
  void paint(Canvas canvas, Size size) {
    final color = theme.color;
    final edge = RRect.fromRectAndRadius(Offset.zero & size, const Radius.circular(9));
    canvas
      ..drawRRect(edge.inflate(1), Paint()..color = line)
      ..save()
      ..clipRRect(edge)
      ..scale(size.width / width);
    void box(double x, double y, double w, double h, Color of, [double radius = 0]) =>
        canvas.drawRRect(RRect.fromLTRBR(x, y, x + w, y + h, Radius.circular(radius)), Paint()..color = of);
    box(0, 0, width, height, color.listBackground);
    box(0, 0, width, 17, color.top);
    box(7, 6, 26, 6, color.topText, 3);
    box(5, 24, 90, 84, color.sheet, 6);
    const round = Radius.circular(2);
    for (final (y, bot, name) in _rows) {
      canvas.drawPath(
        Path()
          ..moveTo(9, y - 2)
          ..relativeLineTo(9, 0)
          ..relativeArcToPoint(const Offset(2, 2), radius: round)
          ..relativeLineTo(0, 7)
          ..relativeLineTo(-4, 4)
          ..relativeLineTo(-7, 0)
          ..relativeArcToPoint(const Offset(-2, -2), radius: round)
          ..relativeLineTo(0, -9)
          ..relativeArcToPoint(const Offset(2, -2), radius: round)
          ..close(),
        Paint()..color = botColors[bot.index],
      );
      box(21, y, name, 4, color.text, 2);
      box(21, y + 7, name + 14, 3, color.faint, 1.5);
    }
    box(0, 115, width, 17, color.menuBottom);
    for (final (i, bot) in _places.indexed) {
      canvas.drawCircle(Offset(14 + 18.0 * i, 123.5), 3.2, Paint()..color = botColors[bot.index]);
    }
    box(80, 118.5, 14, 10, color.newBackground, 3);
    canvas.restore();
  }

  @override
  bool shouldRepaint(_ThemePainter old) => old.theme != theme || old.line != line;
}
