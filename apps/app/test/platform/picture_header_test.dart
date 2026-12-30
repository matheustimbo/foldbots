import 'dart:typed_data';

import 'package:app/platform/picture_header.dart';
import 'package:flutter_test/flutter_test.dart';

/// A WebP that moves: its canvas, and one frame of [width] by [height] whose own picture says [inside].
Uint8List moving({int width = 8, int height = 6, int inside = 8}) {
  List<int> three(int n) => [n & 255, n >> 8 & 255, n >> 16];
  List<int> four(int n) => [...three(n & 0xffffff), n >> 24];
  List<int> chunk(String tag, List<int> body) => [...tag.codeUnits, ...four(body.length), ...body];
  final bits = (inside - 1) | (height - 1) << 14;
  final picture = chunk('VP8L', [0x2f, ...four(bits), 0]);
  final frame = [...three(0), ...three(0), ...three(width - 1), ...three(height - 1), ...three(100), 0, ...picture];
  final all = [
    ...'WEBP'.codeUnits,
    ...chunk('VP8X', [2, 0, 0, 0, ...three(8 - 1), ...three(6 - 1)]),
    ...chunk('ANIM', [0, 0, 0, 0, 0, 0]),
    ...chunk('ANMF', frame),
  ];
  return Uint8List.fromList([...'RIFF'.codeUnits, ...four(all.length), ...all]);
}

void main() {
  test('a WebP that moves is a picture, by the size of its first frame', () {
    expect(fitsPicture(moving()), isTrue);
    expect(fitsPicture(moving(width: 9, inside: 9)), isFalse, reason: 'past its canvas');
    expect(fitsPicture(moving(inside: 16000)), isFalse, reason: 'the frame says another size than its picture');
  });
}
