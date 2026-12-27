import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

/// How a thing stands away from its place while it moves.
typedef Away = ({Offset by, double scale, double turn, double veil});

const Away inPlace = (by: Offset.zero, scale: 1, turn: 0, veil: 0);

/// Paints its child away from its place, for as long as something moves. Nothing is built or laid out for it, and the
/// child is pressed where it stands and not where it is painted.
///
/// What goes out of sight does so under a [veil] of the colour of the ground: a layer with less opacity would cost one of
/// its own for each row of a list.
class Moved extends SingleChildRenderObjectWidget {
  const Moved({required this.listens, required this.away, required super.child, this.veil, super.key});
  final Listenable listens;

  /// Asked at each paint. [RenderBox] is that of the place.
  final Away Function(RenderBox place) away;
  final Color? veil;

  @override
  RenderObject createRenderObject(BuildContext context) => RenderMoved(listens, away, veil);

  @override
  void updateRenderObject(BuildContext context, RenderObject renderObject) => (renderObject as RenderMoved)
    ..listens = listens
    ..away = away
    ..veil = veil;
}

class RenderMoved extends RenderProxyBox {
  RenderMoved(this._listens, this._away, this._veil);

  Listenable _listens;
  set listens(Listenable listens) {
    if (listens == _listens) return;
    if (attached) {
      _listens.removeListener(markNeedsPaint);
      listens.addListener(markNeedsPaint);
    }
    _listens = listens;
  }

  Away Function(RenderBox) _away;
  set away(Away Function(RenderBox) away) {
    if (away == _away) return;
    _away = away;
    markNeedsPaint();
  }

  Color? _veil;
  set veil(Color? veil) {
    if (veil == _veil) return;
    _veil = veil;
    markNeedsPaint();
  }

  Away _now = inPlace;

  /// How it was painted last.
  Matrix4 get movedBy {
    final (:by, :scale, :turn, veil: _) = _now;
    final center = size.center(Offset.zero);
    return Matrix4.translationValues(center.dx + by.dx, center.dy + by.dy, 0)
      ..rotateZ(turn)
      ..scaleByDouble(scale, scale, 1, 1)
      ..translateByDouble(-center.dx, -center.dy, 0, 1);
  }

  final _moves = LayerHandle<TransformLayer>();

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _listens.addListener(markNeedsPaint);
  }

  @override
  void detach() {
    _listens.removeListener(markNeedsPaint);
    super.detach();
  }

  @override
  void dispose() {
    _moves.layer = null;
    super.dispose();
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    final (:by, :scale, :turn, :veil) = _now = _away(this);
    if (by == Offset.zero && scale == 1 && turn == 0 && veil == 0) {
      _moves.layer = null;
      return super.paint(context, offset);
    }
    _moves.layer = context.pushTransform(needsCompositing, offset, movedBy, (context, offset) {
      super.paint(context, offset);
      if (_veil case final color? when veil > 0) {
        context.canvas.drawRect(offset & size, Paint()..color = color.withValues(alpha: veil.clamp(0, 1)));
      }
    }, oldLayer: _moves.layer);
  }
}

/// How a thing is drawn elsewhere than where it stands, and how much of it is seen.
typedef Drawn = ({Matrix4 at, double alpha});

/// As [Moved], for one thing with no ground of its own under it: what goes out of sight does so in a layer.
class Drawing extends SingleChildRenderObjectWidget {
  const Drawing({required this.listens, required this.as, required super.child, super.key});
  final Listenable listens;

  /// Asked at each paint. Null: where it stands.
  final Drawn? Function(RenderBox place) as;

  @override
  RenderDrawing createRenderObject(BuildContext context) => RenderDrawing(listens, as);

  @override
  void updateRenderObject(BuildContext context, RenderDrawing renderObject) => renderObject
    ..listens = listens
    ..as = as;
}

class RenderDrawing extends RenderProxyBox {
  RenderDrawing(this._listens, this._as);

  Listenable _listens;
  set listens(Listenable listens) {
    if (listens == _listens) return;
    if (attached) {
      _listens.removeListener(markNeedsPaint);
      listens.addListener(markNeedsPaint);
    }
    _listens = listens;
  }

  Drawn? Function(RenderBox) _as;
  set as(Drawn? Function(RenderBox) as) {
    _as = as;
    markNeedsPaint();
  }

  /// How it was painted last.
  Drawn? get drawn => _drawn;
  Drawn? _drawn;

  final _moves = LayerHandle<TransformLayer>();
  final _fades = LayerHandle<OpacityLayer>();

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _listens.addListener(markNeedsPaint);
  }

  @override
  void detach() {
    _listens.removeListener(markNeedsPaint);
    super.detach();
  }

  @override
  void dispose() {
    _moves.layer = null;
    _fades.layer = null;
    super.dispose();
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    final drawn = _drawn = _as(this);
    if (drawn == null) {
      _moves.layer = null;
      _fades.layer = null;
      return super.paint(context, offset);
    }
    if (drawn.alpha <= 0) return;
    void moved(PaintingContext context, Offset offset) =>
        _moves.layer = context.pushTransform(needsCompositing, offset, drawn.at, super.paint, oldLayer: _moves.layer);
    if (drawn.alpha >= 1) {
      _fades.layer = null;
      return moved(context, offset);
    }
    _fades.layer = context.pushOpacity(offset, (drawn.alpha * 255).round(), moved, oldLayer: _fades.layer);
  }
}
