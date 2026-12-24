import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';

/// STAND-IN for the shared seconds left: `useSecondsLeft` of `left.ts`. Counts down to [until], on the client's clock, and
/// builds again only when the number changes.
class SecondsLeft extends StatefulWidget {
  const SecondsLeft({required this.until, required this.builder, super.key});

  /// In ms.
  final int until;
  final Widget Function(BuildContext context, int seconds) builder;

  @override
  State<SecondsLeft> createState() => _SecondsLeftState();
}

class _SecondsLeftState extends State<SecondsLeft> {
  /// More often than the seconds it counts, so that none is skipped on screen.
  static const _look = Duration(milliseconds: 250);

  late final FoldClient _client = ClientScope.of(context).client;
  late int _seconds = _now();
  Timer? _timer;

  int _now() => ((widget.until - _client.clock()) / 1000).ceil().clamp(0, 1 << 31);

  @override
  void initState() {
    super.initState();
    _start();
  }

  @override
  void didUpdateWidget(SecondsLeft old) {
    super.didUpdateWidget(old);
    if (old.until == widget.until) return;
    _seconds = _now();
    _start();
  }

  void _start() {
    _timer?.cancel();
    if (_seconds > 0) _timer = Timer.periodic(_look, (_) => _count());
  }

  void _count() {
    final seconds = _now();
    if (seconds == 0) _timer?.cancel();
    if (seconds != _seconds) setState(() => _seconds = seconds);
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.builder(context, _seconds);
}
