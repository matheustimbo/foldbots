import 'dart:math';
import 'dart:ui';

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import 'ring.dart';

/// What may be wider than its place and scrolls by itself, with a finger, a wheel or the arrows of the keyboard. It is as
/// wide as its words ask, and narrows down to its longest one before it scrolls.
class ScrollBox extends StatefulWidget {
  const ScrollBox({
    required this.label,
    required this.child,
    this.narrows = false,
    this.radius = Radius.zero,
    super.key,
  });

  /// What a screen reader calls it.
  final String label;

  /// Its lines may break to make room, as those of a table do, and of a code do not.
  final bool narrows;
  final Radius radius;
  final Widget child;

  @override
  State<ScrollBox> createState() => _ScrollBoxState();
}

class _ScrollBoxState extends State<ScrollBox> {
  static const _step = 40.0;
  final _scroll = ScrollController();
  late final _node = FocusNode(debugLabel: widget.label);
  bool _ring = false;

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    final by = switch (event.logicalKey) {
      LogicalKeyboardKey.arrowRight => _step,
      LogicalKeyboardKey.arrowLeft => -_step,
      _ => null,
    };
    if (by == null || !_scroll.hasClients) return KeyEventResult.ignored;
    final at = _scroll.position;
    final to = clampDouble(at.pixels + by, at.minScrollExtent, at.maxScrollExtent);
    if (to == at.pixels) return KeyEventResult.ignored;
    _scroll.jumpTo(to);
    return KeyEventResult.handled;
  }

  @override
  void dispose() {
    _scroll.dispose();
    _node.dispose();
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
      onFocusChange: (_) => setState(() => _ring = showsRing(_node)),
      child: DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
          borderRadius: BorderRadius.all(widget.radius),
          border: _ring ? Border.all(color: context.fold.color.focus, width: 2.5) : null,
        ),
        child: LayoutBuilder(
          builder: (context, room) => SingleChildScrollView(
            controller: _scroll,
            scrollDirection: Axis.horizontal,
            child: widget.narrows ? _Narrowed(to: room.maxWidth, child: widget.child) : widget.child,
          ),
        ),
      ),
    ),
  );
}

class _Narrowed extends SingleChildRenderObjectWidget {
  const _Narrowed({required this.to, required super.child});
  final double to;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderNarrowed(to);
  @override
  void updateRenderObject(BuildContext context, covariant RenderObject renderObject) =>
      (renderObject as _RenderNarrowed).to = to;
}

class _RenderNarrowed extends RenderProxyBox {
  _RenderNarrowed(this._to);
  double _to;
  set to(double to) {
    if (to == _to) return;
    _to = to;
    markNeedsLayout();
  }

  BoxConstraints _of(RenderBox child) =>
      BoxConstraints(maxWidth: max(_to, child.getMinIntrinsicWidth(double.infinity)));

  @override
  void performLayout() {
    final child = this.child!..layout(_of(this.child!), parentUsesSize: true);
    size = constraints.constrain(child.size);
  }

  @override
  Size computeDryLayout(BoxConstraints constraints) => constraints.constrain(child!.getDryLayout(_of(child!)));
}
