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
  Widget build(BuildContext context) => Actions(actions: _actions, child: child);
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

/// The fingers that went down outside a field and did not move since, and where.
final _still = <int, Offset>{};

class _FingerDown extends Action<EditableTextTapOutsideIntent> {
  @override
  void invoke(EditableTextTapOutsideIntent intent) {
    final PointerDownEvent(:kind, :pointer, :position) = intent.pointerDownEvent;
    if (!_isPhone || kind == PointerDeviceKind.mouse) {
      callingAction?.invoke(intent);
    } else {
      // A screen reader's press is always the pointer 0, and never comes up.
      if (!_still.containsKey(pointer)) GestureBinding.instance.pointerRouter.addRoute(pointer, _follow);
      _still[pointer] = position;
    }
  }

  static void _follow(PointerEvent event) {
    final isOver = event is PointerUpEvent || event is PointerCancelEvent;
    if (!isOver && (event.position - _still[event.pointer]!).distance <= kTouchSlop) return;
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
