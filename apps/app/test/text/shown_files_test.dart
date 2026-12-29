import 'package:app/text/shown_files.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/testing.dart';

/// Each part, a picture as `[its words]`.
List<String> _parts(String text, List<String> pictures) => [
  for (final part in partsOf(text, [
    for (final (i, words) in pictures.indexed) aPicture('f$i', of: text, words: words),
  ]))
    switch (part) {
      WordsPart(:final text) => text,
      FilePart(:final words) => '[$words]',
    },
];

void main() {
  test('a picture takes the place of its line, and one in a sentence goes after the text', () {
    for (final (text, pictures, parts) in [
      ('oi', <String>[], ['oi']),
      ('um gato', ['um gato'], ['[um gato]']),
      ('Veja:\n\num gato\n\nGostou?', ['um gato'], ['Veja:', '[um gato]', 'Gostou?']),
      ('um gato\n\n    a = 1', ['um gato'], ['[um gato]', '    a = 1']),
      ('Veja\n  um gato  \nGostou?', ['um gato'], ['Veja', '[um gato]', 'Gostou?']),
      ('um gato\num rato', ['um gato', 'um rato'], ['[um gato]', '[um rato]']),
      ('um gato um rato\nfim', ['um gato', 'um rato'], ['[um gato]', '[um rato]', 'fim']),
      ('Aqui um gato, e fim.\nSim', ['um gato'], ['Aqui um gato, e fim.\nSim', '[um gato]']),
      (
        'A um gato\nB um rato\num pato',
        ['um gato', 'um rato', 'um pato'],
        ['A um gato\nB um rato', '[um pato]', '[um gato]', '[um rato]'],
      ),
      ('- um gato\n- dois', ['um gato'], ['- um gato\n- dois', '[um gato]']),
      (
        '\u{1F600}\u{1F600}\num \u{1F431} aqui\nfim',
        ['um \u{1F431} aqui'],
        ['\u{1F600}\u{1F600}', '[um \u{1F431} aqui]', 'fim'],
      ),
    ]) {
      expect(_parts(text, pictures), parts, reason: text);
    }
  });

  test('a place that is not in the text loses neither the text nor the picture', () {
    final far = aPicture('f', of: '${'x' * 40}fim', words: 'fim');
    final parts = partsOf('oi', [far]);
    expect(parts, hasLength(2));
    expect((parts.first as WordsPart).text, 'oi');
    expect((parts.last as FilePart).file, same(far));
  });
}
