import 'package:flutter/widgets.dart';

/// A sheet with its top corner folded: the ground of a letter, of a card and of a strip.
class Folded extends StatelessWidget {
  const Folded({
    required this.color,
    required this.line,
    required this.flap,
    required this.child,
    this.fold = 20,
    this.radius = 16,
    this.corner = 5,
    super.key,
  });

  final Color color;

  /// The line around it.
  final Color line;

  /// The colour of the folded corner, and its size.
  final Color flap;
  final double fold;

  /// Of the two corners across from each other; the one at the bottom left is [corner].
  final double radius;
  final double corner;
  final Widget child;

  @override
  Widget build(BuildContext context) => CustomPaint(
    painter: _Sheet(color: color, line: line, flap: flap, fold: fold, radius: radius, corner: corner),
    child: child,
  );
}

class _Sheet extends CustomPainter {
  const _Sheet({
    required this.color,
    required this.line,
    required this.flap,
    required this.fold,
    required this.radius,
    required this.corner,
  });
  final Color color;
  final Color line;
  final Color flap;
  final double fold;
  final double radius;
  final double corner;

  @override
  void paint(Canvas canvas, Size size) {
    final (w, h) = (size.width, size.height);

    /// The sheet's edge, [inset] pixels in, from the start of the fold to its end.
    Path edge(double inset) => Path()
      ..moveTo(w - fold, inset)
      ..lineTo(radius, inset)
      ..arcToPoint(Offset(inset, radius), radius: Radius.circular(radius - inset), clockwise: false)
      ..lineTo(inset, h - corner)
      ..arcToPoint(Offset(corner, h - inset), radius: Radius.circular(corner - inset), clockwise: false)
      ..lineTo(w - radius, h - inset)
      ..arcToPoint(Offset(w - inset, h - radius), radius: Radius.circular(radius - inset), clockwise: false)
      ..lineTo(w - inset, fold);
    canvas
      ..drawPath(edge(0)..close(), Paint()..color = color)
      ..drawPath(
        edge(0.5),
        Paint()
          ..color = line
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1,
      )
      ..drawPath(
        Path()
          ..moveTo(w - fold, 0)
          ..lineTo(w - fold, fold - corner)
          ..arcToPoint(Offset(w - fold + corner, fold), radius: Radius.circular(corner), clockwise: false)
          ..lineTo(w, fold)
          ..close(),
        Paint()..color = flap,
      );
  }

  @override
  bool shouldRepaint(_Sheet old) =>
      old.color != color ||
      old.line != line ||
      old.flap != flap ||
      old.fold != fold ||
      old.radius != radius ||
      old.corner != corner;
}
