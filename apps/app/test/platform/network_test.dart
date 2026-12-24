import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// The templates of Flutter let only a debug build reach the network, and the app is nothing without its service.
void main() {
  test('a release build may reach the network', () {
    expect(
      File('android/app/src/main/AndroidManifest.xml').readAsStringSync(),
      contains('<uses-permission android:name="android.permission.INTERNET"/>'),
    );
    for (final build in ['DebugProfile', 'Release']) {
      expect(
        File('macos/Runner/$build.entitlements').readAsStringSync(),
        matches(RegExp(r'<key>com\.apple\.security\.network\.client</key>\s*<true/>')),
        reason: build,
      );
    }
  });
}
