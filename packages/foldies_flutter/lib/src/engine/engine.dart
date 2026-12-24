import 'dart:math' as math;
import 'dart:typed_data';

import '../generated/keys.g.dart';
import '../generated/look.g.dart';
import '../generated/motion.g.dart';
import 'motion_types.dart';
import 'sample.dart';

/// Sizes up to this many px follow the study's list rules: 60% amplitude, no breathing, no zz.
const double smallSize = 64;

/// Where the avatar's attention points, in px from the avatar's centre.
typedef Target = ({double dx, double dy});

/// What one tick of an engine draws.
class Frame {
  /// By [Channel].
  final values = Float64List(Channel.names.length);
  EyeShape eyes = EyeShape.open;

  /// The mouth the state draws over the look's own, or null.
  FoldieMouth? mouth;
  FoldColor foldColor = FoldColor.own;
  double foldClose = 1;
  bool small = false;
}

class _Spring {
  double x = 0;
  double v = 0;

  void step(double target, double k, double c, double dt) {
    if (x == target && v == 0) return;
    final steps = math.max(1, (dt / 0.016).ceil());
    final h = dt / steps;
    for (var i = 0; i < steps; i++) {
      v += (k * (target - x) - c * v) * h;
      x += v * h;
    }
  }

  void stop(double at) {
    x = at;
    v = 0;
  }

  bool settled(double target) => (x - target).abs() < 1e-3 && v.abs() < 1e-3;
}

class _ActiveReaction {
  _ActiveReaction(this.name, this.tracks, this.duration, this.start, this.amp, this.reduced);

  /// The reaction after the temperament's variant, or null for a state's entry.
  final FoldieReaction? name;
  final Tracks tracks;
  final double duration;
  final double start;
  final double amp;
  final ReducedPose? reduced;

  bool get entry => name == null;
}

class _ActiveModifier {
  _ActiveModifier(this.name, this.base, this.start, this.weight) : def = modifiers[name.index];

  final FoldieModifier name;
  final FoldieModifier base;
  final ModifierDef def;
  final double start;
  bool on = true;
  double weight;
}

double _clamp(double v, double a, double b) => v < a ? a : (v > b ? b : v);
double _hypot(double x, double y) => math.sqrt(x * x + y * y);

/// One Foldie's motion: the state's pose and cycle, modifiers, reactions, blink, gaze and springs,
/// summed per channel as the study defines. Pure: time and input come in, a frame goes out. Times
/// are in ms.
class FoldieEngine {
  FoldieEngine({
    required FoldieState state,
    required FoldieTemperament temperament,
    required double size,
    required double now,
    required double Function() random,
  }) : _state = state,
       _def = states[state.index],
       _temperament = temperaments[temperament.index],
       _size = size,
       _stateStart = now,
       _random = random {
    _fold = _def.fold;
    for (final (channel, value) in _def.pose) {
      _springs[channel].x = value;
    }
    _nextBlink = now + 800 + _random() * 4000;
    _applySize();
  }

  FoldieState _state;
  StateDef _def;
  TemperamentDef _temperament;
  double _size;
  double _stateStart;
  final double Function() _random;

  final _frame = Frame();
  final _pose = Float64List(Channel.names.length);
  final _springs = List.generate(Channel.names.length, (_) => _Spring(), growable: false);
  final _gazeX = _Spring();
  final _gazeY = _Spring();
  double _aimX = 0;
  double _aimY = 0;
  double _attention = 0;

  final _reactions = <_ActiveReaction>[];
  final _modifiers = <_ActiveModifier>[];
  final _cooldowns = <FoldieReaction, double>{};
  List<double> _taps = [];

  late double _nextBlink;
  double _blinkStart = -1e9;

  late FoldColor _fold;
  double? _flipStart;
  double _jitter = 1;
  double _phase = 0;

  Target? _drag;
  final _dragX = _Spring();
  final _dragY = _Spring();
  final _inertia = _Spring();
  double _inertiaTarget = 0;
  double _inertiaDirection = 1;
  double _fingerLean = 0;

  FoldieState get state => _state;
  bool get _small => _size <= smallSize;

  /// How many reactions play now, the state's entry included.
  int get reactionCount => _reactions.length;

  void _applySize() {
    _jitter = _small ? 0.85 + _random() * 0.3 : 1;
    _phase = _small ? _random() * 10000 : 0;
  }

  void setSize(double size) {
    if (size == _size) return;
    _size = size;
    _applySize();
  }

  void setTemperament(FoldieTemperament temperament) {
    _temperament = temperaments[temperament.index];
  }

  void setState(FoldieState state, double now, {required bool reduced}) {
    if (state == _state) return;
    _state = state;
    _def = states[state.index];
    _stateStart = now;
    for (final m in _modifiers) {
      if (m.def.onlyIn != null && m.def.onlyIn != state) m.on = false;
    }
    _reactions.removeWhere((r) => r.entry);
    if (reduced) {
      _flipStart = null;
      _fold = _def.fold;
      return;
    }
    _flipStart = now;
    final entry = _def.entry;
    if (entry != null) {
      _reactions.add(_ActiveReaction(null, entry, entry.end, now, _amplitude(1), null));
    }
  }

  double _amplitude(double extra) => _temperament.amp * extra * (_small ? smallAmp : 1);

  bool _finished(_ActiveReaction r, double now) {
    final reduced = r.reduced;
    if (reduced != null) return now - r.start > (reduced.duration ?? r.duration);
    return (now - r.start) * (r.entry ? 1 : _temperament.pace) > r.duration;
  }

  /// Plays a reaction once on top of the state. Returns false when it is cooling down. A reaction
  /// of the same kind that is still playing starts over instead of playing twice. At most
  /// [maxReactions] play at once besides the state's entry: a new kind replaces the one that
  /// started first.
  bool react(
    FoldieReaction name,
    double now, {
    required bool reduced,
    double amp = 1,
    bool force = false,
  }) {
    final resolved = _temperament.reactions[name] ?? name;
    final def = reactions[resolved.index];
    if (!force && (_cooldowns[name] ?? 0) > now) return false;
    _cooldowns[name] = now + def.cooldown;
    if (reduced && def.reduced == null) return true;
    _reactions.removeWhere((r) => r.name == resolved || _finished(r, now));
    if (_reactions.where((r) => !r.entry).length >= maxReactions) {
      _reactions.removeAt(_reactions.indexWhere((r) => !r.entry));
    }
    _reactions.add(
      _ActiveReaction(
        resolved,
        def.tracks,
        def.duration,
        now,
        reduced ? 1 : _amplitude(amp),
        reduced ? def.reduced : null,
      ),
    );
    return true;
  }

  /// A short tap: a squash, or dizziness after the temperament's count of taps inside the window.
  FoldieReaction tap(double now, {required bool reduced}) {
    _taps = [
      for (final t in _taps)
        if (now - t < tapWindowMs) t,
      now,
    ];
    if (_taps.length >= _temperament.tapsToDizzy &&
        react(FoldieReaction.dizzy, now, reduced: reduced)) {
      _taps = [];
      return FoldieReaction.dizzy;
    }
    react(FoldieReaction.tap, now, reduced: reduced, force: true);
    return FoldieReaction.tap;
  }

  /// Turns a modifier on or off. It blends in and out over the study's enter and leave times.
  void hold(FoldieModifier name, bool on, double now, {required bool reduced}) {
    final resolved = _temperament.modifiers[name] ?? name;
    if (on) {
      final onlyIn = modifiers[resolved.index].onlyIn;
      if (onlyIn != null && onlyIn != _state) return;
    }
    var present = false;
    for (final m in _modifiers) {
      if (on && m.name == resolved) {
        m.on = true;
        present = true;
      } else if (m.base == name) {
        m.on = false;
      }
    }
    if (on && !present) _modifiers.add(_ActiveModifier(resolved, name, now, reduced ? 1 : 0));
  }

  bool holding(FoldieModifier name) => _modifiers.any((m) => m.base == name && m.on);

  /// Finger offset in units while dragged, or null when released.
  void setDrag(Target? offset) => _drag = offset;

  /// −1 to 1: the side of the finger during a long press.
  void setFingerLean(double lean) => _fingerLean = _clamp(lean, -1, 1);

  /// 0 to 1: how hard the page scrolls, and its direction.
  void setScroll(double amount, double direction) {
    _inertiaTarget = _clamp(amount, 0, 1);
    _inertiaDirection = direction < 0 ? -1 : 1;
  }

  bool get _dragging =>
      _drag != null || _dragX.x.abs() + _dragY.x.abs() + _dragX.v.abs() + _dragY.v.abs() > 0.01;
  bool get _scrolling => _inertiaTarget != 0 || _inertia.x.abs() + _inertia.v.abs() > 0.001;

  bool get _cycleSilenced => _modifiers.any((m) => m.weight > 0.5 && m.def.silencesStateCycle);

  /// Until when a tick with the same input draws what the last one drew: [now] when the next one
  /// may differ, infinity when only a call to this engine can change it. The TypeScript engine only
  /// knows the two ends; this one also knows the pauses inside a cycle and between blinks, so a
  /// loop can stop asking for frames during them.
  double quietUntil(double now, {required bool reduced, required Target? target}) {
    if (target != null && !reduced) return now;
    if (_reactions.isNotEmpty || _flipStart != null) return now;
    if (reduced) return _modifiers.every((m) => m.on) ? double.infinity : now;
    if (_dragging || _scrolling || _attention > 1e-3) return now;
    if (!_gazeX.settled(_aimX) || !_gazeY.settled(_aimY)) return now;
    for (final m in _modifiers) {
      if (m.on ? m.weight < 1 : m.weight > 0) return now;
    }
    _fillPose(reduced: false);
    for (var c = 0; c < _pose.length; c++) {
      if (c == Channel.gazeX || c == Channel.gazeY) continue;
      if (!_springs[c].settled(_pose[c])) return now;
    }

    var until = double.infinity;
    if (_frame.eyes == EyeShape.open) {
      if (now - _blinkStart <= blinkTracks.end) return now;
      until = _nextBlink;
    }
    void hold(NumberTrack track, double at, double period, double pace) {
      until = math.min(until, now + holdsFor(track, at, period) / pace);
    }

    final cycle = _def.cycle;
    if (cycle != null && !_cycleSilenced) {
      final pace = _temperament.pace * _statePace;
      final at = ((now - _stateStart) * pace + _phase) % cycle.period;
      for (final track in cycle.tracks) {
        if (_size >= track.minSize) hold(track, at, cycle.period, pace);
      }
    }
    for (final m in _modifiers) {
      final cycle = m.def.cycle;
      if (cycle == null) continue;
      final at = ((now - m.start) * _temperament.pace) % cycle.period;
      for (final track in cycle.tracks) {
        if (track.channel == Channel.fxSleep && _small) continue;
        hold(track, at, cycle.period, _temperament.pace);
      }
    }
    return until;
  }

  double get _statePace {
    var pace = 1.0;
    for (final m in _modifiers) {
      if (m.weight > 0.5) pace = m.def.statePace ?? pace;
    }
    return pace;
  }

  void _fillPose({required bool reduced}) {
    _pose.fillRange(0, _pose.length, 0);
    for (final (channel, value) in _def.pose) {
      _pose[channel] = value;
    }
    for (final m in _modifiers) {
      for (final (channel, value) in reduced ? m.def.reduced.pose : m.def.pose) {
        _pose[channel] += value * m.weight;
      }
    }
  }

  /// Advances by [dt] seconds to [now]. The frame returned is this engine's only one: the next tick
  /// writes over it.
  Frame tick(double now, double dt, {required bool reduced, required Target? target}) {
    final t = _temperament;
    final out = _frame.values;
    out.fillRange(0, out.length, 0);
    var eyes = _def.eyes;

    (double, double)? fixedGaze;
    for (final m in _modifiers) {
      final span = m.on ? m.def.enter : m.def.leave;
      m.weight = reduced
          ? (m.on ? 1 : 0)
          : _clamp(m.weight + (m.on ? 1 : -1) * dt * 1000 / math.max(1, span), 0, 1);
      if (m.weight > 0.5) {
        eyes = (reduced ? m.def.reduced.eyes : m.def.eyes) ?? eyes;
        fixedGaze = m.def.fixedGaze ?? fixedGaze;
      }
    }
    _modifiers.removeWhere((m) => !m.on && m.weight == 0);

    _fillPose(reduced: reduced);
    final k = poseSpring.k * t.spring * _jitter;
    final c = poseSpring.c * math.sqrt(t.spring * _jitter);
    for (var i = 0; i < out.length; i++) {
      final spring = _springs[i];
      if (i == Channel.gazeX || i == Channel.gazeY) {
        // The gaze has a spring of its own: until step 8 its channels hold where it aims.
        out[i] = _pose[i];
        continue;
      }
      reduced ? spring.stop(_pose[i]) : spring.step(_pose[i], k, c, dt);
      out[i] = spring.x;
    }

    final cycle = _def.cycle;
    if (cycle != null && !_cycleSilenced) {
      final at = reduced
          ? cycle.reducedFrame
          : ((now - _stateStart) * t.pace * _statePace + _phase) % cycle.period;
      for (final track in cycle.tracks) {
        if (_size >= track.minSize) out[track.channel] += sampleNumber(track, at);
      }
    }

    if (!reduced) {
      for (final m in _modifiers) {
        final cycle = m.def.cycle;
        if (cycle == null) continue;
        final at = ((now - m.start) * t.pace) % cycle.period;
        for (final track in cycle.tracks) {
          if (track.channel == Channel.fxSleep && _small) continue;
          final weight = track.fixed ? (m.weight > 0.5 ? 1 : 0) : m.weight;
          out[track.channel] += sampleNumber(track, at) * weight;
        }
      }
    }

    _reactions.removeWhere((r) => _finished(r, now));
    for (final r in _reactions) {
      final still = r.reduced;
      if (still != null) {
        for (final (channel, value) in still.pose) {
          out[channel] += value;
        }
        eyes = still.eyes ?? eyes;
        continue;
      }
      final at = (now - r.start) * (r.entry ? 1 : t.pace);
      for (final track in r.tracks.shapes) {
        eyes = sampleShape(track, at) ?? eyes;
      }
      for (final track in r.tracks.numbers) {
        out[track.channel] += sampleNumber(track, at) * (track.fixed ? 1 : r.amp);
      }
    }

    if (!reduced && eyes == EyeShape.open) {
      if (now >= _nextBlink) {
        _blinkStart = now;
        final (a, b) = blinkInterval;
        _nextBlink = now + a + _random() * (b - a);
      }
      final since = now - _blinkStart;
      if (since <= blinkTracks.end) {
        for (final track in blinkTracks.numbers) {
          out[track.channel] += sampleNumber(track, since);
        }
      }
    }

    _lookAround(out, dt, reduced: reduced, fixed: fixedGaze, target: target);
    if (reduced) {
      _dragX.stop(0);
      _dragY.stop(0);
    } else {
      if (holding(FoldieModifier.petting)) out[Channel.bodyTilt] += _fingerLean * longPressLean;
      if (_dragging) _stretch(out, dt);
      if (_scrolling) _lag(out, dt);
    }

    var foldClose = 1.0;
    final flipStart = _flipStart;
    if (flipStart != null) {
      final at = now - flipStart;
      foldClose = sampleNumber(flipTrack, at);
      if (at >= flipSwapAt) _fold = _def.fold;
      if (at > flipEnd) _flipStart = null;
    }

    for (var i = 0; i < out.length; i++) {
      out[i] = _clamp(out[i], channelMin[i], channelMax[i]);
    }
    return _frame
      ..eyes = eyes
      ..mouth = _def.mouth
      ..foldColor = _fold
      ..foldClose = foldClose
      ..small = _small;
  }

  /// The gaze, and how the face and the body turn with it.
  void _lookAround(
    Float64List out,
    double dt, {
    required bool reduced,
    required (double, double)? fixed,
    required Target? target,
  }) {
    final t = _temperament;
    final aim = fixed != null || reduced ? null : target;
    var gx = out[Channel.gazeX];
    var gy = out[Channel.gazeY];
    final avert = _clamp(out[Channel.gazeAvert], 0, 1);
    if (fixed != null) {
      (gx, gy) = fixed;
    } else if (aim != null) {
      final vx = aim.dx + _size * 0.06;
      final vy = aim.dy + _size * 0.01;
      var d = _hypot(vx, vy);
      if (d == 0) d = 1;
      final m = math.min(1.0, d / (0.8 * _size));
      final turn = 1 - 2 * avert;
      gx = vx / d * m * turn;
      gy = vy / d * m * turn;
    } else {
      gx += (0.85 - gx) * avert;
      gy += (0.55 - gy) * avert;
    }
    _aimX = gx;
    _aimY = gy;
    if (reduced) {
      _gazeX.stop(gx);
      _gazeY.stop(gy);
    } else {
      final k = gazeSpring.k * t.spring;
      final c = gazeSpring.c * math.sqrt(t.spring);
      _gazeX.step(gx, k, c, dt);
      _gazeY.step(gy, k, c, dt);
    }
    _attention += ((aim != null ? 1 : 0) - _attention) * math.min(1, dt * 6);
    if (_attention < 1e-4) _attention = 0;

    final x = _gazeX.x;
    final y = _gazeY.x;
    final lean = t.lean * _attention * (_small ? 0.5 : 1);
    out[Channel.gazeX] = x;
    out[Channel.gazeY] = y;
    out[Channel.faceX] += x * gazeFace.$1 + x * 2 * lean;
    out[Channel.faceY] += y * gazeFace.$2;
    out[Channel.bodyTilt] += x * 4 * lean;
    out[Channel.bodyX] += x * 3 * lean;
  }

  /// The body follows the finger like jelly and stretches the way it goes.
  void _stretch(Float64List out, double dt) {
    final k = jellySpring.k * _temperament.spring;
    final c = jellySpring.c * math.sqrt(_temperament.spring);
    _dragX.step(_drag?.dx ?? 0, k, c, dt);
    _dragY.step(_drag?.dy ?? 0, k, c, dt);
    final stretch = _clamp(_hypot(_dragX.v, _dragY.v) / 400, 0, 0.18);
    final wide = _dragX.v.abs() > _dragY.v.abs();
    out[Channel.bodyScaleX] += wide ? stretch : -stretch * 0.6;
    out[Channel.bodyScaleY] += wide ? -stretch * 0.6 : stretch;
    out[Channel.bodyX] += _dragX.x;
    out[Channel.bodyY] += _dragY.x;
    out[Channel.bodyTilt] += _dragX.x * 0.25;
  }

  /// The body lags behind a page that scrolls.
  void _lag(Float64List out, double dt) {
    _inertia.step(_inertiaTarget, jellySpring.k * _jitter, jellySpring.c * math.sqrt(_jitter), dt);
    out[Channel.bodyScaleY] += _inertia.x * 0.12;
    out[Channel.bodyScaleX] -= _inertia.x * 0.06;
    out[Channel.bodyY] += -_inertiaDirection * _inertia.x * 3;
  }
}

/// A state's still frame, as reduced motion shows it.
Frame stillFrame(FoldieState state, FoldieTemperament temperament, double size) => FoldieEngine(
  state: state,
  temperament: temperament,
  size: size,
  now: 0,
  random: () => 0.5,
).tick(0, 0.016, reduced: true, target: null);
