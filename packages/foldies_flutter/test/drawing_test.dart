import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:foldies_flutter/src/engine/drawing.dart';
import 'package:foldies_flutter/src/engine/engine.dart';
import 'package:foldies_flutter/src/engine/geometry_types.dart';
import 'package:foldies_flutter/src/engine/look.dart';
import 'package:foldies_flutter/src/engine/outline.dart';
import 'package:foldies_flutter/src/engine/random.dart';
import 'package:foldies_flutter/src/generated/geometry.g.dart';
import 'package:foldies_flutter/src/generated/keys.g.dart';
import 'package:foldies_flutter/src/generated/look.g.dart';

typedef Json = Map<String, Object?>;

/// The TypeScript painter writes two decimals, so this is all its rounding can explain.
const tolerance = 0.005 + 1e-9;

List<double> numbers(Object? text) => [
  for (final m in RegExp(r'-?\d+(?:\.\d+)?').allMatches('$text')) double.parse(m[0]!),
];

void expectNumbers(Object? written, List<double> drawn, String where) {
  final expected = numbers(written);
  expect(drawn, hasLength(expected.length), reason: where);
  for (final (i, value) in expected.indexed) {
    expect(drawn[i], closeTo(value, tolerance), reason: '$where, number $i');
  }
}

void expectPath(Object? written, List<Cubic> drawn, String where) => expectNumbers(written, [
  if (drawn.isNotEmpty) ...drawn.first.take(2),
  for (final s in drawn) ...s.skip(2),
], where);

String hex(int color) => '#${(color & 0xffffff).toRadixString(16).padLeft(6, '0')}';

void main() {
  final file = jsonDecode(File('test/data/drawing.json').readAsStringSync()) as Json;
  final cases = (file['cases']! as List<Object?>).cast<Json>();

  test('draws the numbers the TypeScript painter writes', () {
    for (final (i, c) in cases.indexed) {
      final look = FoldieLook.parse(c['look']);
      final size = (c['size']! as num).toDouble();
      final state = FoldieState.values.byName(c['state']! as String);
      final engine = FoldieEngine(
        state: state,
        temperament: look.temperament,
        size: size,
        now: 0,
        random: seeded(c['seed']! as int),
      );
      for (final name in (c['hold']! as List<Object?>).cast<String>()) {
        engine.hold(FoldieModifier.values.byName(name), true, 0, reduced: false);
      }
      for (final name in (c['react']! as List<Object?>).cast<String>()) {
        engine.react(FoldieReaction.values.byName(name), 0, reduced: false);
      }
      late Frame frame;
      for (var n = 0; n < (c['ticks']! as int); n++) {
        frame = engine.tick(n * 16, 0.016, reduced: false, target: null);
      }
      final d = Drawing(look, small: mouthless(size))..draw(frame);
      final parts = (c['parts']! as Json).cast<String, Json>();
      String at(String part) => 'case $i, ${look.shape.name} ${state.name}, $part';
      Object? of(String part, String attribute) => parts[part]![attribute];

      expectNumbers(of('body', 'transform'), [
        ...[d.bodyX, d.bodyY, d.spin.remainder(360), 50, 55, d.tilt, 50, 91, 50, 91],
        ...[d.scaleX, d.scaleY, -50, -91],
      ], at('body'));
      final paths = folded(look.shape, d.foldedTo);
      expectPath(of('skin', 'd'), paths.sheet, at('skin'));
      expectPath(of('fold', 'd'), paths.flap, at('fold'));
      expect(hex(d.skin), (of('skin', 'fill')! as String).toLowerCase(), reason: at('skin'));
      expect(hex(d.fold), (of('fold', 'fill')! as String).toLowerCase(), reason: at('fold'));
      if (parts['trim'] case final trim?) {
        final path = look.cheek == FoldieCheek.crease ? creaseOf(look.shape) : bandOf(look.shape);
        expectPath(trim['d'], path, at('trim'));
        expect(hex(d.trim), trim['fill'], reason: at('trim'));
      }

      expectNumbers(of('face', 'transform'), [d.faceX, d.faceY], at('face'));
      for (final side in [0, 1]) {
        final gap = side == 0 ? -d.shape.eyeGap : d.shape.eyeGap;
        final transform = [d.gazeX + gap, d.gazeY, d.eyeScaleX, d.eyeScaleY];
        expectNumbers(of('eye$side', 'transform'), transform, at('eye$side'));
        final drawn = d.drawnEyes;
        final pupil = parts['pupil$side']!;
        expect(pupil['visibility'], drawn == null ? 'visible' : 'hidden', reason: at('pupil'));
        if (d.eye is StrokeEye) {
          expectNumbers(pupil['d'], [0, -d.strokeHalf, d.strokeHalf], at('pupil$side'));
        }
        final path = drawn == null ? '' : (side == 0 ? drawn.left : drawn.right);
        expect(of('drawnEye$side', 'd'), path, reason: at('drawnEye$side'));
        if (drawn != null) expect(of('drawnEye$side', 'stroke-width'), d.drawnEyeWidth);
      }
      if (parts['worn'] case final worn?) {
        expectNumbers(worn['transform'], [d.gazeX, d.gazeY], at('worn'));
        if (look.cheek == FoldieCheek.brows) {
          final gap = d.shape.eyeGap;
          expectNumbers(worn['d'], [
            for (final (x, ends) in [(-gap, geometry.browLeft), (gap, geometry.browRight)])
              for (final (ex, ey) in [d.browEnd(ends.$1), d.browEnd(ends.$2)]) ...[x + ex, ey],
          ], at('brows'));
        }
      }

      if (parts['mouth'] case final mouth?) {
        expectNumbers(mouth['transform'], [d.mouthX, geometry.mouthY], at('mouth'));
        final line = d.mouthEllipse == null ? d.mouth : null;
        expectNumbers(of('mouthLine', 'd'), [
          if (line case StrokeMouth(:final from, :final control, :final to)) ...[
            ...[from.$1, from.$2, control.$1, control.$2 + d.mouthBend, to.$1, to.$2],
          ],
        ], at('mouthLine'));
        final dot = parts['mouthDot']!;
        expect(dot['visibility'], d.mouthEllipse == null ? 'hidden' : 'visible', reason: at('dot'));
        if (d.mouthEllipse case (final rx, final ry)) {
          expectNumbers('${dot['rx']} ${dot['ry']}', [rx, ry], at('mouthDot'));
        }
      } else {
        expect(d.small, isTrue, reason: at('mouth'));
      }

      expectNumbers(of('sleep', 'opacity'), [d.sleepOpacity], at('sleep'));
      if (d.sleepOpacity > 0) expectNumbers(of('sleep', 'transform'), [0, d.sleepY], at('sleep'));
    }
  });

  test('the recorded cases cover every value of every part, and every state', () {
    final looks = [for (final c in cases) FoldieLook.parse(c['look'])];
    expect(looks.map((l) => l.shape).toSet(), FoldieShape.values.toSet());
    expect(looks.map((l) => l.paint).toSet(), FoldiePaint.values.toSet());
    expect(looks.map((l) => l.eyes).toSet(), FoldieEyes.values.toSet());
    expect(looks.map((l) => l.mouth).toSet(), FoldieMouth.values.toSet());
    expect(looks.map((l) => l.cheek).toSet(), FoldieCheek.values.toSet());
    expect(cases.map((c) => c['state']).toSet(), hasLength(FoldieState.values.length));
  });
}
