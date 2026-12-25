import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import 'facts.dart';

/// How far right each level goes, and where the line of the first one is.
const levelStep = 26.0;
const _line = 24.75;

/// The lines from each device to those it let in. A row draws them over its own ground, and what opens under it draws
/// what goes on down behind itself ([under]).
class TreeLines extends StatelessWidget {
  const TreeLines(this.place, {required this.child, this.under = false, super.key});
  final RowPlace place;
  final bool under;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    if (place.level == 0 && !place.branches) return child;
    final lines = _LinesPainter(place, context.fold.color.line, under: under);
    return CustomPaint(painter: under ? lines : null, foregroundPainter: under ? null : lines, child: child);
  }
}

class _LinesPainter extends CustomPainter {
  const _LinesPainter(this.place, this.color, {required this.under});
  final RowPlace place;
  final Color color;
  final bool under;

  static const _width = 1.5;
  static const _turnHeight = 30.0;
  static const _turnWidth = 11.0;
  static const _downFrom = 45.5;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..color = color
      ..strokeWidth = _width
      ..style = PaintingStyle.stroke;
    double at(int level) => _line + level * levelStep + _width / 2;
    void down(int level, double from) =>
        canvas.drawLine(Offset(at(level), from), Offset(at(level), size.height), paint);
    for (final (level, goesOn) in place.more.indexed) {
      if (goesOn) down(level, 0);
    }
    if (place.branches) down(place.level, under ? 0 : _downFrom);
    if (!place.drawn || under) return;
    final x = at(place.level - 1);
    const foot = _turnHeight - _width / 2;
    const radius = Radius.circular(7 - _width / 2);
    canvas.drawPath(
      Path()
        ..moveTo(x, 0)
        ..lineTo(x, foot - radius.y)
        ..arcToPoint(Offset(x + radius.x, foot), radius: radius, clockwise: false)
        ..lineTo(x + _turnWidth, foot),
      paint,
    );
  }

  @override
  bool shouldRepaint(_LinesPainter old) => old.place != place || old.color != color || old.under != under;
}

/// A dashed line across, between two parts of a card.
class DashedLine extends StatelessWidget {
  const DashedLine(this.color, {super.key});
  final Color color;

  @override
  Widget build(BuildContext context) =>
      CustomPaint(painter: _DashedPainter(color), size: const Size(double.infinity, 1));
}

class _DashedPainter extends CustomPainter {
  const _DashedPainter(this.color);
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..color = color
      ..strokeWidth = 1;
    for (var x = 0.0; x < size.width; x += 5) {
      canvas.drawLine(Offset(x, 0.5), Offset((x + 3).clamp(0, size.width), 0.5), paint);
    }
  }

  @override
  bool shouldRepaint(_DashedPainter old) => old.color != color;
}
