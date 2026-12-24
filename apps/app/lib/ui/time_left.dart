import 'dart:async';
import 'dart:math';

import 'package:flutter/widgets.dart';

import '../store/select.dart';
import '../theme/theme.dart';

/// What is left of the time of a link, or of a pause.
@immutable
class TimeLeft {
  const TimeLeft(this.seconds);

  /// How long a link lasts, in seconds. The contract says it.
  static const _lasts = 300;

  final int seconds;

  /// Of the whole time of a link, from 0 to 1.
  double get part => min(1, seconds / _lasts);
}

/// Counts down to [until], on the client's clock, and builds only when the seconds change. It gives null while there is
/// nothing to wait for.
class CountDown extends StatefulWidget {
  const CountDown({required this.until, required this.builder, super.key});

  /// As the client gives the end of a link, in ms.
  final int? until;
  final Widget Function(BuildContext context, TimeLeft? left) builder;

  @override
  State<CountDown> createState() => _CountDownState();
}

class _CountDownState extends State<CountDown> {
  /// More often than the seconds it counts, so that none is skipped on screen.
  static const _look = Duration(milliseconds: 250);
  Timer? _timer;
  int? _seconds;

  int? _now() {
    final until = widget.until;
    return until == null ? null : max(0, ((until - ClientScope.of(context).client.clock()) / 1000).ceil());
  }

  void _start() {
    _timer?.cancel();
    _seconds = _now();
    _timer = widget.until == null ? null : Timer.periodic(_look, (_) => _tick());
  }

  void _tick() {
    final now = _now();
    if (now != _seconds) setState(() => _seconds = now);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _start();
  }

  @override
  void didUpdateWidget(CountDown old) {
    super.didUpdateWidget(old);
    if (old.until != widget.until) _start();
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final seconds = _seconds;
    return widget.builder(context, seconds == null ? null : TimeLeft(seconds));
  }
}

/// What is left of a time, as a ring in the colour of the words beside it. [part] is from 0 to 1.
class TimeRing extends StatelessWidget {
  const TimeRing(this.part, {super.key});
  final double part;

  @override
  Widget build(BuildContext context) => CustomPaint(
    size: const Size.square(15),
    painter: _Ring(
      part: part.clamp(0, 1),
      track: context.fold.color.ringTrack,
      color: DefaultTextStyle.of(context).style.color ?? context.fold.color.text,
    ),
  );
}

class _Ring extends CustomPainter {
  const _Ring({required this.part, required this.track, required this.color});
  final double part;
  final Color track;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final ring = Rect.fromCircle(center: size.center(Offset.zero), radius: 5.8);
    final line = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2;
    canvas
      ..drawOval(ring, line..color = track)
      ..drawArc(ring, -pi / 2, 2 * pi * part, false, line..color = color);
  }

  @override
  bool shouldRepaint(_Ring old) => old.part != part || old.track != track || old.color != color;
}
