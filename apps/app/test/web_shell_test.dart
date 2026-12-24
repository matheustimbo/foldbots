import 'dart:io';
import 'dart:ui';

import 'package:app/routes/route.dart';
import 'package:app/theme/theme.dart';
import 'package:flutter_test/flutter_test.dart';

/// What the page shows and says before the app runs, which no Dart code can reach.
void main() {
  String read(String path) => File('web/$path').readAsStringSync();
  String hex(Color color) => '#${(color.toARGB32() & 0xFFFFFF).toRadixString(16).padLeft(6, '0')}';
  const themes = [FoldTheme.dark, FoldTheme.blue, FoldTheme.light];

  test('the ground before the first frame is that of the list, in each theme', () {
    final css = read('first.css');
    expect(
      [for (final match in RegExp('background: (#[0-9a-f]{6});').allMatches(css)) match[1]],
      [for (final theme in themes) hex(theme.color.listBackground)],
    );
  });

  test('the bar of the browser has the colour of the top, in each theme', () {
    final top = {
      for (final match in RegExp('(dark|blue|light): "(#[0-9A-F]{6})"').allMatches(read('theme.js')))
        match[1]: match[2]!.toLowerCase(),
    };
    expect(top, {for (final theme in themes) theme.name: hex(theme.color.top)});
  });

  test('the page says where the service is in the place that the service fills in', () {
    expect(read('index.html'), contains('<meta name="foldbots-service" content="" />'));
  });

  test('nothing inline runs, and nothing comes from another host', () {
    final page = read('index.html');
    expect(RegExp(r'<script(?![^>]*\ssrc=)').hasMatch(page), isFalse);
    expect(page, isNot(contains('<style')));
    for (final file in ['index.html', 'theme.js', 'flutter_bootstrap.js', 'manifest.json']) {
      expect(read(file), isNot(contains('https://')), reason: file);
    }
    expect(read('flutter_bootstrap.js'), contains('fontFallbackBaseUrl: "'));
  });

  test('every route is a hash, so that one page serves them all', () {
    for (final place in FixedRoute.values) {
      expect(place.hash, startsWith('#/'));
    }
  });
}
