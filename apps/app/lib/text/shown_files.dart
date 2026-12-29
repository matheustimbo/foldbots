import 'package:foldbots_client/foldbots_client.dart';

/// A part of a message, in the order in which it is drawn.
sealed class TalkPart {
  const TalkPart();
}

final class WordsPart extends TalkPart {
  const WordsPart(this.text);
  final String text;
}

final class FilePart extends TalkPart {
  const FilePart(this.file, this.words);
  final MessageFile file;

  /// What stands for it in the text, which is its name.
  final String words;
}

/// The empty lines at the start, and not what the first line with words is indented by.
final _emptyBefore = RegExp(r'^(?:[ \t\r]*\n)+');

typedef _Place = ({int from, int to, MessageFile file});

/// The parts of a message with files. One that stands alone on its line, or with others, takes the place of the line.
/// One inside a sentence leaves its words there and goes after the text, so that the sentence still reads.
List<TalkPart> partsOf(String text, List<MessageFile> files) {
  if (files.isEmpty) return [WordsPart(text)];
  final places = _placesIn(text, files);
  final parts = <TalkPart>[];
  final after = <TalkPart>[
    // What says a place that is not in the text is drawn all the same.
    for (final file in files)
      if (!places.any((place) => identical(place.file, file))) FilePart(file, ''),
  ];
  final said = StringBuffer();
  void end() {
    final words = '$said';
    said.clear();
    // The picture brings its own room, so the empty lines beside it go.
    final text = words.replaceFirst(_emptyBefore, '').trimRight();
    if (text.trim().isNotEmpty) parts.add(WordsPart(text));
  }

  var next = 0;
  for (var from = 0; from <= text.length;) {
    final found = text.indexOf('\n', from);
    final to = found < 0 ? text.length : found + 1;
    final here = <_Place>[];
    while (next < places.length && places[next].from < to) {
      here.add(places[next++]);
    }
    if (here.isNotEmpty) {
      final shown = [for (final place in here) FilePart(place.file, text.substring(place.from, place.to))];
      final last = here.last.to > to ? here.last.to : to;
      if (_isAlone(text, from, last, here)) {
        end();
        parts.addAll(shown);
        from = last;
        if (from == text.length) break;
        continue;
      }
      after.insertAll(0, shown);
    }
    said.write(text.substring(from, to));
    if (found < 0) break;
    from = to;
  }
  end();
  // In the order of the text, whatever the lines they were on.
  int at(TalkPart part) => switch (part) {
    FilePart(:final file) => file.at,
    WordsPart() => 0,
  };
  return parts..addAll(after..sort((a, b) => at(a).compareTo(at(b))));
}

/// Whether the lines hold nothing else that a reader sees.
bool _isAlone(String text, int from, int to, List<_Place> here) {
  var at = from;
  for (final place in here) {
    if (text.substring(at, place.from).trim().isNotEmpty) return false;
    at = place.to;
  }
  return at >= to || text.substring(at, to).trim().isEmpty;
}

/// Where each file stands, in the units of a Dart string, the first one first. The wire counts code points.
List<_Place> _placesIn(String text, List<MessageFile> files) {
  final sorted = [...files]..sort((a, b) => a.at.compareTo(b.at));
  final places = <_Place>[];
  var (point, unit) = (0, 0);
  int? unitAt(int wanted) {
    while (point < wanted) {
      if (unit >= text.length) return null;
      final isPair =
          (text.codeUnitAt(unit) & 0xFC00) == 0xD800 &&
          unit + 1 < text.length &&
          (text.codeUnitAt(unit + 1) & 0xFC00) == 0xDC00;
      unit += isPair ? 2 : 1;
      point++;
    }
    return point == wanted ? unit : null;
  }

  for (final file in sorted) {
    final from = unitAt(file.at);
    final to = from == null ? null : unitAt(file.at + file.length);
    if (from == null || to == null) continue;
    places.add((from: from, to: to, file: file));
  }
  return places;
}
