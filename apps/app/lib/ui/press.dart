import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import 'ring.dart';

/// What a press is for a screen reader.
enum PressKind {
  button,

  /// One of a few, of which one is chosen. See [RadioPress].
  radio,

  /// What is checked or not. See [CheckPress].
  check,

  /// What is on or off, and does what it says at once. See [SwitchPress].
  onOff,

  /// What shows one part of a page. Around its tabs goes a `Semantics` with the role of a tab bar.
  tab,
}

/// What every button of the app is made of: a press with a finger, a mouse, Enter, Space or a screen
/// reader; the ring of the focus when the keyboard is in use; and the ground under the pointer.
///
/// What does not come back when pressed is not one of these: it is a `Confirm`, which asks twice.
class Press extends StatefulWidget {
  const Press({
    required this.onPress,
    required this.child,
    this.label,
    this.hint,
    this.kind = PressKind.button,
    this.selected,
    this.expanded,
    this.dim = false,
    this.onBegan,
    this.onHold,
    this.onGround,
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

  /// What a screen reader says after the words.
  final String? hint;
  final PressKind kind;

  /// It is the one open, of its list; or the one chosen, of its radios or tabs; or it is checked.
  final bool? selected;

  /// It opens and closes something: whether that is open.
  final bool? expanded;

  /// It says why it does nothing, and a screen reader says that it is off.
  final bool dim;

  /// A finger, a button or a key went down on it, at a time of the engine's clock: zero, of a screen reader, is now. The
  /// press itself comes when it is let go.
  final void Function(Duration at)? onBegan;

  /// Held by a finger, pressed with the other button of a mouse, or the menu key: what opens its menu.
  final VoidCallback? onHold;

  /// The pointer came over it or a finger went down on it, and it has its [hoverColor]; or no more.
  final ValueChanged<bool>? onGround;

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

  /// The browser shows no menu of its own while the pointer is over what has one.
  bool _hasOwnMenu = false;

  /// It is leaving the screen: a finger that is down on it is taken off it then, and nothing may be built for that.
  bool _leaving = false;

  @override
  void deactivate() {
    _leaving = true;
    _ownMenu(false);
    super.deactivate();
  }

  @override
  void activate() {
    super.activate();
    _leaving = false;
  }

  @override
  void dispose() {
    _own?.dispose();
    super.dispose();
  }

  /// iOS and macOS have no word for the radio that is checked: they say the one that is selected.
  static bool get _saysSelected =>
      !kIsWeb && (defaultTargetPlatform == TargetPlatform.iOS || defaultTargetPlatform == TargetPlatform.macOS);

  bool get _isChecked => widget.kind == PressKind.radio || widget.kind == PressKind.check;
  bool get _isSwitch => widget.kind == PressKind.onOff;

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    // Who pressed it with a mouse goes on by the keyboard.
    _showRing();
    final key = event.logicalKey;
    final isMenu =
        key == LogicalKeyboardKey.contextMenu ||
        key == LogicalKeyboardKey.f10 && HardwareKeyboard.instance.isShiftPressed;
    if (isMenu && widget.onHold != null) {
      if (event is KeyDownEvent) widget.onHold!();
      return KeyEventResult.handled;
    }
    final enter = key == LogicalKeyboardKey.enter || key == LogicalKeyboardKey.numpadEnter;
    // As in a browser, Enter chooses no radio and checks no box.
    if (enter ? _isChecked : key != LogicalKeyboardKey.space) return KeyEventResult.ignored;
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

  void _pressed(bool down) => _ground(() => _down = down);

  void _ground(VoidCallback change) {
    if (_leaving) return;
    final was = _over || _down;
    setState(change);
    final has = _over || _down;
    if (has != was) widget.onGround?.call(has);
  }

  void _ownMenu(bool has) {
    if (!kIsWeb || has == _hasOwnMenu) return;
    _hasOwnMenu = has;
    unawaited(has ? BrowserContextMenu.disableContextMenu() : BrowserContextMenu.enableContextMenu());
  }

  void _hovers(bool over) {
    _ownMenu(over && widget.onHold != null);
    _ground(() => _over = over);
  }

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
    final radio = widget.kind == PressKind.radio;
    return Semantics(
      container: true,
      button: widget.kind == PressKind.button ? true : null,
      role: widget.kind == PressKind.tab ? SemanticsRole.tab : null,
      inMutuallyExclusiveGroup: radio ? true : null,
      checked: _isChecked ? widget.selected ?? false : null,
      toggled: _isSwitch ? widget.selected ?? false : null,
      enabled: !widget.dim,
      label: widget.label,
      hint: widget.hint,
      selected: _isChecked
          ? (radio && _saysSelected ? widget.selected ?? false : null)
          : _isSwitch
          ? null
          : widget.selected,
      expanded: widget.expanded,
      excludeSemantics: widget.label != null,
      onTap: _tapAloud,
      onLongPress: hold,
      child: Focus(
        focusNode: _node,
        onKeyEvent: _key,
        onFocusChange: (_) => _showRing(),
        child: MouseRegion(
          cursor: widget.dim ? MouseCursor.defer : SystemMouseCursors.click,
          onEnter: (_) => _hovers(true),
          onExit: (_) => _hovers(false),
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
              onSecondaryTap: hold,
              child: _Held(
                onHold: hold,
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
      ),
    );
  }

  static const _ringWidth = 2.5;

  /// Two pixels away from the button: 1 is a ring that touches it.
  static const _around = 1 + 2 * 2 / _ringWidth;

  void _showRing() {
    final ring = showsRing(_node);
    if (ring != _ring) setState(() => _ring = ring);
  }
}

/// Held by a finger. Of a mouse that is only a slow press.
class _Held extends StatelessWidget {
  const _Held({required this.onHold, required this.child});
  final VoidCallback? onHold;
  final Widget child;

  @override
  Widget build(BuildContext context) => onHold == null
      ? child
      : GestureDetector(
          excludeFromSemantics: true,
          supportedDevices: const {
            PointerDeviceKind.touch,
            PointerDeviceKind.stylus,
            PointerDeviceKind.invertedStylus,
            PointerDeviceKind.unknown,
          },
          onLongPress: onHold,
          child: child,
        );
}

/// Around the [RadioPress]es of one choice. The arrows of the keyboard choose, and Tab comes to the one chosen.
class Radios<T extends Object> extends StatelessWidget {
  const Radios({required this.label, required this.value, required this.onPick, required this.child, super.key});

  /// What the choice is about, for a screen reader.
  final String label;

  /// Null: none is chosen.
  final T? value;
  final ValueChanged<T> onPick;
  final Widget child;

  @override
  Widget build(BuildContext context) => RadioGroup<T>(
    groupValue: value,
    onChanged: (value) {
      if (value != null && value != this.value) onPick(value);
    },
    child: Semantics(label: label, child: child),
  );
}

/// One of the choices of a [Radios].
class RadioPress<T extends Object> extends StatefulWidget {
  const RadioPress({
    required this.value,
    required this.builder,
    this.label,
    this.onBegan,
    this.focusNode,
    this.color,
    this.chosenColor,
    this.hoverColor,
    this.radius = BorderRadius.zero,
    super.key,
  });

  final T value;
  final Widget Function(BuildContext context, {required bool chosen}) builder;

  /// What a screen reader says instead of the words inside.
  final String? label;

  /// As of a [Press].
  final void Function(Duration at)? onBegan;
  final FocusNode? focusNode;
  final Color? color;

  /// Its ground while it is the one chosen. Null: [color].
  final Color? chosenColor;
  final Color? hoverColor;
  final BorderRadius radius;

  @override
  State<RadioPress<T>> createState() => _RadioPressState<T>();
}

class _RadioPressState<T extends Object> extends State<RadioPress<T>> with RadioClient<T> {
  FocusNode? _own;
  @override
  FocusNode get focusNode => widget.focusNode ?? (_own ??= FocusNode(debugLabel: 'a choice'));
  @override
  bool get tristate => false;
  @override
  bool get enabled => true;
  @override
  T get radioValue => widget.value;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    registry = RadioGroup.maybeOf<T>(context);
  }

  @override
  void dispose() {
    registry = null;
    _own?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final group = RadioGroup.maybeOf<T>(context)!;
    final chosen = group.groupValue == widget.value;
    return Press(
      kind: PressKind.radio,
      selected: chosen,
      onPress: () => group.onChanged(widget.value),
      label: widget.label,
      onBegan: widget.onBegan,
      focusNode: focusNode,
      focusColor: context.talk.strong,
      color: chosen ? widget.chosenColor ?? widget.color : widget.color,
      hoverColor: chosen ? null : widget.hoverColor,
      radius: widget.radius,
      child: widget.builder(context, chosen: chosen),
    );
  }
}

/// What is checked or not, by itself.
class CheckPress extends StatelessWidget {
  const CheckPress({
    required this.checked,
    required this.onToggle,
    required this.child,
    this.label,
    this.hint,
    this.dim = false,
    this.onBegan,
    this.focusNode,
    this.color,
    this.hoverColor,
    this.radius = BorderRadius.zero,
    super.key,
  });

  final bool checked;

  /// With what it is to be from now on.
  final ValueChanged<bool> onToggle;
  final Widget child;

  /// What a screen reader says instead of the words inside.
  final String? label;

  /// What a screen reader says after the words.
  final String? hint;

  /// It cannot change now, and a press does nothing.
  final bool dim;

  /// As of a [Press].
  final void Function(Duration at)? onBegan;
  final FocusNode? focusNode;
  final Color? color;
  final Color? hoverColor;
  final BorderRadius radius;

  @override
  Widget build(BuildContext context) => Press(
    kind: PressKind.check,
    selected: checked,
    onPress: dim ? () {} : () => onToggle(!checked),
    label: label,
    hint: hint,
    dim: dim,
    onBegan: onBegan,
    focusNode: focusNode,
    focusColor: context.talk.strong,
    color: color,
    hoverColor: dim ? null : hoverColor,
    radius: radius,
    child: child,
  );
}

/// What is on or off, with its words and the switch at their end.
class SwitchPress extends StatelessWidget {
  const SwitchPress({required this.on, required this.onToggle, required this.child, super.key});
  final bool on;

  /// With what it is to be from now on.
  final ValueChanged<bool> onToggle;
  final Widget child;

  static const _width = 46.0;
  static const _thumb = 22.0;
  static const _onGround = Color(0xFF387BC1);

  @override
  Widget build(BuildContext context) {
    final time = Motion.of(context, Motion.grow);
    return Press(
      kind: PressKind.onOff,
      selected: on,
      onPress: () => onToggle(!on),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 15, vertical: 10),
        child: Row(
          children: [
            Expanded(child: child),
            const SizedBox(width: 12),
            AnimatedContainer(
              duration: time,
              width: _width,
              padding: const EdgeInsets.all(3),
              decoration: BoxDecoration(
                color: on ? _onGround : context.fold.color.edge,
                borderRadius: const BorderRadius.all(Radius.circular(20)),
              ),
              child: AnimatedAlign(
                duration: time,
                curve: Curves.ease,
                heightFactor: 1,
                alignment: on ? AlignmentDirectional.centerEnd : AlignmentDirectional.centerStart,
                child: const DecoratedBox(
                  decoration: BoxDecoration(
                    shape: BoxShape.circle,
                    color: Color(0xFFFFFFFF),
                    boxShadow: [BoxShadow(color: Color(0x22000000), offset: Offset(0, 1), blurRadius: 5)],
                  ),
                  child: SizedBox.square(dimension: _thumb),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
