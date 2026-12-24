// Measures the app in a profile or release build, and holds the numbers of the browser to their budget.
//
//   dart run tool/perf.dart web <build>                 fails when a number is past its limit in perf/frames.json
//   dart run tool/perf.dart app <program>               a desktop build: the program itself
//   dart run tool/perf.dart android <serial> <apk>      a device or an emulator that is on
//
// The builds are of test/demo/measure.dart. Each run is of a fresh start, there are three, and the middle one counts.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'chrome.dart';

const _runs = 3;
const _within = Duration(seconds: 60);

Future<void> main(List<String> args) async {
  final once = switch (args) {
    ['web', final build, ...] => () => _web(build),
    ['app', final program] => () => _program(program),
    ['android', final serial, final apk] => () => _android(serial, apk),
    _ => throw ArgumentError('See the top of tool/perf.dart'),
  };
  if (args case ['android', final serial, final apk]) await _adb(serial, ['install', '-r', apk]);
  final all = [for (var i = 0; i < _runs; i++) _flat(await once())];
  final middle = {
    for (final name in all.first.keys) name: ([for (final run in all) run[name] ?? 0]..sort())[_runs ~/ 2],
  };
  middle.forEach((name, value) => stdout.writeln('${name.padRight(28)} ${value.toStringAsFixed(1)}'));
  if (args.first != 'web' || !middle.containsKey('firstFrame.sinceLaunchMs')) return;

  final file = File('perf/frames.json');
  final budget = jsonDecode(file.readAsStringSync()) as Map<String, Object?>;
  final limits = budget['limits']! as Map<String, Object?>;
  for (final MapEntry(key: name, :value) in limits.entries) {
    if (middle[name]! <= (value! as num)) continue;
    stderr.writeln('FAIL $name: ${middle[name]!.toStringAsFixed(1)} is past $value');
    exitCode = 1;
  }
}

typedef _Run = ({Map<String, Object?> found, DateTime launched, double? toldMs});

/// Each number by its path, and how long the first frame took since the app was asked for.
Map<String, double> _flat(_Run run) {
  final out = <String, double>{};
  void walk(String path, Object? value) {
    if (value is num) out[path] = value.toDouble();
    if (value is Map<String, Object?>) {
      value.forEach((name, inside) => walk(path.isEmpty ? name : '$path.$name', inside));
    }
  }

  walk('', run.found);
  final at = out.remove('firstFrame.atEpochMs');
  if (at != null) out['firstFrame.sinceLaunchMs'] = run.toldMs ?? at - run.launched.millisecondsSinceEpoch;
  for (final name in ['memory.before', 'memory.after']) {
    if (out[name] case final bytes?) out[name] = bytes / (1 << 20);
  }
  return out;
}

Map<String, Object?>? _read(String line) {
  final at = line.indexOf('PERF {');
  return at < 0 ? null : jsonDecode(line.substring(at + 5)) as Map<String, Object?>;
}

Future<_Run> _web(String build) async {
  final site = await Site.serve(build);
  // The frames come from the graphics card of this computer, as in the owner's browser.
  final chrome = await Chrome.open(flags: Platform.isMacOS ? ['--enable-gpu', '--use-angle=metal'] : const []);
  try {
    final tab = await chrome.tab(scale: 2);
    final launched = DateTime.now();
    await tab.go('${site.address}/');
    final end = launched.add(_within);
    while (true) {
      for (final line in tab.said) {
        if (_read(line) case final found?) return (found: found, launched: launched, toldMs: null);
      }
      if (DateTime.now().isAfter(end)) throw TimeoutException('No PERF line\n${tab.errors.join('\n')}');
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
  } finally {
    await chrome.close();
    await site.close();
  }
}

Future<_Run> _program(String program) async {
  final launched = DateTime.now();
  final process = await Process.start(program, const []);
  final lines = StreamController<String>();
  try {
    for (final stream in [process.stdout, process.stderr]) {
      stream.transform(const Utf8Decoder(allowMalformed: true)).transform(const LineSplitter()).listen(lines.add);
    }
    final found = await lines.stream.map(_read).firstWhere((found) => found != null).timeout(_within);
    return (found: found!, launched: launched, toldMs: null);
  } finally {
    process.kill();
    await process.exitCode;
    await lines.close();
  }
}

Future<String> _adb(String serial, List<String> args) async {
  final sdk = Platform.environment['ANDROID_HOME'] ?? '${Platform.environment['HOME']}/Library/Android/sdk';
  final result = await Process.run('$sdk/platform-tools/adb', ['-s', serial, ...args]);
  if (result.exitCode != 0) throw StateError('adb ${args.first}: ${result.stderr}');
  return result.stdout as String;
}

Future<_Run> _android(String serial, String apk) async {
  const app = 'dev.foldbots.app';
  await _adb(serial, ['shell', 'am', 'force-stop', app]);
  await _adb(serial, ['logcat', '-c']);
  final launched = DateTime.now();
  // The time until its first frame, as the system tells it: the clock of the device is another one.
  final told = await _adb(serial, ['shell', 'am', 'start', '-W', '-n', '$app/.MainActivity']);
  final ms = double.parse(RegExp(r'TotalTime: (\d+)').firstMatch(told)![1]!);
  final end = launched.add(_within);
  while (true) {
    for (final line in const LineSplitter().convert(await _adb(serial, ['logcat', '-d', '-s', 'flutter']))) {
      if (_read(line) case final found?) return (found: found, launched: launched, toldMs: ms);
    }
    if (DateTime.now().isAfter(end)) throw TimeoutException('No PERF line');
    await Future<void>.delayed(const Duration(seconds: 1));
  }
}
