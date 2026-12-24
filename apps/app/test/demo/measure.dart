import 'dart:async';
import 'dart:convert';

import 'package:app/app.dart';
import 'package:app/platform/device_native.dart' if (dart.library.js_interop) 'package:app/platform/device_web.dart';
import 'package:app/routes/history_memory.dart' if (dart.library.js_interop) 'package:app/routes/history_web.dart';
import 'package:app/ui/icon.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/testing.dart';

import 'memory_native.dart' if (dart.library.js_interop) 'memory_web.dart';
import 'scenes.dart';

/// Measures the app on the device it runs on, and prints one line that starts with `PERF`: `tool/perf.dart` starts it and
/// reads that. It is for profile and release builds.
///
/// `--dart-define=measure=list`, which is what there is without it: the first frame of the list with 500 conversations,
/// and then the frames of a scroll to its end and back. `measure=icons`: what 300 icons cost as paths, and as letters of
/// a font.
Future<void> main() async {
  final started = DateTime.now();
  WidgetsFlutterBinding.ensureInitialized();
  final frames = <FrameTiming>[];
  final first = Completer<DateTime>();
  SchedulerBinding.instance.addTimingsCallback((timings) {
    // The engine tells of the first frame at once, and of the others together.
    if (!first.isCompleted) first.complete(DateTime.now());
    frames.addAll(timings);
  });

  /// The frames there are while [what] goes on.
  Future<Map<String, Object>> during(Future<void> Function() what) async {
    // The timings come up to a second late.
    await Future<void>.delayed(const Duration(milliseconds: 1200));
    frames.clear();
    await what();
    await Future<void>.delayed(const Duration(milliseconds: 1200));
    return {
      'frames': frames.length,
      'build': _spread([for (final frame in frames) frame.buildDuration]),
      'raster': _spread([for (final frame in frames) frame.rasterDuration]),
    };
  }

  final Map<String, Object> found;
  if (const String.fromEnvironment('measure') == 'icons') {
    final turn = ValueNotifier(0);
    Widget grid(Widget Function(int i, Color color) one) => ValueListenableBuilder(
      valueListenable: turn,
      builder: (context, turn, _) => Wrap(
        children: [for (var i = 0; i < 300; i++) one(i, Color(0xFF000000 | (i * 7919 + turn * 104729) & 0xFFFFFF))],
      ),
    );
    Future<Map<String, Object>> of(Widget child) {
      runApp(
        ColoredBox(
          color: const Color(0xFFFFFFFF),
          child: Directionality(textDirection: TextDirection.ltr, child: child),
        ),
      );
      return during(() async {
        for (var i = 0; i < 180; i++) {
          turn.value++;
          await SchedulerBinding.instance.endOfFrame;
        }
      });
    }

    found = {
      'paths': await of(grid((i, color) => PicIcon(Pic.values[i % Pic.values.length], color: color))),
      'letters': await of(
        grid(
          (i, color) => SizedBox.square(
            dimension: 24,
            child: Text(
              String.fromCharCode(65 + i % 26),
              style: TextStyle(fontFamily: 'Figtree', fontSize: 20, height: 1, color: color),
            ),
          ),
        ),
      ),
    };
  } else {
    runApp(FoldBotsApp(client: FakeClient(many()), history: deviceHistory(), device: openDevice()));
    final shown = await first.future;
    final before = residentBytes();
    final scroll = _listOf(WidgetsBinding.instance.rootElement!)!;
    final rolled = await during(() async {
      const time = Duration(seconds: 4);
      await scroll.animateTo(scroll.position.maxScrollExtent, duration: time, curve: Curves.linear);
      await scroll.animateTo(0, duration: time, curve: Curves.linear);
    });
    found = {
      'firstFrame': {
        'fromMainMs': shown.difference(started).inMicroseconds / 1000,
        'atEpochMs': shown.millisecondsSinceEpoch,
      },
      'scroll': rolled,
      'memory': {'before': ?before, 'after': ?residentBytes()},
    };
  }
  debugPrintSynchronously(
    'PERF ${jsonEncode({'mode': kReleaseMode
        ? 'release'
        : kProfileMode
        ? 'profile'
        : 'debug', ...found})}',
  );
}

ScrollController? _listOf(Element element) {
  if (element.widget case CustomScrollView(:final controller?)) return controller;
  ScrollController? found;
  element.visitChildren((child) => found ??= _listOf(child));
  return found;
}

/// In milliseconds.
Map<String, double> _spread(List<Duration> all) {
  final sorted = [for (final each in all) each.inMicroseconds / 1000]..sort();
  double at(double part) => sorted.isEmpty ? 0 : sorted[((sorted.length - 1) * part).round()];
  return {'p50': at(0.5), 'p90': at(0.9), 'p99': at(0.99), 'max': at(1)};
}
