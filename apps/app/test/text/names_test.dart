import 'dart:io';

import 'package:app/text/names.dart';
import 'package:flutter_test/flutter_test.dart';

String _written(int point) => '\\u{${point.toRadixString(16).toUpperCase()}}';

void main() {
  test('the characters nobody sees are those of the React app', () {
    final source = File('../web/src/ui/invisible.ts').readAsStringSync();
    final react = RegExp(r'"((?:\\\\u\{[0-9A-F]+\}-?)+)"').allMatches(source).map((m) => m[1]!).join();
    expect(react, isNotEmpty);
    expect(invisible, react.replaceAll(r'\\', r'\'));
  });

  test('shows a name with no control or invisible character, and keeps an emoji whole', () {
    expect(displayName('\u202EBento\u200B'), 'Bento');
    expect(displayName('Ben\u2066to\u2069\n\u0007'), 'Ben to');
    expect(displayName('Pipa 👩\u200D💻'), 'Pipa 👩\u200D💻');
    expect(displayName('\u200B\u200E'), '');
  });

  test('writes out in full every character the contract asks for', () {
    List<int> range(int from, int to) => [for (var point = from; point <= to; point++) point];
    for (final point in [
      ...range(0x00, 0x1f),
      ...range(0x7f, 0x9f),
      ...[0x2028, 0x2029, 0x061c, 0x200e, 0x200f],
      ...range(0x202a, 0x202e),
      ...range(0x2066, 0x2069),
    ]) {
      expect(inFull('a${String.fromCharCode(point)}b'), 'a${_written(point)}b');
    }
    expect(inFull('ação 👩\u200D💻 日本'), 'ação 👩\u200D💻 日本');
  });

  // Written from the characters' own names, not from the table the app uses.
  const blanks = [
    ...[0x034f, 0x115f, 0x1160, 0x17b4, 0x180b, 0x2800, 0x3164, 0xfe0f, 0xffa0],
    ...[0x13441, 0x13442, 0x16fe4, 0x1d159, 0xe0100, 0xe01ef],
  ];

  test('lets no blank character into a name, a command, a path or a line of a request', () {
    for (final point in blanks) {
      final blank = String.fromCharCode(point);
      expect(displayName('Bento$blank'), 'Bento', reason: _written(point));
      expect(inFull('a${blank}b'), 'a${_written(point)}b');
      expect(exactly('rm$blank-rf'), 'rm${_written(point)}-rf');
    }
  });

  test('writes out in a command every character Unicode says a reader may not see', () {
    final unseen = RegExp(r'[\p{Default_Ignorable_Code_Point}\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Zs}]', unicode: true);
    var count = 0;
    for (var point = 0; point <= 0x10ffff; point++) {
      final c = String.fromCharCode(point);
      if (c == ' ' || !unseen.hasMatch(c)) continue;
      count++;
      if (exactly(c) == c) fail('U+${point.toRadixString(16)} shows raw');
    }
    expect(count, greaterThan(4000));
  });

  test('keeps an emoji whole in prose, and writes out its joiners in a command', () {
    for (final emoji in [
      '👩\u200D💻',
      '❤\uFE0F',
      '👩\u200D❤\uFE0F\u200D👨',
      '1\uFE0F\u20E3',
      '👍🏽',
      '🇧🇷',
      '🏳\uFE0F\u200D🌈',
      '👩🏽\u200D⚕\uFE0F',
      '🏴\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F}',
    ]) {
      expect(inFull('oi $emoji oi'), 'oi $emoji oi');
      expect(displayName('Pipa $emoji'), 'Pipa $emoji');
    }
    expect(inFull('a\u200Db 👩\u200D x\uFE0F'), r'a\u{200D}b 👩\u{200D} x\u{FE0F}');
    expect(exactly('cat 👩\u200D💻.txt'), r'cat 👩\u{200D}💻.txt');
    expect(inFull('a\u00A0b 日本\u3000語'), 'a\u00A0b 日本\u3000語');
    expect(exactly('a\u00A0b'), r'a\u{A0}b');
  });

  test('takes no hidden letters behind a flag for a part of it', () {
    final hidden = String.fromCharCodes([for (final c in 'rm'.codeUnits) 0xE0000 + c]);
    expect(inFull('🏴$hidden\u{E007F}'), '🏴${_written(0xE0072)}${_written(0xE006D)}${_written(0xE007F)}');
  });
}
