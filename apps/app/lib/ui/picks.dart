import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import 'icon.dart';
import 'press.dart';

/// One of [Picks].
@immutable
class Pick<T extends Object> {
  const Pick({required this.value, required this.name, required this.says, this.locked});
  final T value;
  final String name;

  /// What it means.
  final String says;

  /// Why it cannot be chosen.
  final String? locked;
}

/// One choice among a few, each with what it means.
class Picks<T extends Object> extends StatelessWidget {
  const Picks({required this.label, required this.value, required this.picks, required this.onPick, super.key});

  /// What the choice is about, for a screen reader.
  final String label;

  /// Null: none is chosen.
  final T? value;
  final List<Pick<T>> picks;
  final ValueChanged<T> onPick;

  static const _radius = BorderRadius.all(Radius.circular(12));

  @override
  Widget build(BuildContext context) => Radios<T>(
    label: label,
    value: value,
    onPick: onPick,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final (i, pick) in picks.indexed) ...[
          if (i > 0)
            ColoredBox(
              color: context.fold.color.divider,
              child: const SizedBox(height: Sizes.border),
            ),
          if (pick.locked == null)
            RadioPress<T>(
              key: ValueKey(pick.value),
              value: pick.value,
              radius: _radius,
              builder: (context, {required chosen}) => _Inside(pick: pick, chosen: chosen),
            )
          else
            Semantics(
              key: ValueKey(pick.value),
              container: true,
              enabled: false,
              inMutuallyExclusiveGroup: true,
              checked: value == pick.value,
              child: _Inside(pick: pick, chosen: value == pick.value),
            ),
        ],
      ],
    ),
  );
}

class _Inside extends StatelessWidget {
  const _Inside({required this.pick, required this.chosen});
  final Pick<Object> pick;
  final bool chosen;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final talk = context.talk;
    final locked = pick.locked;
    return ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Sizes.option),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 9),
        child: Row(
          spacing: 12,
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    pick.name,
                    style: TextStyles.choice.copyWith(
                      color: locked != null
                          ? talk.support
                          : chosen
                          ? color.brand
                          : color.text,
                    ),
                  ),
                  Padding(
                    padding: const EdgeInsets.only(top: 2),
                    child: Text(pick.says, style: TextStyles.hint.copyWith(color: talk.support)),
                  ),
                  if (locked != null)
                    Padding(
                      padding: const EdgeInsets.only(top: 5),
                      child: Text(locked, style: TextStyles.hint.copyWith(color: color.text)),
                    ),
                ],
              ),
            ),
            if (locked != null)
              PicIcon(Pic.lock, size: 17, stroke: 1.9, color: talk.support)
            else if (chosen)
              PicIcon(Pic.check, size: 17, color: context.tint),
          ],
        ),
      ),
    );
  }
}
