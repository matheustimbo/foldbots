import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../theme/theme.dart';

/// What every button of the app is made of: a press with a finger, a mouse, Enter, Space or a screen
/// reader; the ring of the focus when the keyboard is in use; and the ground under the pointer.
///
/// What does not come back when pressed is not one of these: it is a `Confirm`, which asks twice.
class Press extends StatefulWidget {
  const Press({
    required this.onPress,
    required this.child,
    this.label,
    this.selected,
    this.expanded,
    this.dim = false,
    this.onBegan,
    this.onHold,
    this.focusNode,
    this.color,
    this.hoverColor,
    this.radius = BorderRadius.zero,
    this.focusColor,
    this.focusOutside = false,
    super.key,
  });

  final VoidCallback onPress;
  final Widget child;

  /// What a screen reader says instead of the words inside.
  final String? label;

  /// It is the one open, of its list.
  final bool? selected;

  /// It opens and closes something: whether that is open.
  final bool? expanded;

  /// It says why it does nothing, and a screen reader says that it is off.
  final bool dim;

  /// A finger, a button or a key went down on it, at a time of the engine's clock: zero, of a screen reader, is now. The
  /// press itself comes when it is let go.
  final void Function(Duration at)? onBegan;

  /// Held, or pressed with the other button of a mouse: what opens its menu.
  final VoidCallback? onHold;

  final FocusNode? focusNode;
  final Color? color;
  final Color? hoverColor;
  final BorderRadius radius;
  final Color? focusColor;

  /// The ring goes around it, and not inside: for a small button on a ground of its own.
  final bool focusOutside;

  @override
  State<Press> createState() => _PressState();
}

/// Whether the focus is in a field: on a phone, a keyboard that closes moves everything.
bool isWriting() => FocusManager.instance.primaryFocus?.context?.findAncestorStateOfType<EditableTextState>() != null;

class _PressState extends State<Press> {
  FocusNode? _own;
  FocusNode get _node => widget.focusNode ?? (_own ??= FocusNode(debugLabel: widget.label));
  bool _over = false;
  bool _down = false;
  bool _ring = false;
  bool _byMouse = false;

  @override
  void dispose() {
    _own?.dispose();
    super.dispose();
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    final key = event.logicalKey;
    if (key != LogicalKeyboardKey.enter && key != LogicalKeyboardKey.numpadEnter && key != LogicalKeyboardKey.space) {
      return KeyEventResult.ignored;
    }
    // A key that is held is one press.
    if (event is KeyDownEvent) {
      widget.onBegan?.call(event.timeStamp);
      widget.onPress();
    }
    return KeyEventResult.handled;
  }

  /// The fingers that are down on it. The press is the first one's: a second must not lend it its time.
  final _fingers = <int>{};

  void _fingerDown(PointerDownEvent event) {
    if (_fingers.isEmpty) widget.onBegan?.call(event.timeStamp);
    _fingers.add(event.pointer);
  }

  void _pressed(bool down) => setState(() => _down = down);

  void _tap() {
    // As a browser does. A finger leaves the focus where it was, and nothing takes it from what is being written.
    if (_byMouse && !isWriting()) _node.requestFocus();
    widget.onPress();
  }

  /// A screen reader's press begins and ends at once.
  void _tapAloud() {
    widget.onBegan?.call(Duration.zero);
    widget.onPress();
  }

  @override
  Widget build(BuildContext context) {
    final hover = widget.hoverColor;
    final ground = hover != null && (_over || _down) ? hover : widget.color;
    final hold = widget.onHold;
    return Semantics(
      container: true,
      button: true,
      enabled: !widget.dim,
      label: widget.label,
      selected: widget.selected,
      expanded: widget.expanded,
      excludeSemantics: widget.label != null,
      onTap: _tapAloud,
      onLongPress: hold,
      child: Focus(
        focusNode: _node,
        onKeyEvent: _key,
        onFocusChange: (_) => _showRing(),
        child: MouseRegion(
          cursor: SystemMouseCursors.click,
          onEnter: (_) => setState(() => _over = true),
          onExit: (_) => setState(() => _over = false),
          child: Listener(
            onPointerDown: _fingerDown,
            onPointerUp: (event) => _fingers.remove(event.pointer),
            onPointerCancel: (event) => _fingers.remove(event.pointer),
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              excludeFromSemantics: true,
              onTapDown: (details) {
                _byMouse = details.kind == PointerDeviceKind.mouse;
                _pressed(true);
              },
              onTapUp: (_) => _pressed(false),
              onTapCancel: () => _pressed(false),
              onTap: _tap,
              onLongPress: hold,
              onSecondaryTap: hold,
              child: DecoratedBox(
                decoration: BoxDecoration(color: ground, borderRadius: widget.radius),
                child: DecoratedBox(
                  position: DecorationPosition.foreground,
                  decoration: BoxDecoration(
                    borderRadius: widget.radius,
                    border: _ring
                        ? Border.all(
                            color: widget.focusColor ?? context.fold.color.focus,
                            width: _ringWidth,
                            strokeAlign: widget.focusOutside ? _around : BorderSide.strokeAlignInside,
                          )
                        : null,
                  ),
                  child: widget.child,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  static const _ringWidth = 2.5;

  /// Two pixels away from the button: 1 is a ring that touches it.
  static const _around = 1 + 2 * 2 / _ringWidth;

  void _showRing() {
    final ring = _node.hasPrimaryFocus && FocusManager.instance.highlightMode == FocusHighlightMode.traditional;
    if (ring != _ring) setState(() => _ring = ring);
  }
}
