import 'dart:math';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/glass.dart';
import 'boxes.dart';

enum _Part { log, headFade, footFade, head, foot, jump }

/// The frame of a conversation: the log from the top of the page to its foot, and over it the header, and the field with
/// what stands over that. The log learns how much of it they cover, in the same layout: see [LogRoom].
class TalkFrame extends StatelessWidget {
  const TalkFrame({required this.head, required this.log, required this.foot, required this.jump, super.key});
  final Widget head;

  /// Finds its [LogRoom] by [LogRoomOf].
  final Widget log;
  final Widget foot;

  /// Floats over the log, beside its foot, and covers nothing that counts.
  final Widget jump;

  @override
  Widget build(BuildContext context) {
    final color = context.talk.background;
    // The log is as tall as the page, and read and gone through after the header all the same.
    Widget part(_Part id, int order, Widget child) => LayoutId(
      id: id,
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
    return BackdropGroup(
      child: FocusTraversalGroup(
        policy: OrderedTraversalPolicy(),
        child: CustomMultiChildLayout(
          delegate: _Frame(),
          children: [
            part(_Part.log, 1, log),
            LayoutId(
              id: _Part.headFade,
              child: Fades.top(color: color),
            ),
            LayoutId(
              id: _Part.footFade,
              child: Fades.foot(color: color),
            ),
            part(_Part.jump, 2, jump),
            part(_Part.head, 0, head),
            part(_Part.foot, 3, foot),
          ],
        ),
      ),
    );
  }
}

class _Frame extends MultiChildLayoutDelegate {
  /// The light over the field reaches this much more than the field.
  static const _over = 26.0;

  @override
  void performLayout(Size size) {
    final wide = BoxConstraints(minWidth: size.width, maxWidth: size.width, maxHeight: size.height);
    final head = layoutChild(_Part.head, wide).height;
    // The header stays whole in a window with no room for both.
    final foot = layoutChild(_Part.foot, wide).height;
    layoutChild(_Part.log, _LogConstraints(size, head, foot));
    layoutChild(_Part.headFade, BoxConstraints.tight(Size(size.width, head)));
    final light = min(size.height, foot + _over);
    layoutChild(_Part.footFade, BoxConstraints.tight(Size(size.width, light)));
    positionChild(_Part.footFade, Offset(0, size.height - light));
    positionChild(_Part.foot, Offset(0, size.height - foot));
    final jump = layoutChild(_Part.jump, wide.loosen());
    positionChild(_Part.jump, Offset(size.width - jump.width, size.height - foot - jump.height));
  }

  @override
  bool shouldRelayout(_Frame old) => false;
}

/// The whole of the page, and how much of it is covered.
class _LogConstraints extends BoxConstraints {
  _LogConstraints(super.size, this.top, this.foot) : super.tight();
  final double top;
  final double foot;

  @override
  bool operator ==(Object other) =>
      super == other && other is _LogConstraints && other.top == top && other.foot == foot;

  @override
  int get hashCode => Object.hash(super.hashCode, top, foot);
}

/// Tells [child] its [LogRoom].
class LogRoomOf extends StatelessWidget {
  const LogRoomOf({required this.child, super.key});
  final Widget child;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, room) {
      final (top, foot) = room is _LogConstraints ? (room.top, room.foot) : (0.0, 0.0);
      return LogRoom(height: max(0, room.maxHeight - top - foot), top: top, foot: foot, child: child);
    },
  );
}
