import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:foldies_flutter/src/engine/engine.dart';
import 'package:foldies_flutter/src/engine/random.dart';
import 'package:foldies_flutter/src/generated/keys.g.dart';
import 'package:foldies_flutter/src/generated/look.g.dart';

typedef Json = Map<String, Object?>;

/// The recorded value of a column at a tick. A column with one value throughout is stored once.
Object? column(Object? stored, int i) => stored is List ? stored[i] : stored;
double number(Object? v) => (v! as num).toDouble();
Target? point(Object? v) => v == null ? null : (dx: number((v as Json)['dx']), dy: number(v['dy']));

/// Replays a case and returns the first difference from its recorded frames, or null, and tells
/// [gap] of every numeric difference.
String? replay(Json c, double tolerance, int stepMs, void Function(double) gap) {
  var reduced = c['reduced']! as bool;
  Target? target;
  final engine = FoldieEngine(
    state: FoldieState.values.byName(c['state']! as String),
    temperament: FoldieTemperament.values.byName(c['temperament']! as String),
    size: number(c['size']),
    now: 0,
    random: seeded(c['seed']! as int),
  );
  final events = (c['events']! as List<Object?>).cast<Json>();
  final frames = c['frames']! as Json;
  final times = (frames['t']! as List<Object?>).cast<int>();
  final channels = frames['channels']! as Json;
  final every = c['every']! as int;
  if (channels.keys.join() != Channel.names.join()) return 'the file records other channels';

  var recorded = 0;
  for (var i = 0, now = 0; now <= (c['until']! as int); i++, now += stepMs) {
    final at = now.toDouble();
    for (final e in events) {
      if (e['at'] != now) continue;
      switch (e['do']) {
        case 'setState':
          engine.setState(FoldieState.values.byName(e['state']! as String), at, reduced: reduced);
        case 'react':
          engine.react(
            FoldieReaction.values.byName(e['name']! as String),
            at,
            reduced: reduced,
            amp: number(e['amp'] ?? 1),
            force: e['force'] == true,
          );
        case 'tap':
          engine.tap(at, reduced: reduced);
        case 'hold':
          final name = FoldieModifier.values.byName(e['name']! as String);
          engine.hold(name, e['on']! as bool, at, reduced: reduced);
        case 'drag':
          engine.setDrag(point(e['offset']));
        case 'fingerLean':
          engine.setFingerLean(number(e['lean']));
        case 'scroll':
          engine.setScroll(number(e['amount']), number(e['direction']));
        case 'target':
          target = point(e['target']);
        case 'reduced':
          reduced = e['reduced']! as bool;
        case 'size':
          engine.setSize(number(e['size']));
        case 'temperament':
          engine.setTemperament(FoldieTemperament.values.byName(e['temperament']! as String));
        case final other:
          return 'unknown event $other';
      }
    }
    final frame = engine.tick(at, stepMs / 1000, reduced: reduced, target: target);
    if (i % every != 0) continue;
    if (times[recorded] != now) return 'frame $recorded is at ${times[recorded]} ms, not $now';
    final exact = {
      'eyes': frame.eyes.name,
      'mouth': frame.mouth?.name,
      'foldColor': frame.foldColor.name,
      'small': frame.small,
      'reactions': engine.reactionCount,
    };
    for (final MapEntry(:key, :value) in exact.entries) {
      final expected = column(frames[key], recorded);
      if (value != expected) return '$key at $now ms: $value, expected $expected';
    }
    final numeric = {
      'foldClose': (frame.foldClose, frames['foldClose']),
      for (final (n, name) in Channel.names.indexed) name: (frame.values[n], channels[name]),
    };
    for (final MapEntry(:key, value: (actual, stored)) in numeric.entries) {
      final expected = number(column(stored, recorded));
      final difference = (actual - expected).abs();
      if (!(difference <= tolerance)) return '$key at $now ms: $actual, expected $expected';
      gap(difference);
    }
    recorded++;
  }
  return recorded == times.length ? null : '$recorded frames, expected ${times.length}';
}

void main() {
  // Written by the TypeScript engine, which its own check holds to this file.
  final file = jsonDecode(File('../foldies/data/fixtures.json').readAsStringSync()) as Json;
  final cases = (file['cases']! as List<Object?>).cast<Json>();
  final stepMs = file['stepMs']! as int;

  // The file's values are rounded to 6 decimals, so half of the last one is all the rounding can
  // explain. The file allows 1e-4; what this engine adds to the rounding is far less.
  const tolerance = 1e-6;

  test('holds the engine closer than the file asks', () {
    expect(tolerance, lessThan(number(file['tolerance'])));
    expect(cases, hasLength(113));
  });

  for (final c in cases) {
    test('replays ${c['name']}', () {
      expect(replay(c, tolerance, stepMs, (_) {}), isNull);
    });
  }

  test('sees a drift past the tolerance', () {
    final c = cases.firstWhere((c) => c['name'] == 'state/working');
    final frames = c['frames']! as Json;
    final channels = {...frames['channels']! as Json, 'bodyTilt': tolerance * 2};
    final nudged = {
      ...c,
      'frames': {...frames, 'channels': channels},
    };
    expect(replay(nudged, tolerance, stepMs, (_) {}), startsWith('bodyTilt at 0 ms'));
  });
}
