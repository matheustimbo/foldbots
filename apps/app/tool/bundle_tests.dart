import 'dart:io';

/// Writes the test files of `test/` into a few bundles, and prints what to hand `flutter test`: the bundles, and the files
/// that must run alone. `flutter test` compiles the app anew for every file it is given, one after the other, and that
/// queue took longer than the tests.
///
/// The files of a bundle share one isolate. A file runs alone when that could change what it says: when it asks the system
/// for something (`dart:io`, itself or by a file of `test/` that it imports), because the binding that widget tests start
/// answers every HTTP request itself from then on; and when an annotation says how the
/// whole file runs (`@TestOn` and the like), which counts only in the file that is run.
///
///   dart run tool/bundle_tests.dart
void main() {
  final into = Directory('build/test_bundles');
  if (into.existsSync()) into.deleteSync(recursive: true);
  into.createSync(recursive: true);
  // `flutter test` looks for it from the test's folder up, and test/ is not on that way.
  File('${into.path}/flutter_test_config.dart').writeAsStringSync("export '../../test/flutter_test_config.dart';\n");

  final alone = <String>[];
  final together = <(String, int)>[];
  for (final file in Directory('test').listSync(recursive: true).whereType<File>()) {
    if (!file.path.endsWith('_test.dart')) continue;
    final text = file.readAsStringSync();
    final shares = !_annotated.hasMatch(text) && !_asksTheSystem(file, {});
    shares ? together.add((file.path, text.length)) : alone.add(file.path);
  }
  alone.sort();
  // The longest first, one to each bundle in turn, so that they end at about the same time.
  together.sort((a, b) => a.$2 != b.$2 ? b.$2.compareTo(a.$2) : a.$1.compareTo(b.$1));

  const most = 8;
  final bundles = [for (var i = 0; i < most && i < together.length; i++) '${into.path}/bundle_${i}_test.dart'];
  for (final (i, bundle) in bundles.indexed) {
    final part = [for (var j = i; j < together.length; j += most) together[j].$1];
    File(bundle).writeAsStringSync(
      [
        "import 'package:flutter_test/flutter_test.dart';",
        for (final (at, file) in part.indexed) "import '../../$file' as t$at;",
        'void main() {',
        for (final (at, file) in part.indexed) "  group('$file:', t$at.main);",
        '}\n',
      ].join('\n'),
    );
  }
  stdout.writeln([...bundles, ...alone].join('\n'));
}

final _annotated = RegExp(r'^@(TestOn|Timeout|Skip|Tags|OnPlatform|Retry)\b', multiLine: true);

final _relative = RegExp(r'''^(?:import|export|part) +['"](?!dart:|package:)([^'"]+)['"]''', multiLine: true);

bool _asksTheSystem(File file, Set<String> seen) {
  if (!seen.add(file.path) || !file.existsSync()) return false;
  final text = file.readAsStringSync();
  if (text.contains("'dart:io'")) return true;
  return _relative.allMatches(text).any((m) => _asksTheSystem(File.fromUri(file.uri.resolve(m[1]!)), seen));
}
