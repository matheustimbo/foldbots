import 'dart:async';

/// A clock moved by hand. Between timers it lets every future and microtask run.
final class Clock {
  int _now = 0;
  final _timers = <_Timer>[];

  /// Every wait asked for, in ms, in order.
  final waits = <int>[];

  /// The time, in ms since it was made.
  int now() => _now;
  int get pending => _timers.length;

  void Function() setTimer(void Function() run, int ms) {
    final timer = _Timer(_now + ms, run);
    _timers.add(timer);
    waits.add(ms);
    return () => _timers.remove(timer);
  }

  /// Lets what is ready run, without moving the time.
  Future<void> settle() => Future<void>.delayed(Duration.zero);

  Future<void> advance(int ms) async {
    final end = _now + ms;
    await settle();
    for (;;) {
      _Timer? next;
      for (final timer in _timers) {
        if (timer.at <= end && (next == null || timer.at < next.at)) {
          next = timer;
        }
      }
      if (next == null) break;
      _timers.remove(next);
      if (next.at > _now) _now = next.at;
      next.run();
      await settle();
    }
    _now = end;
  }
}

final class _Timer {
  _Timer(this.at, this.run);
  final int at;
  final void Function() run;
}
