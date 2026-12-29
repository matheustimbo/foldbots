import 'package:flutter/widgets.dart';

/// Shadows around [child], and none under it: for what lets through what is behind it.
///
/// [BlurStyle.outer] does not do it for a shadow with an offset. It leaves out the shape where the shadow is, not where
/// the child is, and a light ring shows between the two.
class OuterShadow extends StatelessWidget {
  const OuterShadow({required this.radius, required this.shadows, required this.child, super.key});

  final BorderRadius radius;
  final List<BoxShadow> shadows;
  final Widget child;

  @override
  Widget build(BuildContext context) => CustomPaint(painter: _ShadowPainter(radius, shadows), child: child);
}

class _ShadowPainter extends CustomPainter {
  const _ShadowPainter(this.radius, this.shadows);
  final BorderRadius radius;
  final List<BoxShadow> shadows;

  @override
  void paint(Canvas canvas, Size size) {
    if (shadows.isEmpty) return;
    final own = radius.toRRect(Offset.zero & size);
    var reach = own.outerRect;
    for (final shadow in shadows) {
      final far = shadow.spreadRadius + shadow.blurRadius * 2;
      reach = reach.expandToInclude(own.outerRect.shift(shadow.offset).inflate(far));
    }
    canvas
      ..save()
      ..clipPath(
        Path()
          ..fillType = PathFillType.evenOdd
          ..addRect(reach)
          ..addRRect(own),
      );
    for (final shadow in shadows) {
      canvas.drawRRect(own.shift(shadow.offset).inflate(shadow.spreadRadius), shadow.toPaint());
    }
    canvas.restore();
  }

  @override
  bool shouldRepaint(_ShadowPainter old) => old.radius != radius || old.shadows != shadows;

  @override
  bool hitTest(Offset position) => false;
}
