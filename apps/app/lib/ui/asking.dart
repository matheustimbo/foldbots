import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'keyboard.dart';
import 'press.dart';
import 'still.dart';

/// The one rule that keeps the owner from doing by accident what cannot be taken back: the control asks first, in its
/// own place, and does it only at a second press on what they saw ([Stillness]). A nervous double tap is one press.
/// When the control moves, or what it is about changes, the question is withdrawn and the next press is a first one.
///
/// [AskPress] is its control. A `Confirm` holds a passing one, and most acts need no more. A standing one is for a page
/// that shows a question of its own and a way out of it.
final class Asking extends ChangeNotifier {
  /// It goes away by itself: after [asks], and at a press or a key anywhere else.
  Asking.passing() : this._(answerGuard, passing: true);

  /// It stays while the owner reads, until they answer, press Escape, or [cancel] it.
  Asking.standing() : this._(armed, passing: false);

  Asking._(Duration least, {required this._passing}) {
    _still = Stillness(least: least, onMoved: _moved)..addListener(notifyListeners);
    _refusal = Refusal(_still)..addListener(notifyListeners);
  }

  /// How long a passing question stays with no answer.
  static const asks = Duration(milliseconds: 6000);

  /// How long a passing one says that nothing was done.
  static const tells = Duration(milliseconds: 4000);

  /// How long a standing question was on screen before a press answers it.
  static const armed = Duration(milliseconds: 500);

  final bool _passing;
  late final Stillness _still;
  late final Refusal _refusal;
  final _node = FocusNode(debugLabel: 'the control that asks');

  String? _about;
  String? _first;
  String? _asked;
  bool _withdrawn = false;
  Timer? _over;
  int? _ours;
  bool _listening = false;

  bool get isAsking => _asked != null;

  /// A press now is the owner's yes.
  bool get isReady => isAsking && _still.ready;

  /// It asked a moment ago, and no longer does: nothing was done.
  bool get wasWithdrawn => _withdrawn;

  /// A press does nothing yet, and the control shows it.
  bool get isFaint => _passing ? isAsking && !isReady : _refusal.value;

  /// All of what the act is about, at each build. Null: there is nothing to ask, and the first press does it. [first]:
  /// what the control does before it asks, for one that does something else at times: a press on what it was a moment ago
  /// then does nothing.
  void about(String? about, {String? first}) {
    _about = about;
    _first = first;
    if (_asked != null && _asked != about) _end(withdrawn: true);
    if (_asked == null) _still.watch(first);
  }

  /// The owner goes on without it.
  void stop() {
    if (!isAsking) return;
    _end(withdrawn: _passing);
    notifyListeners();
  }

  /// They said so, and the control that asked takes the focus.
  void cancel() {
    stop();
    _node.requestFocus();
  }

  /// Whether a press now does it, and does not ask.
  bool _acts(bool Function()? loses) => isAsking ? isReady : (_passing ? !(loses?.call() ?? true) : _about == null);

  void _press(BuildContext context, {required VoidCallback onConfirm, VoidCallback? onAsk, bool Function()? loses}) {
    final wasAsking = isAsking;
    final counts = _still.saw();
    final nothingToAsk = _passing ? !(loses?.call() ?? true) : _about == null;
    if (wasAsking && isAsking && counts || nothingToAsk && (_passing || _first == null || counts)) {
      _end(withdrawn: false);
      notifyListeners();
      onConfirm();
      return;
    }
    if (!_passing) {
      // A question that was just withdrawn shows by itself that nothing was done.
      if (wasAsking && !isAsking) return;
      if (wasAsking || _first != null && !counts) return _refusal.say(context);
    }
    onAsk?.call();
    _ask();
  }

  void _ask() {
    _end(withdrawn: false);
    final about = _asked = _about!;
    _still.watchAnew(about, here: _passing);
    if (_passing) _over = Timer(asks, _withdraw);
    FocusManager.instance.addEarlyKeyEventHandler(_key);
    if (_passing) GestureBinding.instance.pointerRouter.addGlobalRoute(_pointer);
    _listening = true;
    // With the focus, Enter is the second press.
    if (!isWriting()) _node.requestFocus();
    notifyListeners();
  }

  void _end({required bool withdrawn}) {
    _asked = null;
    _over?.cancel();
    _withdrawn = withdrawn;
    if (withdrawn && _passing) {
      _over = Timer(tells, () {
        _withdrawn = false;
        notifyListeners();
      });
    }
    _still.watch(_first);
    if (!_listening) return;
    _listening = false;
    FocusManager.instance.removeEarlyKeyEventHandler(_key);
    if (_passing) GestureBinding.instance.pointerRouter.removeGlobalRoute(_pointer);
  }

  void _withdraw() {
    _end(withdrawn: true);
    notifyListeners();
  }

  void _moved() {
    if (!isAsking) return;
    _withdraw();
    if (_passing) return;
    // The way out goes with the question, and must not take the focus with it.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_node.context != null && FocusManager.instance.primaryFocus is FocusScopeNode) _node.requestFocus();
    });
  }

  KeyEventResult _key(KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    if (event.logicalKey == LogicalKeyboardKey.escape) {
      stop();
      return KeyEventResult.handled; // it goes back from here, and not from the page too
    }
    if (_passing && (event.logicalKey == LogicalKeyboardKey.tab || !_node.hasFocus)) _withdraw();
    return KeyEventResult.ignored;
  }

  /// The control hears of a press before this does.
  void _pointer(PointerEvent event) {
    if (event is PointerDownEvent && event.pointer != _ours) _withdraw();
  }

  @override
  void dispose() {
    _end(withdrawn: false);
    _over?.cancel();
    _refusal.dispose();
    _still.dispose();
    _node.dispose();
    super.dispose();
  }
}

/// The control of an [Asking]: a press asks, and the second one is [onConfirm].
class AskPress extends StatelessWidget {
  const AskPress({
    required this.asking,
    required this.onConfirm,
    required this.child,
    this.guard,
    this.onAsk,
    this.loses,
    this.label,
    this.color,
    this.hoverColor,
    this.radius = BorderRadius.zero,
    super.key,
  });

  final Asking asking;
  final ReturnGuard? guard;
  final VoidCallback onConfirm;
  final VoidCallback? onAsk;

  /// Of a passing one: whether there is anything to lose now. Without it there always is, and with nothing one press does.
  final bool Function()? loses;
  final String? label;
  final Color? color;
  final Color? hoverColor;
  final BorderRadius radius;
  final Widget child;

  @override
  Widget build(BuildContext context) => Listener(
    onPointerDown: (event) => asking._ours = event.pointer,
    // A phone's keyboard that closes moves the control, and its question would be taken back.
    child: FieldGround(
      holds: !asking._acts(loses),
      child: Opacity(
        opacity: asking.isFaint ? faintOpacity : 1,
        child: Press(
          key: asking._still.key,
          focusNode: asking._node,
          label: label,
          color: color,
          hoverColor: hoverColor,
          radius: radius,
          onBegan: (stamp) {
            guard?.began(stamp);
            asking._still.began(stamp);
          },
          onPress: () {
            if (guard?.allows ?? true) asking._press(context, onConfirm: onConfirm, onAsk: onAsk, loses: loses);
          },
          child: child,
        ),
      ),
    ),
  );
}
