import 'dart:ui';

import 'package:flutter/widgets.dart';

import '../theme/theme.dart';

/// Over a scrolling list on the web, the fade and a stronger tint replace live backdrop sampling.
class TintOnly extends InheritedWidget {
  const TintOnly({required super.child, super.key});

  @override
  bool updateShouldNotify(TintOnly oldWidget) => false;
}

/// The ground of a control that floats over what scrolls: the tint of the theme over a blur of what is behind it, with
/// an edge, and light at its top. Only what is behind the control itself is read, and never the whole screen.
class Glass extends StatelessWidget {
  const Glass({
    required this.radius,
    required this.child,
    this.strength = 1,
    this.edge,
    this.halo,
    this.isStill = true,
    super.key,
  });

  /// Of a field at the foot, and of a menu, which let more through.
  static const double field = 0.88;
  static const double menu = 0.82;

  final BorderRadius radius;

  /// Of the tint.
  final double strength;

  /// The colour of the edge. Null: that of the theme.
  final Color? edge;

  /// Light around it, as of a field with the focus.
  final Color? halo;

  /// While it moves it is only a tint, and a stronger one: a blur would be read again at each step.
  final bool isStill;
  final Widget child;

  static final _blur = ImageFilter.blur(sigmaX: 9, sigmaY: 9, tileMode: TileMode.clamp);

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final tint = color.glass;
    final tinted = context.dependOnInheritedWidgetOfExactType<TintOnly>() != null;
    final paint = CustomPaint(
      painter: _GlassPainter(
        tint.withValues(alpha: isStill && !tinted ? tint.a * strength : 0.94),
        edge ?? color.edge,
        radius,
      ),
      child: child,
    );
    final surface = DecoratedBox(
      decoration: BoxDecoration(
        borderRadius: radius,
        boxShadow: [
          if (!tinted)
            const BoxShadow(color: Color(0x12000000), offset: Offset(0, 3), blurRadius: 10, blurStyle: BlurStyle.outer),
          if (halo case final halo?) BoxShadow(color: halo, spreadRadius: 3, blurStyle: BlurStyle.outer),
        ],
      ),
      child: ClipRRect(
        borderRadius: radius,
        child: tinted ? paint : BackdropFilter.grouped(filter: _blur, enabled: isStill, child: paint),
      ),
    );
    return tinted ? RepaintBoundary(child: surface) : surface;
  }
}

class _GlassPainter extends CustomPainter {
  const _GlassPainter(this.tint, this.edge, this.radius);
  final Color tint;
  final Color edge;
  final BorderRadius radius;

  static const _light = Color(0x0BFFFFFF);

  @override
  void paint(Canvas canvas, Size size) {
    final all = radius.toRRect(Offset.zero & size);
    final line = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1;
    canvas
      ..drawRRect(all, Paint()..color = tint)
      ..save()
      ..clipRect(Rect.fromLTWH(0, 0, size.width, all.tlRadiusY.clamp(2, size.height)))
      ..drawRRect(all.deflate(1.5), line..color = _light)
      ..restore()
      ..drawRRect(all.deflate(0.5), line..color = edge);
  }

  @override
  bool shouldRepaint(_GlassPainter old) => old.tint != tint || old.edge != edge || old.radius != radius;
}

/// What scrolls goes out of sight at an end of the screen: [color] there, and less of it further in. It takes no press.
class Fades extends StatelessWidget {
  const Fades.top({required this.color, super.key})
    : _stops = const [0, 0.34, 1],
      _alphas = const [1, 0.84, 0],
      _up = false;
  const Fades.foot({required this.color, super.key})
    : _stops = const [0, 0.37, 1],
      _alphas = const [1, 0.8, 0],
      _up = true;

  /// The header of a form, which has words with no glass of their own.
  const Fades.form({required this.color, super.key})
    : _stops = const [0, 0.62, 1],
      _alphas = const [1, 0.97, 0],
      _up = false;

  /// The foot of a form, under its button.
  const Fades.formFoot({required this.color, super.key})
    : _stops = const [0, 0.5, 1],
      _alphas = const [1, 1, 0],
      _up = true;

  final Color color;
  final List<double> _stops;
  final List<double> _alphas;
  final bool _up;

  @override
  Widget build(BuildContext context) => IgnorePointer(
    child: DecoratedBox(
      decoration: BoxDecoration(
        gradient: LinearGradient(
          begin: _up ? Alignment.bottomCenter : Alignment.topCenter,
          end: _up ? Alignment.topCenter : Alignment.bottomCenter,
          stops: _stops,
          colors: [for (final alpha in _alphas) color.withValues(alpha: alpha)],
        ),
      ),
      child: const SizedBox.expand(),
    ),
  );
}
