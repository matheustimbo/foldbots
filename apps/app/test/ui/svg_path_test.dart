import 'dart:ui';

import 'package:app/ui/icon.dart';
import 'package:app/ui/svg_path.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('every icon parses, and stays in its box', () {
    for (final pic in Pic.values) {
      final box = svgPath(pic.path).getBounds();
      expect(box.left >= 0 && box.top >= 0 && box.right <= 24 && box.bottom <= 24, isTrue, reason: '${pic.name} $box');
      expect(box.longestSide, greaterThan(3), reason: pic.name);
    }
  });

  test('reads what is relative from where it is, and lines with no letter', () {
    expect(svgPath('M2 3l4 5 1-2H9V1z').getBounds(), const Rect.fromLTRB(2, 1, 9, 8));
    expect(svgPath('M12 3.5a8.5 8.5 0 1 1 0 17a8.5 8.5 0 1 1 0-17z').getBounds().width, closeTo(17, 0.1));
  });
}
