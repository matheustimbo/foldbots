import 'dart:async';
import 'dart:math';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';
import '../../theme/theme.dart';

/// Stand-in for a shared one, as `useSecondsLeft` of the React app: counts down to [until], on the client's clock, and
/// builds only when a second went by.
class SecondsLeft extends StatefulWidget {
  const SecondsLeft({required this.until, required this.builder, super.key});

  /// Null: there is nothing to wait for.
  final int? until;
  final Widget Function(BuildContext context, int? seconds) builder;

  @override
  State<SecondsLeft> createState() => _SecondsLeftState();
}

class _SecondsLeftState extends State<SecondsLeft> {
  /// More often than the seconds it counts, so that none is skipped on screen.
  static const _look = Duration(milliseconds: 250);
  late final FoldClient _client = ClientScope.of(context).client;
  Timer? _timer;
  int? _seconds;

  int? _left() => switch (widget.until) {
    null => null,
    final until => max(0, ((until - _client.clock()) / 1000).ceil()),
  };

  void _start() {
    _timer?.cancel();
    _timer = widget.until == null
        ? null
        : Timer.periodic(_look, (_) {
            final now = _left();
            if (now != _seconds) setState(() => _seconds = now);
          });
    _seconds = _left();
  }

  @override
  void initState() {
    super.initState();
    _start();
  }

  @override
  void didUpdateWidget(SecondsLeft old) {
    super.didUpdateWidget(old);
    if (old.until != widget.until) _start();
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.builder(context, _seconds);
}

/// Stand-in for a shared one, as `TimeRing` of the React app's `Card.tsx`: how much of a link's time is left.
class TimeRing extends StatelessWidget {
  const TimeRing({required this.seconds, required this.color, super.key});
  final int seconds;
  final Color color;

  /// How long a link lasts, by the contract.
  static const _lasts = 300;

  @override
  Widget build(BuildContext context) => CustomPaint(
    size: const Size.square(15),
    painter: _RingPainter(min(1, seconds / _lasts), color, context.fold.color.ringTrack),
  );
}

class _RingPainter extends CustomPainter {
  const _RingPainter(this.part, this.color, this.track);
  final double part;
  final Color color;
  final Color track;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2
      ..color = track;
    final around = Rect.fromCircle(center: size.center(Offset.zero), radius: 5.8);
    canvas
      ..drawOval(around, paint)
      ..drawArc(around, -pi / 2, 2 * pi * part, false, paint..color = color);
  }

  @override
  bool shouldRepaint(_RingPainter old) => old.part != part || old.color != color || old.track != track;
}
