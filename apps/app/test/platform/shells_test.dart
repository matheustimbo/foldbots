import 'dart:io';

import 'package:app/words/words.dart';
import 'package:flutter_test/flutter_test.dart';

/// What each system calls the app: on the home screen, in the title of its window, and in its menu.
void main() {
  for (final (file, lines) in [
    ('android/app/src/main/AndroidManifest.xml', ['android:label="@"']),
    (
      'ios/Runner/Info.plist',
      ['<key>CFBundleDisplayName</key>\n\t<string>@</string>', '<key>CFBundleName</key>\n\t<string>@</string>'],
    ),
    ('macos/Runner/Configs/AppInfo.xcconfig', ['PRODUCT_NAME = @']),
    ('linux/runner/my_application.cc', ['gtk_window_set_title(window, "@")']),
    ('windows/runner/main.cpp', ['window.Create(L"@"']),
    ('windows/runner/Runner.rc', ['"FileDescription", "@"', '"ProductName", "@"']),
    ('web/index.html', ['<title>@</title>']),
    ('web/manifest.json', ['"name": "@"', '"short_name": "@"']),
  ]) {
    test('the app has its name in $file', () {
      final text = File(file).readAsStringSync();
      for (final line in lines) {
        expect(text, contains(line.replaceFirst('@', t.entry.app)));
      }
    });
  }
}
