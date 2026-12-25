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
  RenderObject createRenderObject(BuildContext context) => _RenderMoved(listens, away, veil);

  @override
  void updateRenderObject(BuildContext context, RenderObject renderObject) => (renderObject as _RenderMoved)
    ..listens = listens
    ..away = away
    ..veil = veil;
}

class _RenderMoved extends RenderProxyBox {
  _RenderMoved(this._listens, this._away, this._veil);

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
    final (:by, :scale, :turn, :veil) = _away(this);
    if (by == Offset.zero && scale == 1 && turn == 0 && veil == 0) {
      _moves.layer = null;
      return super.paint(context, offset);
    }
    final center = size.center(Offset.zero);
    final to = Matrix4.translationValues(center.dx + by.dx, center.dy + by.dy, 0)
      ..rotateZ(turn)
      ..scaleByDouble(scale, scale, 1, 1)
      ..translateByDouble(-center.dx, -center.dy, 0, 1);
    _moves.layer = context.pushTransform(needsCompositing, offset, to, (context, offset) {
      super.paint(context, offset);
      if (_veil case final color? when veil > 0) {
        context.canvas.drawRect(offset & size, Paint()..color = color.withValues(alpha: veil.clamp(0, 1)));
      }
    }, oldLayer: _moves.layer);
  }
}
