import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/icon.dart';

/// One of a [RadioGroup], drawn by [builder]. A screen reader says that it is one of a few, and which is chosen; the
/// arrows of the keyboard go from one to the next.
///
/// STAND-IN: `ui/press.dart` has no such semantics.
class PickOne<T> extends StatefulWidget {
  const PickOne({
    required this.value,
    required this.label,
    required this.builder,
    this.enabled = true,
    this.radius = 12,
    super.key,
  });
  final T value;

  /// What a screen reader says. Null: the words inside.
  final String? label;
  final bool enabled;
  final double radius;
  final Widget Function(BuildContext context, {required bool isChosen, required bool isOver}) builder;

  @override
  State<PickOne<T>> createState() => _PickOneState<T>();
}

class _PickOneState<T> extends State<PickOne<T>> {
  final _focus = FocusNode(debugLabel: 'a choice');

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => MergeSemantics(
    child: Semantics(
      label: widget.label,
      enabled: widget.enabled,
      child: RawRadio<T>(
        value: widget.value,
        groupRegistry: RadioGroup.maybeOf<T>(context),
        enabled: widget.enabled,
        toggleable: false,
        autofocus: false,
        focusNode: _focus,
        mouseCursor: WidgetStateProperty.resolveWith(
          (states) => states.contains(WidgetState.disabled) ? SystemMouseCursors.basic : SystemMouseCursors.click,
        ),
        builder: (context, state) {
          final ring = state.states.contains(WidgetState.focused);
          return DecoratedBox(
            position: DecorationPosition.foreground,
            decoration: BoxDecoration(
              borderRadius: BorderRadius.all(Radius.circular(widget.radius)),
              border: ring ? Border.all(color: context.talk.strong, width: 2.5) : null,
            ),
            child: ExcludeSemantics(
              excluding: widget.label != null,
              child: widget.builder(
                context,
                isChosen: state.value ?? false,
                isOver: state.states.contains(WidgetState.hovered),
              ),
            ),
          );
        },
      ),
    ),
  );
}

/// Choices of one thing, under a name that a screen reader says.
class Choices<T> extends StatelessWidget {
  const Choices({required this.label, required this.value, required this.onPick, required this.child, super.key});
  final String label;
  final T? value;
  final ValueChanged<T> onPick;
  final Widget child;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    explicitChildNodes: true,
    label: label,
    child: RadioGroup<T>(
      groupValue: value,
      onChanged: (value) {
        if (value != null) onPick(value);
      },
      child: child,
    ),
  );
}

/// One choice of a [Picks]. [locked]: why it cannot be chosen.
typedef Pick<T> = ({T value, String name, Widget says, String? locked});

/// One choice among a few, each with what it means.
class Picks<T> extends StatelessWidget {
  const Picks({
    required this.label,
    required this.value,
    required this.picks,
    required this.onPick,
    this.ground,
    super.key,
  });
  final String label;
  final T? value;
  final List<Pick<T>> picks;
  final ValueChanged<T> onPick;

  /// Under the one that is chosen.
  final Color? ground;

  @override
  Widget build(BuildContext context) => Choices<T>(
    label: label,
    value: value,
    onPick: onPick,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 2,
      children: [
        for (final pick in picks)
          PickOne<T>(
            key: ValueKey(pick.value),
            value: pick.value,
            label: null,
            enabled: pick.locked == null,
            builder: (context, {required isChosen, required isOver}) =>
                _Pick(pick: pick, isChosen: isChosen, ground: ground),
          ),
      ],
    ),
  );
}

class _Pick<T> extends StatelessWidget {
  const _Pick({required this.pick, required this.isChosen, required this.ground});
  final Pick<T> pick;
  final bool isChosen;
  final Color? ground;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final talk = context.talk;
    final locked = pick.locked;
    final hint = TextStyles.hint.copyWith(color: talk.support);
    return DecoratedBox(
      decoration: BoxDecoration(
        color: isChosen ? ground ?? color.sheet : null,
        borderRadius: const BorderRadius.all(Radius.circular(12)),
        border: isChosen ? Border.all(color: color.line, width: 1.5) : null,
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(10, 10, 10, 11),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox.square(
              dimension: 22,
              child: locked != null
                  ? Center(child: PicIcon(Pic.lock, size: 19, stroke: 1.9, color: talk.support))
                  : DecoratedBox(
                      decoration: BoxDecoration(
                        shape: BoxShape.circle,
                        border: Border.all(color: isChosen ? talk.strong : color.line, width: isChosen ? 6.5 : 2),
                      ),
                    ),
            ),
            const SizedBox(width: 13),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(pick.name, style: TextStyles.strong.copyWith(color: locked == null ? color.text : talk.support)),
                  DefaultTextStyle.merge(style: hint, child: pick.says),
                  if (locked != null)
                    Padding(
                      padding: const EdgeInsets.only(top: 5),
                      child: Text(locked, style: TextStyles.hint.copyWith(color: color.text)),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
