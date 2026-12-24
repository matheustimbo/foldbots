import 'dart:math';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

/// Children in lines, each as wide as its words ask or as its [Share] says, and what is left of each line shared among
/// those in it. One that does not fit goes to the next line. All of a line are as tall as the tallest.
class SharedWidth extends MultiChildRenderObjectWidget {
  const SharedWidth({required super.children, required this.gap, double? lineGap, super.key})
    : lineGap = lineGap ?? gap;
  final double gap;
  final double lineGap;

  @override
  RenderObject createRenderObject(BuildContext context) => _Lines(gap, lineGap);
  @override
  void updateRenderObject(BuildContext context, covariant RenderObject renderObject) => (renderObject as _Lines)
    ..gap = gap
    ..lineGap = lineGap;
}

/// How a child of a [SharedWidth] takes its part.
class Share extends ParentDataWidget<_Part> {
  const Share({required super.child, this.from, this.of = 1, super.key});

  /// Its width before what is left is shared. Null: what its words ask.
  final double? from;

  /// How many parts of what is left it takes.
  final double of;

  @override
  void applyParentData(RenderObject renderObject) {
    final part = renderObject.parentData! as _Part;
    if (part.from == from && part.of == of) return;
    part
      ..from = from
      ..of = of;
    renderObject.parent?.markNeedsLayout();
  }

  @override
  Type get debugTypicalAncestorWidgetClass => SharedWidth;
}

class _Part extends ContainerBoxParentData<RenderBox> {
  double? from;
  double of = 1;
}

typedef _Placed = ({RenderBox child, double width});

class _Lines extends RenderBox
    with ContainerRenderObjectMixin<RenderBox, _Part>, RenderBoxContainerDefaultsMixin<RenderBox, _Part> {
  _Lines(this._gap, this._lineGap);

  double _gap;
  set gap(double gap) {
    if (gap == _gap) return;
    _gap = gap;
    markNeedsLayout();
  }

  double _lineGap;
  set lineGap(double gap) {
    if (gap == _lineGap) return;
    _lineGap = gap;
    markNeedsLayout();
  }

  @override
  void setupParentData(RenderBox child) {
    if (child.parentData is! _Part) child.parentData = _Part();
  }

  _Part _partOf(RenderBox child) => child.parentData! as _Part;
  double _asks(RenderBox child) => _partOf(child).from ?? child.getMaxIntrinsicWidth(double.infinity);

  List<List<_Placed>> _lines(double width) {
    final lines = <List<_Placed>>[];
    var used = 0.0;
    for (final child in getChildrenAsList()) {
      final asks = min(_asks(child), width);
      // Half a pixel is a rounding, and no reason for another line.
      if (lines.isEmpty || used + _gap + asks > width + 0.5) {
        lines.add([]);
        used = asks;
      } else {
        used += _gap + asks;
      }
      lines.last.add((child: child, width: asks));
    }
    return [for (final line in lines) _shared(line, width)];
  }

  List<_Placed> _shared(List<_Placed> line, double width) {
    if (width.isInfinite) return line;
    var left = width - _gap * (line.length - 1);
    var parts = 0.0;
    for (final (:child, :width) in line) {
      left -= width;
      parts += _partOf(child).of;
    }
    if (parts == 0) return line;
    return [
      for (final each in line) (child: each.child, width: max(0, each.width + left * _partOf(each.child).of / parts)),
    ];
  }

  Size _layout(BoxConstraints constraints, {required bool place}) {
    final lines = _lines(constraints.maxWidth);
    var (y, widest) = (0.0, 0.0);
    for (final (i, line) in lines.indexed) {
      if (i > 0) y += _lineGap;
      final height = line.fold(0.0, (tallest, each) => max(tallest, each.child.getMaxIntrinsicHeight(each.width)));
      var x = 0.0;
      for (final (:child, :width) in line) {
        if (place) {
          child.layout(BoxConstraints.tightFor(width: width, height: height));
          _partOf(child).offset = Offset(x, y);
        }
        x += width + _gap;
      }
      widest = max(widest, x - _gap);
      y += height;
    }
    return constraints.constrain(Size(constraints.hasBoundedWidth ? constraints.maxWidth : max(0, widest), y));
  }

  @override
  void performLayout() => size = _layout(constraints, place: true);
  @override
  Size computeDryLayout(BoxConstraints constraints) => _layout(constraints, place: false);

  @override
  double computeMaxIntrinsicWidth(double height) {
    final all = getChildrenAsList();
    return all.fold(_gap * max(0, all.length - 1), (sum, child) => sum + _asks(child));
  }

  @override
  double computeMinIntrinsicWidth(double height) =>
      getChildrenAsList().fold(0, (widest, child) => max(widest, child.getMinIntrinsicWidth(height)));
  @override
  double computeMaxIntrinsicHeight(double width) => _layout(BoxConstraints(maxWidth: width), place: false).height;
  @override
  double computeMinIntrinsicHeight(double width) => computeMaxIntrinsicHeight(width);

  @override
  void paint(PaintingContext context, Offset offset) => defaultPaint(context, offset);
  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      defaultHitTestChildren(result, position: position);
}
