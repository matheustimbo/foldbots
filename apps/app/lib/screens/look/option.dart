import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';

/// STAND-IN for the shared single choice with a radio. One choice of the [RadioGroup] around it, with the arrows and the
/// semantics of a radio, and a look of its own.
class Option extends StatefulWidget {
  const Option(this.value, {required this.radius, required this.builder, super.key});
  final ThemeChoice value;

  /// Of the ring of the focus.
  final double radius;
  final Widget Function(BuildContext context, bool isChosen) builder;

  @override
  State<Option> createState() => _OptionState();
}

class _OptionState extends State<Option> {
  late final _focus = FocusNode(debugLabel: 'the choice ${widget.value.name}');

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final group = RadioGroup.maybeOf<ThemeChoice>(context)!;
    return MergeSemantics(
      child: Listener(
        // As in a browser, so that the arrows go on from it.
        onPointerUp: (event) {
          if (event.kind == PointerDeviceKind.mouse) _focus.requestFocus();
        },
        child: RawRadio<ThemeChoice>(
          value: widget.value,
          groupRegistry: group,
          enabled: true,
          toggleable: false,
          autofocus: false,
          focusNode: _focus,
          mouseCursor: const WidgetStatePropertyAll(SystemMouseCursors.click),
          builder: (context, radio) => DecoratedBox(
            position: DecorationPosition.foreground,
            decoration: BoxDecoration(
              borderRadius: BorderRadius.all(Radius.circular(widget.radius)),
              border: radio.states.contains(WidgetState.focused)
                  ? Border.all(color: context.talk.strong, width: 2.5)
                  : null,
            ),
            child: widget.builder(context, group.groupValue == widget.value),
          ),
        ),
      ),
    );
  }
}
