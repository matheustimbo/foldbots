import 'dart:async';
import 'dart:convert';
import 'dart:math';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/scheduler.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import 'many.dart';

/// One screen to measure for [_length]. With no Foldie, a dot is painted again in every frame: what
/// the platform asks for any frame, to read the others against.
typedef _Case = ({String name, int count, FoldieState? state, bool still, bool reacting});

const _cases = <_Case>[
  (name: 'no Foldie', count: 0, state: null, still: false, reacting: false),
  (name: '1 thinking', count: 1, state: .thinking, still: false, reacting: false),
  (name: '12 thinking', count: 12, state: .thinking, still: false, reacting: false),
  (name: '50 thinking', count: 50, state: .thinking, still: false, reacting: false),
  (name: '12 mixed', count: 12, state: null, still: false, reacting: false),
  (name: '50 mixed', count: 50, state: null, still: false, reacting: false),
  (name: '50 reacting', count: 50, state: null, still: false, reacting: true),
  (name: '12 idle', count: 12, state: .idle, still: false, reacting: false),
  (name: '50 still', count: 50, state: null, still: true, reacting: false),
];
const _length = Duration(seconds: int.fromEnvironment('seconds', defaultValue: 5));
const _settle = Duration(seconds: 1);

/// Measures each case and prints lines of `FOLDIES_BENCH {json}`: the device, each case, the end.
/// Android cuts a longer line. Nothing of its own moves or is
/// built while it measures: an engine that draws a frame then was asked to by a Foldie.
class Bench extends StatefulWidget {
  const Bench({super.key});

  @override
  State<Bench> createState() => _BenchState();
}

class _BenchState extends State<Bench> {
  final _controllers = List.generate(50, (_) => FoldieController());
  final _timings = <ui.FrameTiming>[];
  int _at = 0;
  final _rows = <Map<String, Object>>[];

  @override
  void initState() {
    super.initState();
    unawaited(_run());
  }

  Future<void> _run() async {
    final view = ui.PlatformDispatcher.instance.views.first;
    _say({
      'mode': kReleaseMode ? 'release' : (kProfileMode ? 'profile' : 'debug'),
      'platform': kIsWeb ? 'web${kIsWasm ? ' wasm' : ' js'}' : defaultTargetPlatform.name,
      'refreshRate': view.display.refreshRate,
      'pixelRatio': view.devicePixelRatio,
    });
    SchedulerBinding.instance.addTimingsCallback(_timings.addAll);
    for (var i = 0; i < _cases.length; i++) {
      setState(() => _at = i);
      await Future<void>.delayed(_settle);
      final from = ui.PlatformDispatcher.instance.frameData.frameNumber;
      final poke = _cases[i].reacting
          ? Timer.periodic(const Duration(milliseconds: 600), (_) {
              for (final c in _controllers) {
                c.react(FoldieReaction.tap, force: true);
              }
            })
          : null;
      final watch = Stopwatch()..start();
      _timings.clear();
      await Future<void>.delayed(_length);
      final seconds = watch.elapsedMicroseconds / 1e6;
      poke?.cancel();
      final to = ui.PlatformDispatcher.instance.frameData.frameNumber;
      // The engine hands timings over in batches, up to a second late.
      await Future<void>.delayed(_settle);
      final row = _row(_cases[i], seconds, from, to);
      _rows.add(row);
      _say(row);
    }
    SchedulerBinding.instance.removeTimingsCallback(_timings.addAll);
    _say({'end': true});
    setState(() => _at = _cases.length);
  }

  // ignore: avoid_print
  void _say(Map<String, Object> what) => print('FOLDIES_BENCH ${jsonEncode(what)}');

  Map<String, Object> _row(_Case shown, double seconds, int from, int to) {
    final timings = [
      for (final t in _timings)
        if (t.frameNumber > from && t.frameNumber <= to) t,
    ];
    List<double> sorted(Duration Function(ui.FrameTiming) of) =>
        [for (final t in timings) of(t).inMicroseconds / 1000]..sort();
    double at(List<double> values, double p) =>
        values.isEmpty ? 0 : values[(p * (values.length - 1)).round()];
    final build = sorted((t) => t.buildDuration);
    final raster = sorted((t) => t.rasterDuration);
    final period = 1e6 / ui.PlatformDispatcher.instance.views.first.display.refreshRate;
    var dropped = 0;
    for (var i = 1; i < timings.length; i++) {
      final gap =
          timings[i].timestampInMicroseconds(ui.FramePhase.vsyncStart) -
          timings[i - 1].timestampInMicroseconds(ui.FramePhase.vsyncStart);
      dropped += max(0, (gap / period).round() - 1);
    }
    return {
      'name': shown.name,
      'seconds': seconds,
      'frames': to - from,
      'timed': timings.length,
      // Only a face that never rests should have a frame in every refresh.
      'dropped': ?(shown.count == 0 || shown.state == FoldieState.thinking ? dropped : null),
      'late': timings
          .where(
            (t) => max(t.buildDuration.inMicroseconds, t.rasterDuration.inMicroseconds) > period,
          )
          .length,
      'build': [at(build, .5), at(build, .95), at(build, 1)],
      'raster': [at(raster, .5), at(raster, .95), at(raster, 1)],
    };
  }

  @override
  Widget build(BuildContext context) {
    if (_at == _cases.length) {
      return SelectableText(const JsonEncoder.withIndent(' ').convert(_rows));
    }
    final c = _cases[_at];
    if (c.count == 0) return const _Dot();
    return Many(
      key: ValueKey(_at),
      count: c.count,
      state: c.state,
      reducedMotion: c.still,
      controllers: _controllers,
    );
  }
}

class _Dot extends StatefulWidget {
  const _Dot();

  @override
  State<_Dot> createState() => _DotState();
}

class _DotState extends State<_Dot> with SingleTickerProviderStateMixin {
  late final _turn = AnimationController(vsync: this, duration: const Duration(seconds: 1))
    ..repeat();

  @override
  void dispose() {
    _turn.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => RepaintBoundary(
    child: CustomPaint(size: const Size.square(48), painter: _DotPainter(_turn)),
  );
}

class _DotPainter extends CustomPainter {
  _DotPainter(this.turn) : super(repaint: turn);

  final Animation<double> turn;

  @override
  void paint(Canvas canvas, Size size) =>
      canvas.drawCircle(Offset(size.width * turn.value, 24), 4, Paint()..color = Colors.white);

  @override
  bool shouldRepaint(_DotPainter old) => turn != old.turn;
}
