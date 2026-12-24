import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../ui/press.dart';
import '../../ui/still.dart';

/// The second in which no letter answers. A letter that arrives, opens, leaves, shrinks or moves brings its buttons
/// under a finger that is already on its way, or the focus, and a double tap has a second half. For [answerGuard] after
/// that was on screen, no button or option of any letter does anything. What counts is when the owner pressed, and not
/// when a busy app heard of it. The client has a guard of its own of the same length, for what no screen can see.
final class LetterLock extends ChangeNotifier {
  LetterLock({required this.onRefused}) {
    _still.addListener(_over);
    GestureBinding.instance.pointerRouter.addGlobalRoute(_pointer);
    FocusManager.instance.addEarlyKeyEventHandler(_keyDown);
  }

  /// The owner pressed what does nothing yet.
  final VoidCallback onRefused;

  /// The client's clock, to say to it when a press was made.
  int Function()? clock;

  static final _arrows = {
    LogicalKeyboardKey.arrowUp,
    LogicalKeyboardKey.arrowDown,
    LogicalKeyboardKey.arrowLeft,
    LogicalKeyboardKey.arrowRight,
  };

  /// Of the letters all together: its key is on no control.
  final _still = Stillness();
  Map<String, Rect> _letters = const {};
  int _moves = 0;
  bool _locked = false;
  Duration? _pressed;
  ({Duration frame, int clock})? _pair;

  bool get isLocked => _locked;

  /// Where each letter is, had the owner not scrolled: after anything may have moved one.
  void look(Map<String, Rect> letters) {
    if (clock case final clock?) {
      _pair = (frame: WidgetsBinding.instance.currentSystemFrameTimeStamp, clock: clock());
    }
    final still = letters.entries.every((at) => samePlace(at.value, _letters[at.key]));
    if (still && letters.length == _letters.length) return;
    _letters = letters;
    _still.watch('${++_moves}');
    if (_locked) return;
    _locked = true;
    FocusManager.instance.addEarlyKeyEventHandler(_key);
    notifyListeners();
  }

  void _over() {
    if (!_locked) return;
    _locked = false;
    FocusManager.instance.removeEarlyKeyEventHandler(_key);
    notifyListeners();
  }

  /// A press went down, at a time of the engine's clock. Zero is now.
  void began(Duration stamp) {
    _pressed = stamp;
    _still.began(stamp);
  }

  /// Notes when each press went down, whatever it is on: a `Confirm` tells nobody.
  void _pointer(PointerEvent event) {
    if (event is PointerDownEvent) _pressed = event.timeStamp;
    if (event is PointerUpEvent || event is PointerCancelEvent) _forgetSoon();
  }

  KeyEventResult _keyDown(KeyEvent event) {
    if (event is KeyDownEvent) {
      _pressed = event.timeStamp;
      // An arrow chooses one of several with no press on it.
      if (_arrows.contains(event.logicalKey)) _still.began(event.timeStamp);
      _forgetSoon();
    }
    return KeyEventResult.ignored;
  }

  /// The press acts at once, before this. What comes later with no finger and no key, as from a screen reader, is now.
  void _forgetSoon() => scheduleMicrotask(() => _pressed = null);

  /// Whether the press that ends now may act. When not, the owner is told.
  bool takes() {
    if (_moves == 0 || _still.saw()) return true;
    onRefused();
    return false;
  }

  /// When the last press was made, on the client's clock. Null: it does not say.
  int? get pressedAt {
    final (pressed, pair) = (_pressed, _pair);
    if (pressed == null || pressed == Duration.zero || pair == null) return null;
    final since = pressed - pair.frame;
    // This platform's presses are on a clock of their own.
    return since.abs() > const Duration(hours: 1) ? null : pair.clock + since.inMilliseconds;
  }

  KeyEventResult _key(KeyEvent event) {
    final key = event.logicalKey;
    final presses =
        key == LogicalKeyboardKey.enter || key == LogicalKeyboardKey.numpadEnter || key == LogicalKeyboardKey.space;
    final at = FocusManager.instance.primaryFocus?.context;
    if (!presses || at == null || isWriting() || at.findAncestorWidgetOfExactType<LockGate>() == null) {
      return KeyEventResult.ignored;
    }
    if (event is KeyDownEvent) onRefused();
    return KeyEventResult.handled;
  }

  @override
  void dispose() {
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_pointer);
    FocusManager.instance.removeEarlyKeyEventHandler(_keyDown);
    if (_locked) FocusManager.instance.removeEarlyKeyEventHandler(_key);
    _still
      ..removeListener(_over)
      ..dispose();
    super.dispose();
  }
}

/// Around what a [LetterLock] keeps still: faint while it does, and a press on it says why nothing happened.
class LockGate extends StatefulWidget {
  const LockGate({required this.lock, required this.child, super.key});
  final LetterLock lock;
  final Widget child;

  @override
  State<LockGate> createState() => _LockGateState();
}

class _LockGateState extends State<LockGate> {
  bool _wentDownEarly = false;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.lock,
    child: widget.child,
    builder: (context, child) {
      final locked = widget.lock.isLocked;
      return Listener(
        onPointerDown: (_) => _wentDownEarly = locked,
        child: GestureDetector(
          excludeFromSemantics: true,
          behavior: HitTestBehavior.translucent,
          onTap: () {
            if (_wentDownEarly) widget.lock.onRefused();
          },
          child: AbsorbPointer(
            absorbing: locked,
            child: Opacity(opacity: locked ? faintOpacity : 1, child: child),
          ),
        ),
      );
    },
  );
}

/// A button of a letter: it does nothing to what the owner did not see under the finger.
class LetterPress extends StatelessWidget {
  const LetterPress({
    required this.lock,
    required this.onPress,
    required this.child,
    this.label,
    this.expanded,
    this.focusNode,
    this.radius = BorderRadius.zero,
    super.key,
  });
  final LetterLock lock;
  final VoidCallback onPress;
  final Widget child;
  final String? label;
  final bool? expanded;
  final FocusNode? focusNode;
  final BorderRadius radius;

  @override
  Widget build(BuildContext context) => Press(
    label: label,
    expanded: expanded,
    focusNode: focusNode,
    radius: radius,
    onBegan: lock.began,
    onPress: () {
      if (lock.takes()) onPress();
    },
    child: child,
  );
}
