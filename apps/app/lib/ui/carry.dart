import 'dart:async';
import 'dart:math';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import '../theme/theme.dart';

/// Where a face stands that may go to another place.
enum FacePlace { favorite, row, head, profile, form, part }

/// Over the pages: takes a face from where it stands to where it is next, while the page under it changes. One face is
/// seen at any time: the one that left and the one that waits show only when nothing travels.
///
/// What was asked is done before it begins, and nothing waits for it. Anything that stops it leaves the page as it is.
class CarryLayer extends StatefulWidget {
  const CarryLayer({required this.child, super.key});
  final Widget child;

  /// Null where nothing carries, as at the door.
  static CarryLayerState? maybeOf(BuildContext context) => context.getInheritedWidgetOfExactType<_CarryScope>()?.layer;

  @override
  State<CarryLayer> createState() => CarryLayerState();
}

class CarryLayerState extends State<CarryLayer> with SingleTickerProviderStateMixin, WidgetsBindingObserver {
  late final _way = AnimationController(vsync: this)..addListener(_step);
  final _points = <_CarryPointState>{};
  final _placed = ValueNotifier<Matrix4>(Matrix4.identity());
  Rect? _from;
  _CarryPointState? _to;

  /// The others of the same bot. Those where a face may land come back at the end, and the rest only once it is there.
  final _quiet = <_CarryPointState, bool>{};

  /// Whether a face is on its way.
  bool get carries => _to != null;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _way.dispose();
    _placed.dispose();
    super.dispose();
  }

  /// A keyboard that comes or goes moves no page. A window with another size does.
  @override
  void didChangeMetrics() {
    final size = View.of(context).physicalSize;
    if (size != _window) stop();
    _window = size;
  }

  Size? _window;
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _window ??= View.of(context).physicalSize;
  }

  @override
  void didChangeAccessibilityFeatures() => whenReduced(stop);

  RenderBox get _box => context.findRenderObject()! as RenderBox;

  /// Where the face of [id] is, in the first of [places] that has it in sight.
  /// One on its way is where it is seen now.
  Rect? rectOf(Object id, List<FacePlace> places) {
    if (_to case final to? when to.widget.id == id && to.mounted) {
      if (_rectOf(to) case final rect?) {
        return MatrixUtils.transformRect(_placed.value, Offset.zero & rect.size);
      }
    }
    return switch (_seen(id, places)) {
      null => null,
      final point => _rectOf(point),
    };
  }

  _CarryPointState? _seen(Object id, List<FacePlace> places) {
    final sight = (Offset.zero & _box.size).deflate(1);
    for (final place in places) {
      for (final point in _points) {
        if (point.widget.id != id || point.widget.place != place || !point.mounted) continue;
        if (_rectOf(point) case final rect? when sight.contains(rect.center)) return point;
      }
    }
    return null;
  }

  Rect? _rectOf(_CarryPointState point) {
    final box = point.context.findRenderObject();
    if (box is! RenderBox || !box.attached || !box.hasSize || box.size.isEmpty) return null;
    // What is offstage has a size, and no place.
    for (RenderObject? above = box; above != null && above != _box; above = above.parent) {
      if (above is RenderOffstage && above.offstage) return null;
    }
    return MatrixUtils.transformRect(box.getTransformTo(_box), Offset.zero & box.size);
  }

  /// The face of [id] goes from [from] to the first of [places] that has it in sight once the page is there.
  void carry(Object id, {required Rect? from, required List<FacePlace> places, required Duration time}) {
    stop();
    if (from == null || Motion.isReduced(context)) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final to = _seen(id, places);
      if (to == null) return;
      _from = from;
      _way.duration = time;
      for (final point in _points) {
        if (point != to && point.widget.id == id) _quiet[point] = places.contains(point.widget.place);
      }
      setState(() => _to = to);
      to._show(0);
      for (final point in _quiet.keys) {
        point._show(0);
      }
      _step();
      unawaited(_way.forward(from: 0).then((_) => stop()));
    });
    WidgetsBinding.instance.ensureVisualUpdate();
  }

  /// The face is where it goes, at once.
  void stop() {
    _way.stop();
    final to = _to;
    if (to == null) return;
    to._show(1);
    for (final point in _quiet.keys) {
      point._show(1);
    }
    _quiet.clear();
    _from = null;
    if (mounted) setState(() => _to = null);
  }

  void _step() {
    final (from, to) = (_from, _to);
    if (from == null || to == null) return;
    final rect = to.mounted ? _rectOf(to) : null;
    if (rect == null) {
      // The page it went to is gone.
      scheduleMicrotask(stop);
      return;
    }
    final at = Motion.carryCurve.transform(_way.value);
    final away = from.center - rect.center;
    final side = away.dx >= 0 ? 1.0 : -1.0;
    final arc = min(24.0, away.distance * 0.085) * side;
    final scale = from.width / rect.width;
    final x = along(at, [(0, away.dx), (0.48, away.dx * 0.52 + arc), (0.9, away.dx * 0.05), (1, 0)]);
    final y = along(at, [(0, away.dy), (0.48, away.dy * 0.52 - 5), (0.9, away.dy * 0.05), (1, 0)]);
    final size = along(at, [(0, scale), (0.48, scale * 0.52 + 0.51), (0.9, 1.025), (1, 1)]);
    final turn = along(at, [(0, 0), (0.48, side * 4), (0.9, -side * 1.6), (1, 0)]);
    _placed.value = Matrix4.translationValues(rect.center.dx + x, rect.center.dy + y, 0)
      ..rotateZ(turn * pi / 180)
      ..scaleByDouble(size, size, 1, 1)
      ..translateByDouble(-rect.width / 2, -rect.height / 2, 0, 1);
    final twin = along(_way.value, const [(0, 0), (0.57, 0), (1, 1)]);
    for (final MapEntry(key: point, value: comesBack) in _quiet.entries) {
      if (comesBack) point._show(twin);
    }
  }

  @override
  Widget build(BuildContext context) {
    final to = _to;
    return _CarryScope(
      layer: this,
      child: Stack(
        fit: StackFit.expand,
        children: [
          widget.child,
          if (to != null)
            IgnorePointer(
              child: ExcludeSemantics(
                child: Flow(
                  clipBehavior: Clip.none,
                  delegate: _Carried(_placed),
                  children: [RepaintBoundary(child: to.widget.child)],
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _Carried extends FlowDelegate {
  _Carried(this.placed) : super(repaint: placed);
  final ValueNotifier<Matrix4> placed;

  @override
  BoxConstraints getConstraintsForChild(int i, BoxConstraints constraints) => const BoxConstraints();

  @override
  void paintChildren(FlowPaintingContext context) => context.paintChild(0, transform: placed.value);

  @override
  bool shouldRepaint(_Carried old) => old.placed != placed;
}

class _CarryScope extends InheritedWidget {
  const _CarryScope({required this.layer, required super.child});
  final CarryLayerState layer;

  @override
  bool updateShouldNotify(_CarryScope old) => old.layer != layer;
}

/// Where the face of [id] stands. [child] is the face, and as large as this.
class CarryPoint extends StatefulWidget {
  const CarryPoint({required this.id, required this.place, required this.child, super.key});

  /// That of the bot (`BotId.value`), or what stands for the one that is being made.
  final Object id;
  final FacePlace place;
  final Widget child;

  @override
  State<CarryPoint> createState() => _CarryPointState();
}

class _CarryPointState extends State<CarryPoint> {
  final _alpha = ValueNotifier<double>(1);
  CarryLayerState? _layer;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final layer = CarryLayer.maybeOf(context);
    if (layer == _layer) return;
    _layer?._points.remove(this);
    _layer = layer?.._points.add(this);
  }

  @override
  void didUpdateWidget(CarryPoint old) {
    super.didUpdateWidget(old);
    // Another face stands here now: nothing goes to the one that was.
    if (old.id != widget.id || old.place != widget.place) {
      scheduleMicrotask(() {
        if (_layer?._to == this) _layer!.stop();
      });
    }
  }

  @override
  void dispose() {
    _layer?._points.remove(this);
    _alpha.dispose();
    super.dispose();
  }

  void _show(double alpha) {
    if (mounted) _alpha.value = alpha;
  }

  @override
  Widget build(BuildContext context) => _Shows(alpha: _alpha, child: widget.child);
}

/// Paints its child with less, or not at all, and builds nothing for it.
class _Shows extends SingleChildRenderObjectWidget {
  const _Shows({required this.alpha, required super.child});
  final ValueNotifier<double> alpha;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderShows(alpha);

  @override
  void updateRenderObject(BuildContext context, _RenderShows box) => box.alpha = alpha;
}

class _RenderShows extends RenderProxyBox {
  _RenderShows(this._alpha);
  ValueNotifier<double> _alpha;
  set alpha(ValueNotifier<double> alpha) {
    if (alpha == _alpha) return;
    if (attached) {
      _alpha.removeListener(markNeedsPaint);
      alpha.addListener(markNeedsPaint);
    }
    _alpha = alpha;
    markNeedsPaint();
  }

  final _fades = LayerHandle<OpacityLayer>();

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _alpha.addListener(markNeedsPaint);
  }

  @override
  void detach() {
    _alpha.removeListener(markNeedsPaint);
    super.detach();
  }

  @override
  void dispose() {
    _fades.layer = null;
    super.dispose();
  }

  @override
  bool paintsChild(RenderBox child) => _alpha.value > 0;

  @override
  void paint(PaintingContext context, Offset offset) {
    final alpha = _alpha.value;
    if (alpha <= 0) return;
    if (alpha >= 1) {
      _fades.layer = null;
      return super.paint(context, offset);
    }
    _fades.layer = context.pushOpacity(offset, (alpha * 255).round(), super.paint, oldLayer: _fades.layer);
  }
}
