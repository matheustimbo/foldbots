import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';

/// Around the whole app: a tap of a finger outside the field that has the keyboard closes it, on a phone. The tap still
/// does what it does, and a finger that scrolls closes nothing. A mouse does as Flutter has it.
///
/// Every field asks here by itself. What belongs to one, and is not outside, is in a [FieldGround].
class TapClosesKeyboard extends StatelessWidget {
  const TapClosesKeyboard({required this.child, super.key});
  final Widget child;

  static final _actions = <Type, Action<Intent>>{
    EditableTextTapOutsideIntent: _FingerDown(),
    EditableTextTapUpOutsideIntent: _FingerUp(),
  };

  @override
  Widget build(BuildContext context) => NotificationListener<ScrollEndNotification>(
    onNotification: (_) {
      _stopped = true;
      scheduleMicrotask(() => _stopped = false);
      return false;
    },
    child: Actions(actions: _actions, child: child),
  );
}

/// What belongs to a field: a tap on it leaves the keyboard.
class FieldGround extends StatelessWidget {
  const FieldGround({required this.child, this.holds = true, super.key});

  /// Whether it is so now.
  final bool holds;
  final Widget child;

  @override
  Widget build(BuildContext context) => TextFieldTapRegion(enabled: holds && _isPhone, child: child);
}

bool get _isPhone => defaultTargetPlatform == TargetPlatform.android || defaultTargetPlatform == TargetPlatform.iOS;

/// The fingers that went down outside a field and did not move since: where, and how far each may go and be no scroll.
final _still = <int, ({Offset from, double slop})>{};

/// A scroll ended in the event of now. When a finger goes down, what it stopped hears of it before the field does.
bool _stopped = false;

class _FingerDown extends Action<EditableTextTapOutsideIntent> {
  @override
  void invoke(EditableTextTapOutsideIntent intent) {
    final PointerDownEvent(:kind, :pointer, :position, :viewId) = intent.pointerDownEvent;
    if (!_isPhone || kind == PointerDeviceKind.mouse) {
      callingAction?.invoke(intent);
    } else if (pointer == 0) {
      // A screen reader's press, which never comes up. No finger has this number.
      intent.focusNode.unfocus();
    } else if (!_stopped && !_still.containsKey(pointer)) {
      final view = WidgetsBinding.instance.platformDispatcher.view(id: viewId);
      final settings = view == null ? null : DeviceGestureSettings.fromView(view);
      _still[pointer] = (from: position, slop: computeHitSlop(kind, settings));
      GestureBinding.instance.pointerRouter.addRoute(pointer, _follow);
    }
  }

  static void _follow(PointerEvent event) {
    final isOver = event is PointerUpEvent || event is PointerCancelEvent;
    final (:from, :slop) = _still[event.pointer]!;
    if (!isOver && (event.position - from).distance <= slop) return;
    _still.remove(event.pointer);
    GestureBinding.instance.pointerRouter.removeRoute(event.pointer, _follow);
  }
}

/// This comes before the press of what is under the finger, so a press that gives the focus to a field has the last word.
class _FingerUp extends Action<EditableTextTapUpOutsideIntent> {
  @override
  void invoke(EditableTextTapUpOutsideIntent intent) {
    if (_still.containsKey(intent.pointerUpEvent.pointer)) intent.focusNode.unfocus();
  }
}
