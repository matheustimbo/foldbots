import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';

/// The new theme comes over the page from where the owner touched it: what the page was stays around a circle that grows.
/// The page itself is the new one from the first frame, and is used as such.
class ThemeWave extends StatefulWidget {
  const ThemeWave({required this.child, super.key});
  final Widget child;

  @override
  State<ThemeWave> createState() => _ThemeWaveState();
}

class _ThemeWaveState extends State<ThemeWave> with SingleTickerProviderStateMixin, WidgetsBindingObserver {
  /// A theme that changes later than this after a touch was not changed by it.
  static const _isRecent = Duration(milliseconds: 550);

  final _page = GlobalKey();
  final _since = Stopwatch();
  late final _grows = AnimationController(vsync: this, duration: Motion.wave)
    ..addStatusListener((status) {
      if (status.isCompleted) _end();
    });
  late ThemeStore _themes;
  late FoldTheme _shown;
  bool _listens = false;
  Offset? _touched;
  Offset _from = Offset.zero;
  ui.Image? _old;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_listens) return;
    _listens = true;
    _themes = context.themes..addListener(_changed);
    _shown = _themes.now;
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _themes.removeListener(_changed);
    _grows.dispose();
    _old?.dispose();
    super.dispose();
  }

  @override
  void didChangeAccessibilityFeatures() => whenReduced(_end);

  @override
  void didChangeMetrics() => _end();

  void _end() {
    if (_old == null) return;
    _grows.stop();
    final old = _old;
    setState(() => _old = null);
    // What paints it is there until the next frame.
    WidgetsBinding.instance.addPostFrameCallback((_) => old!.dispose());
  }

  /// Before the page is built in the new theme.
  void _changed() {
    if (_themes.now == _shown) return;
    _shown = _themes.now;
    _end();
    if (!mounted || Motion.isReduced(context)) return;
    final page = _page.currentContext?.findRenderObject();
    if (page is! RenderRepaintBoundary || !page.hasSize || page.size.isEmpty || _isUnpainted(page)) return;
    final touched = _since.isRunning && _since.elapsed < _isRecent ? _touched : null;
    _from = touched ?? Offset(page.size.width / 2, 170);
    setState(() => _old = page.toImageSync(pixelRatio: MediaQuery.devicePixelRatioOf(context)));
    unawaited(_grows.forward(from: 0));
  }

  static bool _isUnpainted(RenderObject page) {
    var unpainted = false;
    assert(() {
      unpainted = page.debugNeedsPaint;
      return true;
    }(), 'only a build that checks knows it');
    return unpainted;
  }

  @override
  Widget build(BuildContext context) => Listener(
    onPointerDown: (event) {
      _touched = event.localPosition;
      _since
        ..reset()
        ..start();
    },
    child: CustomPaint(
      foregroundPainter: switch (_old) {
        null => null,
        final old => _WavePainter(_grows, old, _from),
      },
      child: RepaintBoundary(key: _page, child: widget.child),
    ),
  );
}

/// The page as it was, but for the circle.
class _WavePainter extends CustomPainter {
  _WavePainter(this.grows, this.old, this.from) : super(repaint: grows);
  final Animation<double> grows;
  final ui.Image old;
  final Offset from;

  @override
  void paint(Canvas canvas, Size size) {
    final page = Offset.zero & size;
    final farthest = [
      page.topLeft,
      page.topRight,
      page.bottomLeft,
      page.bottomRight,
    ].map((corner) => (corner - from).distance).reduce((a, b) => a > b ? a : b);
    canvas
      ..clipPath(
        Path()
          ..fillType = PathFillType.evenOdd
          ..addRect(page)
          ..addOval(Rect.fromCircle(center: from, radius: (farthest + 3) * Motion.waveCurve.transform(grows.value))),
      )
      ..drawImageRect(old, Offset.zero & Size(old.width.toDouble(), old.height.toDouble()), page, Paint());
  }

  @override
  bool? hitTest(Offset position) => false;

  @override
  bool shouldRepaint(_WavePainter before) => before.old != old || before.from != from;
}
