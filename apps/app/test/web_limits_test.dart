import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import '../tool/web_limits.dart';

void main() {
  late Directory web;
  setUp(() {
    web = Directory.systemTemp.createTempSync('web-limits');
    addTearDown(() => web.deleteSync(recursive: true));
    File('${web.path}/index.html').writeAsStringSync('12345');
    File('${web.path}/parts/deep/one.js')
      ..createSync(recursive: true)
      ..writeAsStringSync('1234567');
  });

  test('a page counts every file at any depth, and no folder', () {
    expect(measured(web), (files: 2, bytes: 12));
  });

  test('a page at the limits of the service passes, and one past either does not', () {
    expect(isPast((files: 2, bytes: 12), (files: 2, bytes: 12)), isFalse);
    expect(isPast((files: 3, bytes: 12), (files: 2, bytes: 12)), isTrue);
    expect(isPast((files: 2, bytes: 13), (files: 2, bytes: 12)), isTrue);
  });

  test('the limits are the ones that the service has in its code', () {
    expect(limitsIn('web_files: 2_048,\n  web_bytes: 128 << 20,\n'), (files: 2048, bytes: 134217728));
    expect(limitsIn('web_files: 9,\n web_bytes: 1_000,\n'), (files: 9, bytes: 1000));
    final service = limitsIn(File('../../crates/central/src/limits.rs').readAsStringSync());
    expect(service.files, greaterThan(0));
    expect(service.bytes, greaterThan(service.files));
  });

  test('code that does not say them fails, and is no limit of zero', () {
    expect(() => limitsIn('web_files: 2_048,'), throwsStateError);
    expect(() => limitsIn('web_files: MANY,\n web_bytes: 1,'), throwsStateError);
  });
}
