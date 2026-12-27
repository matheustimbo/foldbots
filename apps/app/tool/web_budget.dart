// Holds the web build to its budget: what a browser takes to the first screen, after gzip.
//
//   dart run tool/web_budget.dart
//
// It fails when a set of files is past its limit in perf/web.json. perf/README.md says when a limit may rise.
// And it fails when the whole page is more than the service takes: the service would not start with it.
import 'dart:convert';
import 'dart:io';

import 'web_limits.dart';

void main() {
  final budget = jsonDecode(File('perf/web.json').readAsStringSync()) as Map<String, Object?>;
  final gzip = GZipCodec(level: 9);
  var failed = false;
  for (final MapEntry(key: name, :value) in budget.entries) {
    if (value is! Map<String, Object?>) continue;
    final sizes = <String, int>{};
    for (final path in (value['files']! as List<Object?>).cast<String>()) {
      final built = File('build/web/$path');
      if (!built.existsSync()) {
        stderr.writeln(
          'FAIL $name: build/web/$path is not there. The build changed: say in perf/web.json what it loads now.',
        );
        exit(1);
      }
      sizes[path] = gzip.encode(built.readAsBytesSync()).length;
    }
    final total = sizes.values.fold(0, (sum, size) => sum + size);
    final limit = value['limit']! as int;
    final over = total > limit;
    failed |= over;
    stdout.writeln('${over ? 'FAIL' : 'ok  '} $name: $total bytes of $limit');
    if (over) {
      final largest = sizes.entries.toList()..sort((a, b) => b.value - a.value);
      for (final MapEntry(key: path, value: size) in largest.take(5)) {
        stdout.writeln('       $size $path');
      }
    }
  }
  final page = measured(Directory('build/web'));
  final limits = limitsIn(File('../../crates/central/src/limits.rs').readAsStringSync());
  final over = isPast(page, limits);
  failed |= over;
  stdout.writeln(
    '${over ? 'FAIL' : 'ok  '} the whole page: ${page.files} files of ${limits.files}, ${page.bytes} bytes of ${limits.bytes}, '
    'the most that the service takes',
  );
  if (failed) exit(1);
}
