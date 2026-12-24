import 'dart:async';

import 'package:flutter/widgets.dart';

import '../store/select.dart';

/// Builds with true from [ms] after [since] on, by the service's clock, and with false before it and while [since] is
/// null. `useOnceAfter`.
class OnceAfter extends StatefulWidget {
  const OnceAfter({required this.since, required this.ms, required this.builder, super.key});
  final int? since;
  final int ms;
  final Widget Function(BuildContext context, bool isOver) builder;

  @override
  State<OnceAfter> createState() => _OnceAfterState();
}

class _OnceAfterState extends State<OnceAfter> {
  Timer? _timer;
  bool _isOver = false;

  @override
  void initState() {
    super.initState();
    _wait();
  }

  @override
  void didUpdateWidget(OnceAfter old) {
    super.didUpdateWidget(old);
    if (old.since != widget.since || old.ms != widget.ms) _wait();
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  void _wait() {
    _timer?.cancel();
    final since = widget.since;
    final left = since == null ? null : since + widget.ms - ClientScope.of(context).client.serviceNow();
    _isOver = left != null && left <= 0;
    if (left != null && left > 0) _timer = Timer(Duration(milliseconds: left), () => setState(() => _isOver = true));
  }

  @override
  Widget build(BuildContext context) => widget.builder(context, _isOver);
}
