import 'dart:math';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

/// Two columns that scroll together, where the first stays in sight for as long as the second goes on: `position: sticky`
/// in a grid. At the end of the two it goes up with them, so that all of it can be seen when it is taller than the page.
class StaysBeside extends SliverToBoxAdapter {
  StaysBeside({required Widget stays, required double width, required double gap, required Widget child, super.key})
    : super(
        child: _Beside(width: width, gap: gap, children: [stays, child]),
      );

  @override
  RenderSliverToBoxAdapter createRenderObject(BuildContext context) => _RenderStaysBeside();
}

class _RenderStaysBeside extends RenderSliverToBoxAdapter {
  @override
  void performLayout() {
    super.performLayout();
    if (child case final _RenderBeside child) child.scrolled = constraints.scrollOffset;
  }
}

class _Beside extends MultiChildRenderObjectWidget {
  const _Beside({required this.width, required this.gap, required super.children});

  /// Of the first column. The second has what is left.
  final double width;
  final double gap;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderBeside(width, gap);

  @override
  void updateRenderObject(BuildContext context, _RenderBeside renderObject) => renderObject
    ..width = width
    ..gap = gap;
}

class _Column extends ContainerBoxParentData<RenderBox> {}

class _RenderBeside extends RenderBox
    with ContainerRenderObjectMixin<RenderBox, _Column>, RenderBoxContainerDefaultsMixin<RenderBox, _Column> {
  _RenderBeside(this._width, this._gap);

  double _width;
  set width(double now) {
    if (now == _width) return;
    _width = now;
    markNeedsLayout();
  }

  double _gap;
  set gap(double now) {
    if (now == _gap) return;
    _gap = now;
    markNeedsLayout();
  }

  /// How far the first can go down beside the second.
  double _room = 0;

  /// How much of the two is over the page.
  double _scrolled = 0;
  set scrolled(double now) {
    _scrolled = now;
    final at = Offset(0, min(now, _room));
    final place = firstChild!.parentData! as _Column;
    if (place.offset == at) return;
    place.offset = at;
    markNeedsPaint();
    markNeedsSemanticsUpdate();
  }

  @override
  void setupParentData(RenderBox child) {
    if (child.parentData is! _Column) child.parentData = _Column();
  }

  @override
  void performLayout() {
    final stays = firstChild!..layout(BoxConstraints.tightFor(width: _width), parentUsesSize: true);
    final start = _width + _gap;
    final rest = lastChild!
      ..layout(BoxConstraints.tightFor(width: max(0, constraints.maxWidth - start)), parentUsesSize: true);
    (rest.parentData! as _Column).offset = Offset(start, 0);
    size = constraints.constrain(Size(constraints.maxWidth, max(stays.size.height, rest.size.height)));
    _room = size.height - stays.size.height;
    scrolled = _scrolled;
  }

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      defaultHitTestChildren(result, position: position);

  @override
  void paint(PaintingContext context, Offset offset) => defaultPaint(context, offset);
}
