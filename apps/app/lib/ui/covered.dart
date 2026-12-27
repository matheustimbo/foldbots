import 'dart:math';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import 'glass.dart';

enum _Part { body, headFade, footFade, head, foot, jump }

/// A page that scrolls from the top of the window to its foot, under a header and what stands at its foot. [body] learns
/// how much of it they cover, in the same layout: see [CoveredBy].
class CoveredPage extends StatelessWidget {
  const CoveredPage({
    required this.head,
    required this.headFade,
    required this.body,
    this.foot,
    this.footFade,
    this.light = 0,
    this.jump,
    super.key,
  });
  final Widget head;
  final Fades headFade;

  /// Finds what covers it by [CoveredBy].
  final Widget body;
  final Widget? foot;
  final Fades? footFade;

  /// How much more than the foot its fade reaches.
  final double light;

  /// Floats over the body, beside its foot, and covers nothing that counts.
  final Widget? jump;

  @override
  Widget build(BuildContext context) {
    // The body is as tall as the page, and read and gone through after the header all the same.
    Widget part(_Part id, int order, Widget child) => LayoutId(
      id: id,
      key: ValueKey(id),
      child: FocusTraversalOrder(
        order: NumericFocusOrder(order.toDouble()),
        child: FocusTraversalGroup(
          child: Semantics(
            container: true,
            explicitChildNodes: true,
            sortKey: OrdinalSortKey(order.toDouble()),
            child: child,
          ),
        ),
      ),
    );
    return FocusTraversalGroup(
      policy: OrderedTraversalPolicy(),
      child: CustomMultiChildLayout(
        delegate: _Layout(light),
        children: [
          part(_Part.body, 1, body),
          LayoutId(id: _Part.headFade, key: const ValueKey(_Part.headFade), child: headFade),
          if (footFade case final fade? when foot != null)
            LayoutId(id: _Part.footFade, key: const ValueKey(_Part.footFade), child: fade),
          if (jump case final jump?) part(_Part.jump, 2, jump),
          part(_Part.head, 0, head),
          if (foot case final foot?) part(_Part.foot, 3, foot),
        ],
      ),
    );
  }
}

class _Layout extends MultiChildLayoutDelegate {
  _Layout(this.light);
  final double light;

  @override
  void performLayout(Size size) {
    final wide = BoxConstraints(minWidth: size.width, maxWidth: size.width, maxHeight: size.height);
    final head = layoutChild(_Part.head, wide).height;
    // The header stays whole in a window with no room for both.
    final foot = hasChild(_Part.foot) ? layoutChild(_Part.foot, _CoveredConstraints.foot(wide, head)).height : 0.0;
    layoutChild(_Part.body, _CoveredConstraints(size, head, foot));
    layoutChild(_Part.headFade, BoxConstraints.tight(Size(size.width, head)));
    if (hasChild(_Part.footFade)) {
      final tall = min(size.height, foot + light);
      layoutChild(_Part.footFade, BoxConstraints.tight(Size(size.width, tall)));
      positionChild(_Part.footFade, Offset(0, size.height - tall));
    }
    if (hasChild(_Part.foot)) positionChild(_Part.foot, Offset(0, size.height - foot));
    if (hasChild(_Part.jump)) {
      final jump = layoutChild(_Part.jump, wide.loosen());
      positionChild(_Part.jump, Offset(size.width - jump.width, size.height - foot - jump.height));
    }
  }

  @override
  bool shouldRelayout(_Layout old) => old.light != light;
}

/// The whole of the page, and how much of it is covered.
class _CoveredConstraints extends BoxConstraints {
  _CoveredConstraints(super.size, this.top, this.foot) : super.tight();

  /// For what stands at the foot: as tall as it needs, and the header has [top] of it.
  _CoveredConstraints.foot(BoxConstraints room, this.top)
    : foot = 0,
      super(minWidth: room.minWidth, maxWidth: room.maxWidth, maxHeight: room.maxHeight);
  final double top;
  final double foot;

  @override
  bool operator ==(Object other) =>
      super == other && other is _CoveredConstraints && other.top == top && other.foot == foot;

  @override
  int get hashCode => Object.hash(super.hashCode, top, foot);
}

/// Tells how much of the body of a [CoveredPage] the header and the foot cover, and how tall the page is. The foot learns
/// of the header by it too.
class CoveredBy extends StatelessWidget {
  const CoveredBy({required this.builder, super.key});
  final Widget Function(BuildContext context, ({double top, double foot, double height}) room) builder;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, room) {
      final (top, foot) = room is _CoveredConstraints ? (room.top, room.foot) : (0.0, 0.0);
      return builder(context, (top: top, foot: foot, height: room.maxHeight));
    },
  );
}

/// A column that scrolls under what floats over the page. What is brought into view, by focus, by `showOnScreen`, or by
/// `Scrollable.ensureVisible`, comes out from under [coveredTop] and [coveredFoot].
class CoveredScrollView extends CustomScrollView {
  CoveredScrollView({
    required this.coveredTop,
    required this.coveredFoot,
    required EdgeInsetsGeometry padding,
    required Widget child,
    super.controller,
    super.key,
  }) : super(
         slivers: [
           SliverPadding(
             padding: padding,
             sliver: SliverToBoxAdapter(child: child),
           ),
         ],
       );

  final double coveredTop;
  final double coveredFoot;

  @override
  Widget buildViewport(
    BuildContext context,
    ViewportOffset offset,
    AxisDirection axisDirection,
    List<Widget> slivers,
  ) => _CoveredViewport(
    coveredTop: coveredTop,
    coveredFoot: coveredFoot,
    axisDirection: axisDirection,
    offset: offset,
    slivers: slivers,
  );
}

class _CoveredViewport extends Viewport {
  _CoveredViewport({
    required this.coveredTop,
    required this.coveredFoot,
    required super.axisDirection,
    required super.offset,
    required super.slivers,
  });

  final double coveredTop;
  final double coveredFoot;

  @override
  RenderViewport createRenderObject(BuildContext context) => _RenderCoveredViewport(
    coveredTop: coveredTop,
    coveredFoot: coveredFoot,
    axisDirection: axisDirection,
    crossAxisDirection: Viewport.getDefaultCrossAxisDirection(context, axisDirection),
    offset: offset,
  );

  @override
  void updateRenderObject(BuildContext context, covariant _RenderCoveredViewport renderObject) {
    super.updateRenderObject(context, renderObject);
    renderObject
      ..coveredTop = coveredTop
      ..coveredFoot = coveredFoot;
  }
}

/// A viewport whose ends are covered by floating controls.
abstract interface class CoveredViewport {
  double get coveredTop;
  double get coveredFoot;
}

class _RenderCoveredViewport extends RenderViewport implements CoveredViewport {
  _RenderCoveredViewport({
    required this.coveredTop,
    required this.coveredFoot,
    required super.axisDirection,
    required super.crossAxisDirection,
    required super.offset,
  });

  @override
  double coveredTop;
  @override
  double coveredFoot;

  @override
  RevealedOffset getOffsetToReveal(RenderObject target, double alignment, {Rect? rect, Axis? axis}) {
    final all = rect ?? target.paintBounds;
    return super.getOffsetToReveal(
      target,
      alignment,
      rect: Rect.fromLTRB(all.left, all.top - coveredTop, all.right, all.bottom + coveredFoot),
      axis: axis,
    );
  }
}

/// Gives a node the focus and brings it into view.
abstract final class ClearOf {
  static void focus(
    FocusNode node, {
    ScrollPositionAlignmentPolicy? alignmentPolicy,
    double? alignment,
    Duration? duration,
    Curve? curve,
  }) {
    node.requestFocus();
    node.context?.findRenderObject()?.showOnScreen();
  }
}
