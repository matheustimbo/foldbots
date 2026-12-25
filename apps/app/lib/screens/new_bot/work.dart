import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../ui/fold.dart';
import '../../ui/icon.dart';
import '../../ui/picks.dart';
import '../../words/words.dart';
import 'controls.dart';
import 'work_part.dart';

export 'work_part.dart';

/// How a bot works: its strength, how it acts and what it publishes. A value that a newer service sends has no words
/// here, and shows as none chosen.

typedef _Told = ({String name, String says});

T? _known<T extends Object>(Object value) => value is T ? value : null;

/// "Opus 5.6, age direto, pergunta só para enviar".
String workInShort(Work work) {
  final words = t.work;
  String name<T extends Object>(Object value, _Told Function(T) told) => switch (_known<T>(value)) {
    null => '',
    final known => told(known).name,
  };
  return words.all(
    name(work.strength, words.strength.choices),
    name(work.acts, words.acts.choices),
    name(work.publishes, words.publishes.choices),
  );
}

/// What the service lets the owner choose of it.
typedef WorkOffers = ({bool asksFirst, bool publishes});

WorkOffers workOffers(ClientState state) =>
    (asksFirst: offers(state, AbilityKnown.asksFirst), publishes: offers(state, AbilityKnown.publishOnItsOwn));

/// The three rows, each of which opens on its choices.
List<Widget> workFolds({
  required Work work,
  required WorkOffers can,
  required WorkPart? open,
  required ValueChanged<WorkPart?> onOpen,
  required ValueChanged<Work> onChange,
  bool phrased = false,
  Widget? Function(WorkPart part)? lockOn,
}) {
  final words = t.work;
  Widget fold<T extends Object>(
    WorkPart part,
    Pic pic,
    String name, {
    required Object now,
    required List<T> of,
    required _Told Function(T) choices,
    required _Told Function(T) phrases,
    required ValueChanged<T> onPick,
    T? locked,
    String? why,
    String? note,
  }) {
    final value = _known<T>(now);
    final phrase = value == null ? null : phrases(value);
    final lock = lockOn?.call(part);
    final picks = Padding(
      padding: const EdgeInsets.only(left: 13),
      child: Picks<T>(
        label: name,
        value: value,
        onPick: onPick,
        picks: [
          for (final each in of)
            Pick(value: each, name: choices(each).name, says: choices(each).says, locked: each == locked ? why : null),
        ],
      ),
    );
    return Fold(
      key: ValueKey(part),
      icon: pic,
      name: phrased ? phrase?.name ?? name : name,
      says: Text(phrased ? phrase?.says ?? '' : (value == null ? '' : choices(value).name)),
      locked: lock != null,
      open: open == part,
      onToggle: () => onOpen(open == part ? null : part),
      child:
          lock ??
          (note == null
              ? picks
              : Column(crossAxisAlignment: CrossAxisAlignment.stretch, spacing: 8, children: [picks, Hint(note)])),
    );
  }

  final (:strength, :acts, :publishes) = work;
  return [
    fold<StrengthKnown>(
      WorkPart.strength,
      Pic.strength,
      words.strength.name,
      now: strength,
      of: StrengthKnown.values,
      choices: words.strength.choices,
      phrases: words.strength.phrases,
      note: words.strength.note,
      onPick: (value) => onChange((strength: value, acts: acts, publishes: publishes)),
    ),
    fold<ActsKnown>(
      WorkPart.acts,
      Pic.acts,
      words.acts.name,
      now: acts,
      of: ActsKnown.values,
      choices: words.acts.choices,
      phrases: words.acts.phrases,
      locked: can.asksFirst ? null : ActsKnown.asksFirst,
      why: words.acts.locked,
      onPick: (value) => onChange((strength: strength, acts: value, publishes: publishes)),
    ),
    fold<PublishesKnown>(
      WorkPart.publishes,
      Pic.send,
      words.publishes.name,
      now: publishes,
      of: PublishesKnown.values,
      choices: words.publishes.choices,
      phrases: words.publishes.phrases,
      locked: can.publishes ? null : PublishesKnown.onItsOwn,
      why: words.publishes.locked,
      onPick: (value) => onChange((strength: strength, acts: acts, publishes: value)),
    ),
  ];
}
