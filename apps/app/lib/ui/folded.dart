import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

import '../theme/theme.dart';

/// A sheet with its top corner folded: the ground of a letter, of a card and of a strip.
class Folded extends StatelessWidget {
  const Folded({
    required this.color,
    required this.child,
    this.flap,
    this.fold = Sizes.letterFold,
    this.radius = Sizes.letterRadius,
    super.key,
  });

  final Color color;

  /// The colour of the folded corner. Null: that of an open request.
  final Color? flap;
  final double fold;
  final double radius;
  final Widget child;

  @override
  Widget build(BuildContext context) => CustomPaint(
    painter: _Sheet(color: color, flap: flap, fold: fold, radius: radius),
    child: child,
  );
}

class _Sheet extends CustomPainter {
  const _Sheet({required this.color, required this.flap, required this.fold, required this.radius});
  final Color color;
  final Color? flap;
  final double fold;
  final double radius;

  /// Of the corner that turned over.
  static const _corner = 4.0;

  @override
  void paint(Canvas canvas, Size size) {
    final (w, h) = (size.width, size.height);
    final round = Radius.circular(radius);
    canvas.drawPath(
      Path()
        ..moveTo(w - fold, 0)
        ..lineTo(radius, 0)
        ..arcToPoint(Offset(0, radius), radius: round, clockwise: false)
        ..lineTo(0, h - radius)
        ..arcToPoint(Offset(radius, h), radius: round, clockwise: false)
        ..lineTo(w - radius, h)
        ..arcToPoint(Offset(w, h - radius), radius: round, clockwise: false)
        ..lineTo(w, fold)
        ..close(),
      Paint()..color = color,
    );
    final turned = Paint();
    if (flap case final flap?) {
      turned.color = flap;
    } else {
      turned.shader = ui.Gradient.linear(Offset(w - fold, fold), Offset(w - fold / 2, fold / 2), const [
        SignColors.foldFrom,
        SignColors.foldTo,
      ]);
    }
    canvas.drawPath(
      Path()
        ..moveTo(w - fold, 0)
        ..lineTo(w - fold, fold - _corner)
        ..arcToPoint(Offset(w - fold + _corner, fold), radius: const Radius.circular(_corner), clockwise: false)
        ..lineTo(w, fold)
        ..close(),
      turned,
    );
  }

  @override
  bool shouldRepaint(_Sheet old) => old.color != color || old.flap != flap || old.fold != fold || old.radius != radius;
}
