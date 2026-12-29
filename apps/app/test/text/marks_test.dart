import 'dart:convert';
import 'dart:io';

import 'package:app/text/marks.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart' show textMax;

Object _piece(Piece piece) => switch (piece) {
  Link(:final to, :final words) => {'to': to, 'words': words.map(_piece).toList(), 'shown': _shown(piece)},
  Lost(:final words) => {'lost': words.map(_piece).toList()},
  Run(:final text, :final code, :final bold, :final italic, :final struck) =>
    switch ('${code ? 'c' : ''}${bold ? 'b' : ''}${italic ? 'i' : ''}${struck ? 's' : ''}') {
      '' => text,
      final styles => [text, styles],
    },
};
List<Object> _shown(Link link) {
  final (:words, :address, :far) = linkShown(link);
  return [words != null, address, far];
}

List<Object> _pieces(List<Piece> pieces) => pieces.map(_piece).toList();
Object _block(Block block) => switch (block) {
  Paragraph(:final pieces) => {'p': _pieces(pieces)},
  Heading(:final pieces) => {'h': _pieces(pieces)},
  CodeBlock(:final text) => {'code': text},
  Quote(:final blocks) => {'quote': blocks.map(_block).toList()},
  Listing(:final items) => {
    'list': [
      for (final Item(:number, :blocks) in items) [number, blocks.map(_block).toList()],
    ],
  },
  Grid(:final align, :final head, :final rows) => {
    'align': [for (final each in align) each?.name],
    'head': head.map(_pieces).toList(),
    'rows': [for (final row in rows) row.map(_pieces).toList()],
  },
  Rule() => 'rule',
};
Object? _read(List<Block>? blocks) => blocks?.map(_block).toList();

/// Texts of the largest size there is, each made to cost the most.
Map<String, String> _heaviest() {
  String fill(String piece) => (piece * (textMax ~/ piece.length + 1)).substring(0, textMax);
  return {
    for (final piece in [
      ...['*', '**', '*a ', '**a ', '*a **b _c __d ~~e ', '*_', '_*~~', '***a', 'a**', '[', '![', '[]', '[a]('],
      ...['[](https://a', '[a](https://a.b/(', '[a](https://a.b/) ', 'https://a.b/ ', 'https://a', '<https://a', '`'],
      ...['`a', '` `` ``` ', r'\', '> ', '>', '- ', '- a\n', '1. ', '# ', '#', '|', 'a|', '|\n', 'a|\n', ' ', '\t'],
      ...['\n', '~~~\n', '```\n', ' -', '\u2069', ')', '](https://a.b)', 'a b '],
    ])
      jsonEncode(piece): fill(piece),
    'a table of many cells': '${'|a' * 2000}\n${'|-' * 2000}\n${fill('|\n').substring(0, 8000)}',
    'ticks of every length': [for (var i = 1; i <= 178; i++) '`' * i].join(' '),
    'a list in a list': [for (var i = 0; i < 180; i++) '${' ' * i}- a'].join('\n'),
    'a list in a list on one line': '${'- ' * (textMax ~/ 2 - 1)}a',
    'blanks and then a word': '# a${' ' * (textMax - 4)}b',
    'blanks in a cell': '|a|\n|${' ' * (textMax - 7)}x|',
  };
}

void main() {
  final cases = [
    for (final each in jsonDecode(File('test/text/marks.json').readAsStringSync()) as List<Object?>)
      each! as Map<String, Object?>,
  ];

  test('reads each text as the React app does', () {
    expect(cases.length, greaterThan(800));
    for (final each in cases) {
      final text = each['text']! as String;
      final reason = jsonEncode(text);
      Object? said(String name, Object? usual) => each.containsKey(name) ? each[name] : usual;
      expect(_read(readMarks(text, writing: false)), each['read'], reason: reason);
      expect(settled(text), said('settled', text), reason: reason);
      expect(
        _read(readMarks(settled(text), writing: true)),
        said('writing', each['read']),
        reason: '$reason, being written',
      );
      expect(spokenWords(text), said('spoken', text), reason: reason);
      expect(shortWords(text, cut: false), said('short', text), reason: reason);
      expect(shortWords(text, cut: true), said('cut', said('short', text)), reason: '$reason, cut');
      expect(closed(text), said('closed', text), reason: reason);
    }
  });

  test('a text that grows reads at each letter as it would alone', () {
    for (final each in cases) {
      final text = each['text']! as String;
      final reader = MarkReader();
      for (var end = 0; end <= text.length; end++) {
        final now = settled(text.substring(0, end));
        expect(
          _read(reader.read(now, writing: true)),
          _read(readMarks(now, writing: true)),
          reason: jsonEncode(text.substring(0, end)),
        );
      }
      expect(_read(reader.read(text, writing: false)), each['read'], reason: '${jsonEncode(text)}, at its end');
    }
  });

  test('a block that is over is not read again as the text grows', () {
    final reader = MarkReader();
    final text = [for (var i = 0; i < 40; i++) '**$i** e\n- a\n- b\n\n'].join();
    final first = reader.read(text, writing: true)!;
    final then = reader.read('$text**mais** um', writing: true)!;
    final same = [
      for (final (i, block) in first.indexed)
        if (identical(block, then[i])) block,
    ];
    expect(first.length, 80);
    expect(same.length, greaterThanOrEqualTo(first.length - 2));
  });

  test('another text in the place of the first is read whole', () {
    final reader = MarkReader()..read('**a**\n\nb\n\nc\n\nd', writing: true);
    expect(_read(reader.read('x\n\n*y*', writing: false)), _read(readMarks('x\n\n*y*', writing: false)));
    expect(reader.read('x', writing: false), isNull);
  });

  test('reads the heaviest text of the largest size in a time that follows its length', () {
    readMarks(cases.last['text']! as String, writing: false);
    final slow = <String, int>{};
    _heaviest().forEach((name, text) {
      final took = [
        for (final writing in [false, true, false])
          (Stopwatch()..start()).run((_) => readMarks(settled(text), writing: writing)),
      ].reduce((a, b) => a < b ? a : b);
      // Each takes a few ms. A reading that follows the square of the length takes seconds.
      if (took > 200) slow[name] = took;
    });
    expect(slow, isEmpty);
  });

  test('nests no deeper than a page can hold', () {
    int depth(List<Block> blocks) => blocks.fold(0, (most, block) {
      final here = switch (block) {
        Quote(:final blocks) => 1 + depth(blocks),
        Listing(:final items) => 1 + items.map((item) => depth(item.blocks)).reduce((a, b) => a > b ? a : b),
        _ => 0,
      };
      return here > most ? here : most;
    });
    expect(depth(readMarks('>' * textMax, writing: false)!), 4);
    expect(depth(readMarks('${'- ' * (textMax ~/ 2 - 1)}a', writing: false)!), 4);
  });
}

extension on Stopwatch {
  int run(void Function(Stopwatch) work) {
    work(this);
    return elapsedMilliseconds;
  }
}
