// A QR code of a short text, for a camera to read off the screen: bytes, error correction M,
// versions 1 to 9 (ISO/IEC 18004). A link's address fits with room to spare.
import 'dart:convert';
import 'dart:math';

/// `data`: codewords of data, in all the blocks together. `correction`: codewords of error
/// correction in each block. `aligned`: the centres of the alignment squares, on both axes.
typedef _Version = ({int data, int blocks, int correction, List<int> aligned});

const List<_Version> _versions = [
  (data: 16, blocks: 1, correction: 10, aligned: []),
  (data: 28, blocks: 1, correction: 16, aligned: [6, 18]),
  (data: 44, blocks: 1, correction: 26, aligned: [6, 22]),
  (data: 64, blocks: 2, correction: 18, aligned: [6, 26]),
  (data: 86, blocks: 2, correction: 24, aligned: [6, 30]),
  (data: 108, blocks: 4, correction: 16, aligned: [6, 34]),
  (data: 124, blocks: 4, correction: 18, aligned: [6, 22, 38]),
  (data: 154, blocks: 4, correction: 22, aligned: [6, 24, 42]),
  (data: 182, blocks: 5, correction: 22, aligned: [6, 26, 46]),
];

// The field the correction is computed in: 256 elements, modulo x^8 + x^4 + x^3 + x^2 + 1.
final _exp = () {
  final exp = <int>[];
  for (var i = 0, x = 1; i < 255; i++) {
    exp.add(x);
    x = x & 0x80 != 0 ? (x << 1) ^ 0x11d : x << 1;
  }
  return exp;
}();
final _log = {for (final (i, x) in _exp.indexed) x: i};
int _times(int a, int b) =>
    a == 0 || b == 0 ? 0 : _exp[(_log[a]! + _log[b]!) % 255];

List<int> _correctionOf(List<int> data, int length) {
  var divisor = [1];
  for (var i = 0; i < length; i++) {
    divisor = [
      for (var j = 0; j <= divisor.length; j++)
        (j < divisor.length ? divisor[j] : 0) ^
            (j == 0 ? 0 : _times(divisor[j - 1], _exp[i])),
    ];
  }
  final rest = [...data, for (var i = 0; i < length; i++) 0];
  for (var i = 0; i < data.length; i++) {
    final factor = rest[i];
    for (final (j, c) in divisor.indexed) {
      rest[i + j] ^= _times(c, factor);
    }
  }
  return rest.sublist(data.length);
}

/// The codewords in the order they are drawn: a codeword of each block in turn, and then the
/// correction likewise.
List<int> _codewords(List<int> bytes, _Version version) {
  final (:data, :blocks, :correction, aligned: _) = version;
  String eight(int byte) => byte.toRadixString(2).padLeft(8, '0');
  final bits = '0100${eight(bytes.length)}${bytes.map(eight).join()}0000';
  final filled = [
    for (var i = 0; i < bits.length && i ~/ 8 < data; i += 8)
      int.parse(
        bits.substring(i, min(i + 8, bits.length)).padRight(8, '0'),
        radix: 2,
      ),
  ];
  for (var i = 0; filled.length < data; i++) {
    filled.add(i.isEven ? 0xec : 0x11);
  }
  final short = data ~/ blocks;
  final long = data % blocks; // the last ones hold one more
  final parts = <List<int>>[];
  for (var i = 0, from = 0; i < blocks; i++) {
    final to = from + short + (i >= blocks - long ? 1 : 0);
    parts.add(filled.sublist(from, to));
    from = to;
  }
  List<int> inTurn(List<List<int>> lists, int longest) => [
    for (var i = 0; i < longest; i++)
      for (final list in lists)
        if (i < list.length) list[i],
  ];
  return [
    ...inTurn(parts, short + 1),
    ...inTurn([
      for (final p in parts) _correctionOf(p, correction),
    ], correction),
  ];
}

/// [value] with the remainder of its division by [divisor] after it.
int _withRemainder(int value, int divisor, int length) {
  var rest = value << length;
  while (rest.bitLength > length) {
    rest ^= divisor << (rest.bitLength - 1 - length);
  }
  return (value << length) | rest;
}

final List<bool Function(int x, int y)> _masks = [
  (x, y) => (x + y).isEven,
  (_, y) => y.isEven,
  (x, _) => x % 3 == 0,
  (x, y) => (x + y) % 3 == 0,
  (x, y) => (x ~/ 3 + y ~/ 2).isEven,
  (x, y) => (x * y) % 2 + (x * y) % 3 == 0,
  (x, y) => ((x * y) % 2 + (x * y) % 3).isEven,
  (x, y) => ((x + y) % 2 + (x * y) % 3).isEven,
];

final _runs = RegExp('0{5,}|1{5,}');
final _likeCorner = RegExp('(?=10111010000|00001011101)');

/// How hard a square is for a camera to read: the least is chosen among the masks.
num _penalty(List<List<bool>> square) {
  final size = square.length;
  num points = 0;
  var dark = 0;
  final columns = [
    for (var x = 0; x < size; x++) [for (final row in square) row[x]],
  ];
  for (final line in [...square, ...columns]) {
    final text = [for (final isDark in line) isDark ? '1' : '0'].join();
    for (final run in _runs.allMatches(text)) {
      points += run.end - run.start - 2;
    }
    points += 40 * _likeCorner.allMatches(text).length;
  }
  for (var y = 0; y < size; y++) {
    for (var x = 0; x < size; x++) {
      final here = square[y][x];
      if (here) dark++;
      if (y + 1 < size &&
          x + 1 < size &&
          here == square[y][x + 1] &&
          here == square[y + 1][x] &&
          here == square[y + 1][x + 1]) {
        points += 3;
      }
    }
  }
  return points + 10 * ((dark * 100 / (size * size) - 50).abs() / 5).floor();
}

/// What a camera needs of white around the code, in squares.
const qrMargin = 4;

/// The rows of the code, true for dark, with no margin. Null when the text is longer than the
/// largest version drawn takes. Any of the eight masks makes a code of the same text: without
/// [only], it is the one easiest to read.
List<List<bool>>? qrSquare(String text, {int? only}) {
  final bytes = utf8.encode(text);
  final index = _versions.indexWhere((v) => bytes.length <= v.data - 2);
  if (index < 0) return null;
  final version = _versions[index];
  final size = 21 + 4 * index;
  // Null where the data goes.
  final fixed = List.generate(size, (_) => List<bool?>.filled(size, null));
  void set(int x, int y, bool dark) {
    if (x >= 0 && x < size && y >= 0 && y < size) fixed[y][x] = dark;
  }

  for (var i = 8; i < size - 8; i++) {
    set(i, 6, i.isEven);
    set(6, i, i.isEven);
  }
  for (final (cx, cy) in [(3, 3), (size - 4, 3), (3, size - 4)]) {
    for (var y = -4; y <= 4; y++) {
      for (var x = -4; x <= 4; x++) {
        final ring = max(x.abs(), y.abs());
        set(cx + x, cy + y, ring != 2 && ring != 4);
      }
    }
  }
  final last = size - 7;
  for (final cy in version.aligned) {
    for (final cx in version.aligned) {
      // The corners are taken.
      if ((cx == 6 && (cy == 6 || cy == last)) || (cx == last && cy == 6)) {
        continue;
      }
      for (var y = -2; y <= 2; y++) {
        for (var x = -2; x <= 2; x++) {
          set(cx + x, cy + y, max(x.abs(), y.abs()) != 1);
        }
      }
    }
  }
  if (index >= 6) {
    final said = _withRemainder(index + 1, 0x1f25, 12);
    for (var i = 0; i < 18; i++) {
      final dark = (said >> i).isOdd;
      set(size - 11 + i % 3, i ~/ 3, dark);
      set(i ~/ 3, size - 11 + i % 3, dark);
    }
  }
  void format(int mask) {
    final said = _withRemainder(mask, 0x537, 10) ^ 0x5412; // correction M is 00
    for (var i = 0; i < 15; i++) {
      final dark = (said >> i).isOdd;
      set(
        8,
        i < 6
            ? i
            : i < 8
            ? i + 1
            : size - 15 + i,
        dark,
      );
      set(
        i < 8
            ? size - 1 - i
            : i == 8
            ? 7
            : 14 - i,
        8,
        dark,
      );
    }
    set(8, size - 8, true);
  }

  format(0); // its place is taken before the data is laid
  final stream = [
    for (final c in _codewords(bytes, version))
      for (var i = 7; i >= 0; i--) (c >> i).isOdd,
  ];
  final free = <(int, int)>[];
  var up = true;
  for (var right = size - 1; right > 0; right -= 2, up = !up) {
    if (right == 6) right--; // the line of the timing marks
    for (var i = 0; i < size; i++) {
      final y = up ? size - 1 - i : i;
      for (final x in [right, right - 1]) {
        if (fixed[y][x] == null) free.add((x, y));
      }
    }
  }
  List<List<bool>>? best;
  num least = double.infinity;
  for (final (mask, masks) in _masks.indexed) {
    if (only != null && mask != only) continue;
    format(mask);
    final square = [
      for (final row in fixed) [for (final dark in row) dark ?? false],
    ];
    for (final (i, (x, y)) in free.indexed) {
      square[y][x] = (i < stream.length && stream[i]) != masks(x, y);
    }
    final points = _penalty(square);
    if (points < least) (best, least) = (square, points);
  }
  return best;
}
