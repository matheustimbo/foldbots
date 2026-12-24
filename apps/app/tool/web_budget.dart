// Holds the web build to its budget: what a browser takes to the first screen, after gzip.
//
//   dart run tool/web_budget.dart          fails when a set of files is past its limit in perf/web.json
//   dart run tool/web_budget.dart --write  writes the limits anew: what there is now, and a tenth more
import 'dart:convert';
import 'dart:io';

void main(List<String> args) {
  final file = File('perf/web.json');
  final budget = jsonDecode(file.readAsStringSync()) as Map<String, Object?>;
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
    if (args.contains('--write')) value['limit'] = (total * 1.1 / 1000).ceil() * 1000;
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
  if (args.contains('--write')) file.writeAsStringSync('${const JsonEncoder.withIndent('  ').convert(budget)}\n');
  if (failed) exit(1);
}
