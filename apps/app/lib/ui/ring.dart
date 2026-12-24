import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

/// Whether what has the focus shows it: for who goes by the keyboard, and not for who pressed with a mouse or a finger.
/// It is `:focus-visible` of a browser.
bool showsRing(FocusNode node) =>
    node.hasPrimaryFocus &&
    FocusManager.instance.highlightMode == FocusHighlightMode.traditional &&
    !(node.context?.getInheritedWidgetOfExactType<_ByKeys>()?.state._pointed ?? false);

/// Notes what the owner last used, for [showsRing]. Around the whole app.
class RingScope extends StatefulWidget {
  const RingScope({required this.child, super.key});
  final Widget child;

  @override
  State<RingScope> createState() => _RingScopeState();
}

class _RingScopeState extends State<RingScope> {
  /// They used no key yet, or pressed something after the last one.
  bool _pointed = true;

  @override
  void initState() {
    super.initState();
    HardwareKeyboard.instance.addHandler(_key);
  }

  @override
  void dispose() {
    HardwareKeyboard.instance.removeHandler(_key);
    super.dispose();
  }

  /// It hears of a key before what has the focus does.
  bool _key(KeyEvent event) {
    final keys = HardwareKeyboard.instance;
    // A shortcut, such as to copy, is not going by the keyboard.
    if (event is KeyDownEvent && !keys.isControlPressed && !keys.isMetaPressed && !keys.isAltPressed) _pointed = false;
    return false;
  }

  @override
  Widget build(BuildContext context) => Listener(
    behavior: HitTestBehavior.translucent,
    onPointerDown: (_) => _pointed = true,
    child: _ByKeys(state: this, child: widget.child),
  );
}

class _ByKeys extends InheritedWidget {
  const _ByKeys({required this.state, required super.child});
  final _RingScopeState state;

  @override
  bool updateShouldNotify(_ByKeys old) => false;
}
