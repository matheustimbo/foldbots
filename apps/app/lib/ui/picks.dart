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
  const Picks({
    required this.label,
    required this.value,
    required this.picks,
    required this.onPick,
    this.chosenColor,
    this.plain = false,
    super.key,
  });

  /// What the choice is about, for a screen reader.
  final String label;

  /// Null: none is chosen.
  final T? value;
  final List<Pick<T>> picks;
  final ValueChanged<T> onPick;

  /// The ground of the one that is chosen. Null: a sheet's.
  final Color? chosenColor;

  /// The one that is chosen has only its mark, and no ground.
  final bool plain;

  static const _radius = BorderRadius.all(Radius.circular(12));

  @override
  Widget build(BuildContext context) => Radios<T>(
    label: label,
    value: value,
    onPick: onPick,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      spacing: 2,
      children: [
        for (final pick in picks)
          if (pick.locked == null)
            RadioPress<T>(
              key: ValueKey(pick.value),
              value: pick.value,
              radius: _radius,
              chosenColor: plain ? null : chosenColor ?? context.fold.color.sheet,
              builder: (context, {required chosen}) => _Inside(pick: pick, chosen: chosen, ring: chosen && !plain),
            )
          else
            Semantics(
              key: ValueKey(pick.value),
              container: true,
              enabled: false,
              inMutuallyExclusiveGroup: true,
              checked: value == pick.value,
              child: _Inside(pick: pick, chosen: value == pick.value, ring: false),
            ),
      ],
    ),
  );
}

class _Inside extends StatelessWidget {
  const _Inside({required this.pick, required this.chosen, required this.ring});
  final Pick<Object> pick;
  final bool chosen;
  final bool ring;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final talk = context.talk;
    final locked = pick.locked;
    return DecoratedBox(
      decoration: BoxDecoration(
        borderRadius: Picks._radius,
        border: ring ? Border.all(color: color.line, width: 1.5) : null,
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(10, 10, 10, 11),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(
              width: 24 + 11,
              child: Align(
                alignment: Alignment.topLeft,
                heightFactor: 1,
                child: SizedBox.square(
                  dimension: 22,
                  child: locked != null
                      ? Center(child: PicIcon(Pic.lock, size: 19, stroke: 1.9, color: talk.support))
                      : DecoratedBox(
                          decoration: BoxDecoration(
                            shape: BoxShape.circle,
                            border: chosen
                                ? Border.all(color: talk.strong, width: 6.5)
                                : Border.all(color: color.line, width: 2),
                          ),
                        ),
                ),
              ),
            ),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(pick.name, style: TextStyles.strong.copyWith(color: locked == null ? color.text : talk.support)),
                  Text(pick.says, style: TextStyles.hint.copyWith(color: talk.support)),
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
