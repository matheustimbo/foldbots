import 'package:flutter_test/flutter_test.dart';
import 'package:foldies_flutter/src/engine/engine.dart';
import 'package:foldies_flutter/src/engine/random.dart';
import 'package:foldies_flutter/src/generated/keys.g.dart';
import 'package:foldies_flutter/src/generated/look.g.dart';
import 'package:foldies_flutter/src/generated/motion.g.dart';

void main() {
  test('what it calls quiet draws the same, in every state and with every modifier', () {
    // Two parts in a thousand of a box unit, a degree or a scale: nobody sees it.
    const same = 2e-3;
    var seed = 0;
    for (final state in FoldieState.values) {
      for (final modifier in [null, ...FoldieModifier.values]) {
        if (modifier != null && ![null, state].contains(modifiers[modifier.index].onlyIn)) continue;
        for (final size in [48.0, 104.0]) {
          final engine = FoldieEngine(
            state: state,
            temperament: FoldieTemperament.values[seed % 4],
            size: size,
            now: 0,
            random: seeded(seed++),
          );
          if (modifier != null) engine.hold(modifier, true, 0, reduced: false);
          var until = 0.0;
          var held = <double>[];
          EyeShape? eyes;
          for (var now = 0.0; now < 12000; now += 16) {
            final frame = engine.tick(now, 0.016, reduced: false, target: null);
            if (now < until) {
              expect(frame.eyes, eyes);
              for (final (i, value) in held.indexed) {
                final where = '$state $modifier $size px at $now ms: ${Channel.names[i]}';
                expect(frame.values[i], closeTo(value, same), reason: where);
              }
              continue;
            }
            until = engine.quietUntil(now, reduced: false, target: null);
            held = [...frame.values];
            eyes = frame.eyes;
          }
        }
      }
    }
  });
}
