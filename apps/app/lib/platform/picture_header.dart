import 'dart:typed_data';

/// Check the encoded dimensions before handing any pixels to the browser.
/// The picker accept list and the MIME type of a file are only hints.
bool fitsPicture(Uint8List bytes) {
  if (bytes.length < 12 || bytes.length > 10 << 20) return false;
  final data = ByteData.sublistView(bytes);
  bool fits(int w, int h) => w > 0 && h > 0 && w <= 16384 && h <= 16384 && w * h <= 40000000;
  bool tag(int offset, String text) =>
      offset + text.length <= bytes.length && String.fromCharCodes(bytes, offset, offset + text.length) == text;
  int le(int i) => data.getUint16(i, Endian.little);
  int three(int i) => le(i) + bytes[i + 2] * 65536;
  try {
    if (tag(0, '\x89PNG\r\n\x1a\n') && data.getUint32(8) == 13 && tag(12, 'IHDR')) {
      return fits(data.getUint32(16), data.getUint32(20));
    }
    if (tag(0, 'GIF87a') || tag(0, 'GIF89a')) {
      final w = le(6), h = le(8);
      if (!fits(w, h)) return false;
      int table(int b) => b & 128 == 0 ? 0 : 6 << (b & 7);
      var p = 13 + table(bytes[10]);
      while (p < bytes.length) {
        final block = bytes[p++];
        if (block == 0x2c) {
          final width = le(p + 4), height = le(p + 6);
          return fits(width, height) && le(p) + width <= w && le(p + 2) + height <= h;
        }
        if (block != 0x21) return false;
        p++;
        while (bytes[p] != 0) {
          p += bytes[p] + 1;
        }
        p++;
      }
      return false;
    }
    if (tag(0, 'RIFF') && tag(8, 'WEBP')) {
      int? w, h;
      for (var p = 12; p + 8 <= bytes.length;) {
        final size = data.getUint32(p + 4, Endian.little);
        final start = p + 8;
        if (start + size > bytes.length) return false;
        if (tag(p, 'VP8X')) {
          if (size != 10) return false;
          w = three(start + 4) + 1;
          h = three(start + 7) + 1;
          if (!fits(w, h)) return false;
        } else if (tag(p, 'ANMF')) {
          // The first frame of one that moves, which is all that goes. Its own picture comes after this head.
          final width = three(start + 6) + 1, height = three(start + 9) + 1;
          if (w == null || h == null || three(start) * 2 + width > w || three(start + 3) * 2 + height > h) return false;
          w = width;
          h = height;
          p = start + 16;
          continue;
        } else if (tag(p, 'VP8L') || tag(p, 'VP8 ')) {
          final lossless = tag(p, 'VP8L');
          final bits = data.getUint32(start + 1, Endian.little);
          final width = lossless ? (bits & 16383) + 1 : le(start + 6) & 16383;
          final height = lossless ? ((bits >> 14) & 16383) + 1 : le(start + 8) & 16383;
          return fits(width, height) && (w == null || (w == width && h == height));
        }
        p = start + size + (size & 1);
      }
    }
    if (bytes[0] == 255 && bytes[1] == 216) {
      var p = 2;
      while (p < bytes.length && bytes[p] == 255) {
        while (bytes[p] == 255) {
          p++;
        }
        final marker = bytes[p++];
        if (marker == 0xda || marker == 0xd9) return false;
        final length = data.getUint16(p);
        if (length < 2 || p + length > bytes.length) return false;
        if (marker >= 0xc0 && marker <= 0xcf && marker != 0xc4 && marker != 0xc8 && marker != 0xcc) {
          return length >= 8 && fits(data.getUint16(p + 5), data.getUint16(p + 3));
        }
        p += length;
      }
    }
  } on RangeError {
    return false;
  }
  return false;
}
