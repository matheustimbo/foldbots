// Texts as the contract counts and takes them. Pure.
import 'package:characters/characters.dart';

/// The longest text of one message, in Unicode code points (the contract's bound).
const textMax = 16384;

/// The length of [text] in Unicode code points, as the contract counts.
int codePoints(String text) {
  var count = text.length;
  for (var i = 1; i < text.length; i++) {
    if (_isLow(text.codeUnitAt(i)) && _isHigh(text.codeUnitAt(i - 1))) {
      count--;
      i++;
    }
  }
  return count;
}

bool _isHigh(int unit) => unit >= 0xd800 && unit <= 0xdbff;
bool _isLow(int unit) => unit >= 0xdc00 && unit <= 0xdfff;

/// [text] with every half of a pair that stands alone replaced: the service takes no such text.
String wellFormed(String text) {
  bool isAlone(int i) {
    final unit = text.codeUnitAt(i);
    if (_isHigh(unit)) {
      return i + 1 == text.length || !_isLow(text.codeUnitAt(i + 1));
    }
    return _isLow(unit) && (i == 0 || !_isHigh(text.codeUnitAt(i - 1)));
  }

  var isWhole = true;
  for (var i = 0; i < text.length && isWhole; i++) {
    isWhole = !isAlone(i);
  }
  if (isWhole) return text;
  return String.fromCharCodes([
    for (var i = 0; i < text.length; i++)
      isAlone(i) ? 0xfffd : text.codeUnitAt(i),
  ]);
}

final _space = RegExp(r'\s$', unicode: true);

/// Cuts a text into pieces of at most [textMax] code points: at the last line break of the last
/// half of a piece, else at its last space, else between two characters as a reader sees them: a
/// letter keeps its marks, and an emoji its parts. Nothing is lost.
List<String> splitText(String text, {int limit = textMax}) {
  if (limit < 1) throw ArgumentError.value(limit);
  if (text.length <= limit || codePoints(text) <= limit) return [text];
  final characters = <(String, int)>[
    for (final character in text.characters)
      if (codePoints(character) case final size when size <= limit)
        (character, size)
      else
        // One character longer than a message (a letter under endless marks) is cut all the same.
        for (final rune in character.runes) (String.fromCharCode(rune), 1),
  ];
  final pieces = <String>[];
  var start = 0;
  while (start < characters.length) {
    var size = 0;
    var end = start;
    int? line;
    int? space;
    for (; end < characters.length; end++) {
      final (character, more) = characters[end];
      if (size + more > limit) break;
      size += more;
      if (size <= limit / 2) continue;
      if (character.endsWith('\n')) line = end + 1;
      if (_space.hasMatch(character)) space = end + 1;
    }
    final next = end == characters.length ? end : line ?? space ?? end;
    pieces.add(characters.sublist(start, next).map((c) => c.$1).join());
    start = next;
  }
  return pieces;
}
