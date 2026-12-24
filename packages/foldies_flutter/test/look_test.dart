import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

const bento = FoldieLook(
  shape: FoldieShape.ears,
  paint: FoldiePaint.peach,
  eyes: FoldieEyes.round,
  mouth: FoldieMouth.smile,
  cheek: FoldieCheek.spot,
  temperament: FoldieTemperament.calm,
);

typedef Json = Map<String, Object?>;
Json get stored => jsonDecode(bento.toJson()) as Json;

Matcher refused([Object? message]) =>
    throwsA(isA<FormatException>().having((e) => e.message, 'message', message ?? anything));

const parts = ['shape', 'paint', 'eyes', 'mouth', 'cheek', 'temperament'];

void main() {
  test('has as many looks as the approved closed sets make', () {
    expect(lookCount, 69120);
  });

  test('reads back what it writes, always in the same key order', () {
    expect(FoldieLook.fromJson(bento.toJson()), bento);
    expect(
      bento.toJson(),
      '{"version":2,"shape":"ears","paint":"peach","eyes":"round","mouth":"smile",'
      '"cheek":"spot","temperament":"calm"}',
    );
  });

  test('refuses a part outside its set, or missing', () {
    for (final part in parts) {
      expect(() => FoldieLook.parse({...stored, part: 'glitter'}), refused(contains(part)));
      expect(() => FoldieLook.parse(stored..remove(part)), refused(contains(part)));
    }
  });

  test('refuses unknown fields, other versions and what is no object', () {
    expect(() => FoldieLook.parse({...stored, 'hat': 'top'}), refused('unknown field "hat"'));
    expect(() => FoldieLook.parse({...stored, 'version': 3}), refused());
    expect(() => FoldieLook.parse(null), refused());
    expect(() => FoldieLook.parse([stored]), refused());
    expect(() => FoldieLook.fromJson('{'), refused());
  });

  test('refuses stored input over the byte limit before parsing it', () {
    const tooLong = 'a stored look is at most $lookJsonMaxBytes bytes';
    expect(() => FoldieLook.fromJson(' ' * lookJsonMaxBytes + bento.toJson()), refused(tooLong));
    expect(() => FoldieLook.fromJson('é' * 600), refused(tooLong));
    final most = ' ' * (lookJsonMaxBytes - bento.toJson().length) + bento.toJson();
    expect(FoldieLook.fromJson(most), bento);
  });

  group('a version 1 look', () {
    const old = {
      'version': 1,
      'shape': 'cat',
      'paint': 'grape',
      'eyes': 'star',
      'mouth': 'double',
      'cheek': 'freckles',
      'temperament': 'shy',
    };
    final table =
        (jsonDecode(File('../foldies/data/look-v1.json').readAsStringSync()) as Json)['parts']!
            as Json;

    test('reads as the look it draws as now, by the shared table', () {
      for (final MapEntry(key: part, value: map) in table.entries) {
        for (final MapEntry(key: from, value: to) in (map! as Json).entries) {
          final now = jsonDecode(FoldieLook.parse({...old, part: from}).toJson()) as Json;
          expect(now[part], to, reason: '$part $from');
          expect(now['version'], 2);
        }
      }
    });

    test('is held to its own sets, and a version 2 look to its own', () {
      expect(() => FoldieLook.parse({...old, 'shape': 'loaf'}), refused());
      expect(() => FoldieLook.parse({...stored, 'shape': 'cat'}), refused());
    });

    test('upgrades part by part where no version is known', () {
      FoldieLook upgrade(String shape, String eyes) => FoldieLook.upgrade(
        shape: shape,
        paint: 'peach',
        eyes: eyes,
        mouth: 'smile',
        cheek: 'spot',
        temperament: 'calm',
      );
      expect(upgrade('cat', 'sparkle'), bento);
      expect(upgrade('ears', 'round'), bento);
      expect(() => upgrade('glitter', 'round'), refused());
    });
  });

  test('an unknown state is idle', () {
    for (final state in FoldieState.values) {
      expect(stateOrFallback(state.name), state);
    }
    for (final junk in ['sleeping', '', null, 3]) {
      expect(stateOrFallback(junk), FoldieState.idle);
    }
  });
}
