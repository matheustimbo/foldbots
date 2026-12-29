// Pictures of the web build in a real browser, to put beside those of the React app (`mise run web-capture`).
//
//   flutter build web --release --wasm --no-web-resources-cdn -t test/demo/main.dart --output <build>
//   dart run tool/shots.dart <build> <folder for the pictures> [hash ...]
//
// TEXT=200% makes the text twice as large, and HEIGHT=<pixels> the window taller.
// SIZES=320x568,1060x780 takes those windows in place of the four, and THEMES=dark only that theme.
// RAIL=wide shows the names in the bar of the places.
import 'dart:io';

import 'chrome.dart';

const _sizes = {'phone': (390, 844), 'halves': (720, 844), 'side': (1024, 768), 'three': (1440, 900)};

Future<void> main(List<String> args) async {
  final text = Platform.environment['TEXT'] ?? '100%';
  final tall = int.tryParse(Platform.environment['HEIGHT'] ?? '');
  final asked = Platform.environment['SIZES'];
  final sizes = asked == null
      ? _sizes
      : {
          for (final size in asked.split(','))
            if (size.split('x').map(int.parse).toList() case [final width, final height]) size: (width, height),
        };
  final rail = Platform.environment['RAIL'] ?? 'narrow';
  final themes = (Platform.environment['THEMES'] ?? 'dark,blue,light').split(',');
  final [build, out, ...hashes] = args;
  final site = await Site.serve(build);
  final chrome = await Chrome.open();
  final failed = <String>[];
  try {
    // One page at a time for each size, and the sizes at once.
    await Future.wait([
      for (final MapEntry(key: name, value: (width, height)) in sizes.entries)
        () async {
          for (final hash in hashes.isEmpty ? ['#/'] : hashes) {
            for (final theme in themes) {
              final tab = await chrome.tab(width: width, height: tall ?? height, scale: 2);
              await tab.watchFirstFrame();
              await tab.send('Page.addScriptToEvaluateOnNewDocument', {
                'source':
                    "localStorage.setItem('foldbots.theme', '$theme');"
                    "localStorage.setItem('foldbots.rail', '$rail');"
                    // Flutter takes the size of the text from the page.
                    "addEventListener('DOMContentLoaded', () => document.documentElement.style.fontSize = '$text')",
              });
              await tab.go('${site.address}/$hash');
              await tab.drawn();
              await Future<void>.delayed(const Duration(milliseconds: 700));
              final place = hash.replaceAll(RegExp('[^a-z0-9-]+', caseSensitive: false), '_');
              await tab.shot('$out/$name-$theme$place.png');
              if (tab.errors.isNotEmpty) failed.add('$name $theme $hash: ${tab.errors.join(' ')}');
            }
          }
        }(),
    ]);
  } finally {
    await chrome.close();
    await site.close();
  }
  for (final each in failed) {
    stderr.writeln('FAIL $each');
  }
  stdout.writeln('${site.asked.where((file) => file.status != 200).map((file) => file.path).toSet()} not found');
  if (failed.isNotEmpty) exit(1);
}
