import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../shell/layout.dart';
import '../../theme/theme.dart';
import '../../ui/ring.dart';

/// The room of the log. What floats over it covers its [top] and its [foot], and what is there is not on screen: a
/// request behind the glass was not read.
class LogRoom extends InheritedWidget {
  const LogRoom({required this.height, required this.top, required this.foot, required super.child, super.key});

  /// Between the two, for the letters: a tall one scrolls inside itself.
  final double height;
  final double top;
  final double foot;

  static LogRoom? maybeOf(BuildContext context) => context.dependOnInheritedWidgetOfExactType<LogRoom>();

  static double heightOf(BuildContext context) => maybeOf(context)?.height ?? double.infinity;

  @override
  bool updateShouldNotify(LogRoom old) => old.height != height || old.top != top || old.foot != foot;
}

/// What scrolls under something else, at its top and at its foot.
abstract interface class Covered {
  double get coveredTop;
  double get coveredFoot;
}

/// A page with another over it. It keeps its places, and nothing in it is seen: see `SeenWhole`.
class Behind extends SingleChildRenderObjectWidget {
  const Behind({required this.isBehind, required this.isHidden, required super.child, super.key});
  final bool isBehind;

  /// The one over it is all there, and hides it.
  final ValueListenable<bool> isHidden;

  @override
  RenderBehind createRenderObject(BuildContext context) => RenderBehind(isHidden)..isBehind = isBehind;

  @override
  void updateRenderObject(BuildContext context, RenderBehind renderObject) => renderObject.isBehind = isBehind;
}

class RenderBehind extends RenderProxyBox {
  RenderBehind(this._isHidden);
  final ValueListenable<bool> _isHidden;
  bool isBehind = false;

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _isHidden.addListener(markNeedsPaint);
  }

  @override
  void detach() {
    _isHidden.removeListener(markNeedsPaint);
    super.detach();
  }

  @override
  bool paintsChild(RenderBox child) => !_isHidden.value;

  @override
  void paint(PaintingContext context, Offset offset) {
    if (!_isHidden.value) super.paint(context, offset);
  }
}

/// At each side of the column of a conversation.
double columnMargin(BuildContext context) =>
    context.shellWidth.placesAside ? Sizes.columnMarginWide : Sizes.columnMargin;

/// No wider than a part of its room, and than [max].
class PartOfWidth extends SingleChildRenderObjectWidget {
  const PartOfWidth({required this.part, required this.max, required super.child, super.key});
  final double part;
  final double max;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderPart(part, max);
  @override
  void updateRenderObject(BuildContext context, covariant RenderObject renderObject) => (renderObject as _RenderPart)
    ..part = part
    ..max = max;
}

class _RenderPart extends RenderProxyBox {
  _RenderPart(this._part, this._max);
  double _part;
  set part(double part) {
    if (part == _part) return;
    _part = part;
    markNeedsLayout();
  }

  double _max;
  set max(double max) {
    if (max == _max) return;
    _max = max;
    markNeedsLayout();
  }

  @override
  void performLayout() {
    child!.layout(BoxConstraints(maxWidth: min(constraints.maxWidth * _part, _max)), parentUsesSize: true);
    size = constraints.constrain(child!.size);
  }
}

/// Children one under the other, no taller than [max] together: the one at [gives] has the height that the others leave,
/// and at least [least]. With no room for that either, all of it is taller than [max].
class Yielding extends MultiChildRenderObjectWidget {
  const Yielding({required this.max, required this.least, required this.gives, required super.children, super.key});
  final double max;
  final double least;
  final int gives;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderYielding(max, least, gives);
  @override
  void updateRenderObject(BuildContext context, covariant RenderObject renderObject) =>
      (renderObject as _RenderYielding).set(max, least, gives);
}

class _Place extends ContainerBoxParentData<RenderBox> {}

class _RenderYielding extends RenderBox
    with ContainerRenderObjectMixin<RenderBox, _Place>, RenderBoxContainerDefaultsMixin<RenderBox, _Place> {
  _RenderYielding(this._max, this._least, this._gives);
  double _max;
  double _least;
  int _gives;

  void set(double max, double least, int gives) {
    if (max == _max && least == _least && gives == _gives) return;
    _max = max;
    _least = least;
    _gives = gives;
    markNeedsLayout();
  }

  @override
  void setupParentData(RenderBox child) {
    if (child.parentData is! _Place) child.parentData = _Place();
  }

  @override
  void performLayout() {
    final wide = BoxConstraints.tightFor(width: constraints.maxWidth);
    final children = getChildrenAsList();
    var others = 0.0;
    for (final (at, child) in children.indexed) {
      if (at == _gives) continue;
      child.layout(wide, parentUsesSize: true);
      others += child.size.height;
    }
    children[_gives].layout(
      wide.copyWith(maxHeight: _max.isFinite ? max(_least, _max - others) : double.infinity),
      parentUsesSize: true,
    );
    var y = 0.0;
    for (final child in children) {
      (child.parentData! as _Place).offset = Offset(0, y);
      y += child.size.height;
    }
    size = constraints.constrain(Size(constraints.maxWidth, y));
  }

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      defaultHitTestChildren(result, position: position);
  @override
  void paint(PaintingContext context, Offset offset) => defaultPaint(context, offset);
}

/// What the keyboard reaches and scrolls: the log, and all of what a request asks.
class KeyScroll extends StatefulWidget {
  const KeyScroll({
    required this.scroll,
    required this.label,
    required this.child,
    this.focusNode,
    this.reverse = false,
    this.covered,
    super.key,
  });
  final ScrollController scroll;

  /// What a screen reader calls it.
  final String label;
  final FocusNode? focusNode;

  /// Its offset grows upwards.
  final bool reverse;

  /// How much of it something else is over.
  final ValueGetter<double>? covered;
  final Widget child;

  @override
  State<KeyScroll> createState() => _KeyScrollState();
}

class _KeyScrollState extends State<KeyScroll> {
  static const _step = 40.0;
  bool _ring = false;

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent || !node.hasPrimaryFocus || !widget.scroll.hasClients) return KeyEventResult.ignored;
    final at = widget.scroll.position;
    final page = (at.viewportDimension - (widget.covered?.call() ?? 0)) * 0.9;
    final whole = at.maxScrollExtent - at.minScrollExtent;
    final by = switch (event.logicalKey) {
      LogicalKeyboardKey.arrowDown => _step,
      LogicalKeyboardKey.arrowUp => -_step,
      LogicalKeyboardKey.pageDown || LogicalKeyboardKey.space => page,
      LogicalKeyboardKey.pageUp => -page,
      LogicalKeyboardKey.end => whole,
      LogicalKeyboardKey.home => -whole,
      _ => null,
    };
    if (by == null) return KeyEventResult.ignored;
    at.jumpTo((at.pixels + (widget.reverse ? -by : by)).clamp(at.minScrollExtent, at.maxScrollExtent));
    return KeyEventResult.handled;
  }

  void _focused() {
    final ring = showsRing(_node);
    if (ring != _ring) setState(() => _ring = ring);
  }

  FocusNode? _own;
  late final _node = widget.focusNode ?? (_own = FocusNode(debugLabel: widget.label));

  @override
  void initState() {
    super.initState();
    _node.addListener(_focused);
  }

  @override
  void dispose() {
    _node.removeListener(_focused);
    _own?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    explicitChildNodes: true,
    label: widget.label,
    child: Focus(
      focusNode: _node,
      onKeyEvent: _key,
      child: DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(border: _ring ? Border.all(color: context.fold.color.focus, width: 2.5) : null),
        child: widget.child,
      ),
    ),
  );
}
