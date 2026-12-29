import 'dart:typed_data';

/// A made-up GIF whose frames are red and blue by turns, a tenth of a second each, without end. Only the first pixel of
/// each frame after the first is said anew, as one that is meant to do harm would: many frames of a large picture
/// take few bytes.
Uint8List moving({int width = 1, int height = 1, int frames = 2}) {
  List<int> two(int number) => [number & 255, number >> 8];
  final out = BytesBuilder()
    ..add('GIF89a'.codeUnits)
    ..add([...two(width), ...two(height), 0x80, 0, 0])
    // The two colors.
    ..add([255, 0, 0, 0, 0, 255])
    ..add([0x21, 0xFF, 11, ...'NETSCAPE2.0'.codeUnits, 3, 1, 0, 0, 0]);
  for (var i = 0; i < frames; i++) {
    out
      ..add([0x21, 0xF9, 4, 0, ...two(10), 0, 0])
      ..add([0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0])
      // The first or the second color, between a clear and an end, in codes of three bits.
      ..add([2, 2, if (i.isEven) 0x44 else 0x4C, 0x01, 0]);
  }
  out.addByte(0x3B);
  return out.takeBytes();
}
