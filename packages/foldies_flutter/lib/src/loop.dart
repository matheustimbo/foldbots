import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/scheduler.dart';

/// What the loop moves.
abstract interface class Animated {
  /// Whether a frame painted now would show any of it.
  bool get onScreen;

  /// Its middle, in global coordinates.
  Offset get center;

  /// How far from its middle, in logical px, the pointer moves it; 0 when it cannot.
  double get pointerReach;

  /// Advances and repaints. Returns the time until which it would only draw the same again:
  /// [now] or earlier to go on with the next frame, infinity to sleep until it is woken.
  double step(double now, double dt);
}

class _Entry {
  _Entry(this.item);

  final Animated item;
  bool visible = false;
  bool broken = false;

  /// Sleeps until this time.
  double until = 0;
  double checkedAt = 0;
}

/// One frame callback for every Foldie of the app. It asks for frames only while one that is on
/// screen moves: it steps nobody who is off screen, under another route or between two motions,
/// and Flutter gives no frames to an app that is hidden. Times are in ms on a clock of its own.
class FoldieLoop {
  FoldieLoop._();

  /// The app's loop. It does nothing before the first avatar joins.
  static final instance = FoldieLoop._();

  /// An avatar that moves is looked for on screen this often.
  static const _checkEveryMs = 250.0;

  final _entries = <Animated, _Entry>{};
  bool _watchesFrames = false;

  int? _frame;
  Timer? _alarm;

  /// The timestamp of the last frame, or null when the loop had stopped.
  Duration? _last;
  double _time = 0;

  /// Runs since [_time] was set.
  final _since = Stopwatch()..start();

  /// Where the mouse is and since when, and where a finger is on the glass.
  Offset? mouse;
  double mouseAt = 0;
  Offset? finger;
  bool _pointerMoved = false;

  double get now => _time + _since.elapsedMicroseconds / 1000;

  void add(Animated item) {
    if (_entries.isEmpty) GestureBinding.instance.pointerRouter.addGlobalRoute(_onPointer);
    if (!_watchesFrames) {
      _watchesFrames = true;
      // The frame that builds the first avatar does not run a callback added during it.
      SchedulerBinding.instance
        ..addPersistentFrameCallback((_) => _look())
        ..addPostFrameCallback((_) => _look());
    }
    _entries[item] = _Entry(item);
  }

  void remove(Animated item) {
    if (_entries.remove(item) == null || _entries.isNotEmpty) return;
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_onPointer);
    mouse = finger = null;
    _pointerMoved = false;
    _stop();
  }

  /// Something changed for this avatar: it moves again from the next frame on.
  void wake(Animated item) {
    final entry = _entries[item];
    if (entry == null) return;
    entry.until = 0;
    if (entry.visible && !entry.broken) _request();
  }

  /// After each frame of the app, whoever caused it: nothing comes on screen without one.
  void _look() {
    if (_entries.isEmpty) return;
    var changed = false;
    for (final entry in _entries.values) {
      if (entry.broken) continue;
      if (entry.visible && (entry.until > _time || _time - entry.checkedAt < _checkEveryMs)) {
        continue;
      }
      entry.checkedAt = _time;
      final visible = entry.item.onScreen;
      if (visible != entry.visible) {
        entry.visible = visible;
        changed = true;
      }
    }
    if (changed) _schedule();
  }

  void _request() {
    _alarm?.cancel();
    _alarm = null;
    _frame ??= SchedulerBinding.instance.scheduleFrameCallback(_run);
  }

  void _stop() {
    _alarm?.cancel();
    _alarm = null;
    if (_frame case final id?) SchedulerBinding.instance.cancelFrameCallbackWithId(id);
    _frame = null;
    _setTime(now);
    _last = null;
  }

  void _setTime(double time) {
    _time = time;
    _since.reset();
  }

  /// Asks for the next frame, or for an alarm when the first avatar to move again does so later.
  void _schedule() {
    if (_frame != null) return;
    var next = double.infinity;
    for (final entry in _entries.values) {
      if (entry.visible && !entry.broken && entry.until < next) next = entry.until;
    }
    if (next <= now) return _request();
    _stop();
    if (next == double.infinity) return;
    _alarm = Timer(Duration(microseconds: ((next - now) * 1000).ceil()), () {
      // The clock may have stood still while the device slept.
      if (now < next) _setTime(next);
      _request();
    });
  }

  void _run(Duration timestamp) {
    _frame = null;
    final last = _last;
    final passed = last == null ? 16.0 : (timestamp - last).inMicroseconds / 1000;
    _setTime(last == null ? now : _time + passed);
    _last = timestamp;
    final dt = clampDouble(passed / 1000, 0.001, 0.05);
    if (_pointerMoved) _wakeNearPointer();
    for (final entry in _entries.values) {
      if (!entry.visible || entry.broken || entry.until > _time) continue;
      _guard(entry, () => entry.until = entry.item.step(_time, dt));
    }
    _schedule();
  }

  /// One avatar that throws leaves the loop; the others keep moving.
  void _guard(_Entry entry, VoidCallback body) {
    try {
      body();
    } catch (error, stack) {
      entry.broken = true;
      FlutterError.reportError(
        FlutterErrorDetails(exception: error, stack: stack, library: 'foldies_flutter'),
      );
    }
  }

  void _wakeNearPointer() {
    _pointerMoved = false;
    final at = finger ?? mouse;
    if (at == null) return;
    for (final entry in _entries.values) {
      if (!entry.visible || entry.broken || entry.until <= _time) continue;
      _guard(entry, () {
        final reach = entry.item.pointerReach;
        if (reach > 0 && (entry.item.center - at).distance <= reach) entry.until = 0;
      });
    }
  }

  void _onPointer(PointerEvent event) {
    // Scrolling on a trackpad: no finger is on the screen, and none would lift.
    if (event.kind == PointerDeviceKind.trackpad) return;
    if (event.kind == PointerDeviceKind.mouse) {
      mouse = event is PointerRemovedEvent ? null : event.position;
      mouseAt = now;
      if (mouse == null) return;
    } else {
      final lifted =
          event is PointerUpEvent || event is PointerCancelEvent || event is PointerRemovedEvent;
      finger = lifted ? null : event.position;
      if (lifted) return;
    }
    if (_pointerMoved) return;
    _pointerMoved = _entries.values.any((e) => e.visible && !e.broken && e.item.pointerReach > 0);
    if (_pointerMoved) _request();
  }
}
