import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';

import 'engine/drawing.dart';
import 'engine/engine.dart';
import 'engine/look.dart';
import 'engine/names.dart';
import 'engine/random.dart';
import 'generated/keys.g.dart';
import 'generated/motion.g.dart';
import 'loop.dart';
import 'on_screen.dart';
import 'painter.dart';
import 'strings_pt_br.dart';

/// What an avatar looks at.
enum FoldieAttention {
  /// The mouse or a finger, when it is near.
  pointer,

  /// The mouse, only while it is over the avatar or, with [Foldie.hovered], over its row.
  hover,
  none,
}

/// What an avatar does when it is touched.
enum FoldieGestures {
  /// Tap, long press, petting and drag. A touch that starts on the avatar is the avatar's: the
  /// page does not scroll with it, and no button around the avatar takes it.
  full,

  /// Taps only. The page still scrolls, and a button around the avatar still works.
  tap,
  none,
}

/// Plays reactions on the one [Foldie] it is given to.
class FoldieController {
  _FoldieWidgetState? _face;

  /// Plays a reaction. Returns false while it cools down, or when no avatar is there.
  bool react(FoldieReaction reaction, {bool force = false}) =>
      _face?._react(reaction, force: force) ?? false;

  /// Looks for a while at a point in global coordinates: the caret, a button, a mention. Null when
  /// the point is gone.
  void lookAt(ValueGetter<Offset?> point, Duration time) => _face?._lookAt(point, time);

  /// Lag and stretch while the page scrolls: amount 0 to 1, and the sign of the direction.
  void scroll(double amount, double direction) => _face?._scroll(amount, direction);
}

/// An animated avatar. It repaints by itself: its motion rebuilds and lays out nothing.
class Foldie extends StatefulWidget {
  const Foldie({
    super.key,
    required this.look,
    required this.state,
    required this.name,
    required this.size,
    this.modifiers = const {},
    this.controller,
    this.decorative = false,
    this.reducedMotion,
    FoldieAttention? attention,
    this.hovered,
    FoldieGestures? gestures,
    this.strings = ptBR,
    this.outline,
  }) : attention =
           attention ?? (size > smallSize ? FoldieAttention.pointer : FoldieAttention.hover),
       gestures = gestures ?? (size > smallSize ? FoldieGestures.full : FoldieGestures.tap);

  final FoldieLook look;
  final FoldieState state;

  /// The bot's name, read by a screen reader with its state.
  final String name;

  /// Edge of the square, in logical px.
  final double size;

  /// Conditions held while they last: typing, drowsy, asleep, forgotten and the like.
  final Set<FoldieModifier> modifiers;

  final FoldieController? controller;

  /// Hides the avatar from screen readers when the name is already next to it.
  final bool decorative;

  /// Overrides the system's reduced-motion setting.
  final bool? reducedMotion;

  /// Defaults to [FoldieAttention.pointer] above 64 px and [FoldieAttention.hover] up to it.
  final FoldieAttention attention;

  /// Whether the row around the avatar is hovered, when the caller knows. Null: the avatar itself.
  final bool? hovered;

  /// Defaults to [FoldieGestures.full] above 64 px and [FoldieGestures.tap] up to it.
  final FoldieGestures gestures;

  final FoldieStrings strings;

  /// A separation outline around the body in this colour, for faces that overlap.
  final Color? outline;

  @override
  State<Foldie> createState() => _FoldieWidgetState();
}

/// Pointer attention follows a pointer up to this far from the avatar's centre.
const double _attentionRange = 700;

/// A mouse that has not moved for this long is no longer looked at.
const double _mouseHeldMs = 4000;

int _instances = 0;

class _Press {
  _Press(this.pointer, this.start);

  final int pointer;
  final Offset start;
  bool moved = false;
  bool long = false;
  double side = 0;
  double peak = 0;
  bool stroked = false;
  Timer? timer;
}

class _Repaint extends ChangeNotifier {
  /// Asked for and not painted yet. Still so after a frame: something keeps it off the screen.
  bool due = true;

  void ask() {
    due = true;
    notifyListeners();
  }
}

class _FoldieWidgetState extends State<Foldie> implements Animated {
  final _loop = FoldieLoop.instance;
  final _repaint = _Repaint();
  final _picture = GlobalKey();
  late final FoldieEngine _engine;
  late Drawing _drawing;
  bool _reduced = false;
  bool _started = false;

  /// The modifiers held, copied: the caller may change its own set and build again.
  var _held = const <FoldieModifier>{};

  bool _selfHovered = false;
  bool _near = false;
  ValueGetter<Offset?>? _lookedAt;
  double _looksUntil = 0;
  _Press? _press;

  @override
  void initState() {
    super.initState();
    _engine = FoldieEngine(
      state: widget.state,
      temperament: widget.look.temperament,
      size: widget.size,
      now: _loop.now,
      random: seeded(hash(widget.name) + _instances++),
    );
    widget.controller?._face = this;
    _loop.add(this);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final was = _reduced;
    _updateReduced();
    if (!_started) {
      _started = true;
      _redraw();
      _holdModifiers();
      if (widget.hovered ?? false) _arrive();
    } else if (was != _reduced) {
      _holdModifiers();
    }
    _loop.wake(this);
  }

  void _updateReduced() {
    // Where tickers are off nothing may move, and what is on screen still has to be true. Android and
    // the web ask for no animations, iOS for reduced motion.
    _reduced =
        !TickerMode.valuesOf(context).enabled ||
        (widget.reducedMotion ??
            (MediaQuery.maybeDisableAnimationsOf(context) ?? false) ||
                (MediaQuery.maybeReduceMotionOf(context) ?? false));
  }

  @override
  void didUpdateWidget(Foldie old) {
    super.didUpdateWidget(old);
    if (old.controller != widget.controller) {
      if (old.controller?._face == this) old.controller!._face = null;
      widget.controller?._face = this;
    }
    final was = _reduced;
    _updateReduced();
    final sameState = old.state == widget.state;
    if (!sameState) _engine.setState(widget.state, _loop.now, reduced: _reduced);
    if (old.look.temperament != widget.look.temperament) {
      _engine.setTemperament(widget.look.temperament);
    }
    _engine.setSize(widget.size);
    if (old.look != widget.look || mouthless(old.size) != mouthless(widget.size)) _redraw();
    if (!sameState || was != _reduced || !setEquals(_held, widget.modifiers)) {
      _holdModifiers();
    }
    if ((widget.hovered ?? false) && !(old.hovered ?? false)) _arrive();
    _loop.wake(this);
  }

  /// A new drawing, painted with this very frame.
  void _redraw() {
    _drawing = Drawing(widget.look, small: mouthless(widget.size))
      ..draw(_engine.tick(_loop.now, 0.016, reduced: _reduced, target: null));
  }

  /// Lets go of what is no longer held and holds the rest, also what the state had ended.
  void _holdModifiers() {
    final now = _loop.now;
    for (final m in _held) {
      if (!widget.modifiers.contains(m)) _engine.hold(m, false, now, reduced: _reduced);
    }
    // The later one wins, so the order is the names', whatever the set's.
    _held = widget.modifiers.toSet();
    final next = _held.toList()..sort((a, b) => a.name.compareTo(b.name));
    for (final m in next) {
      _engine.hold(m, true, now, reduced: _reduced);
    }
  }

  void _arrive() {
    if (!_reduced) _engine.react(FoldieReaction.arrive, _loop.now, reduced: false);
  }

  @override
  void dispose() {
    _press?.timer?.cancel();
    if (widget.controller?._face == this) widget.controller!._face = null;
    _loop.remove(this);
    _repaint.dispose();
    super.dispose();
  }

  bool _react(FoldieReaction reaction, {required bool force}) {
    final played = _engine.react(reaction, _loop.now, reduced: _reduced, force: force);
    _loop.wake(this);
    return played;
  }

  void _lookAt(ValueGetter<Offset?> point, Duration time) {
    _lookedAt = point;
    _looksUntil = _loop.now + time.inMilliseconds;
    _loop.wake(this);
  }

  void _scroll(double amount, double direction) {
    _engine.setScroll(amount, direction);
    _loop.wake(this);
  }

  // What the loop asks.

  RenderBox get _box => _picture.currentContext!.findRenderObject()! as RenderBox;

  @override
  bool get onScreen => !_repaint.due && isOnScreen(_box);

  @override
  Offset get center {
    final box = _box;
    return box.localToGlobal(box.size.center(Offset.zero));
  }

  bool get _hovered => (widget.hovered ?? false) || _selfHovered;

  @override
  double get pointerReach => switch (widget.attention) {
    _ when _reduced => 0,
    FoldieAttention.pointer => _attentionRange,
    FoldieAttention.hover => _hovered ? double.infinity : 0,
    FoldieAttention.none => 0,
  };

  /// Where the avatar's eyes go, from its middle.
  Target? _aim(double now) {
    if (_reduced) return null;
    Offset? point;
    if (_lookedAt != null && now < _looksUntil) {
      point = _lookedAt!();
    } else {
      _lookedAt = null;
      switch (widget.attention) {
        case FoldieAttention.none:
          break;
        case FoldieAttention.hover:
          if (_hovered) point = _loop.finger ?? _loop.mouse;
        case FoldieAttention.pointer:
          final fresh = now - _loop.mouseAt < _mouseHeldMs;
          final at = _loop.finger ?? (fresh ? _loop.mouse : null);
          final distance = at == null ? double.infinity : (at - center).distance;
          final near = distance < widget.size * 0.9;
          if (near && !_near) _engine.react(FoldieReaction.arrive, now, reduced: false);
          _near = near;
          if (distance < _attentionRange) point = at;
      }
    }
    if (point == null) return null;
    final to = point - center;
    return (dx: to.dx, dy: to.dy);
  }

  @override
  double step(double now, double dt) {
    final target = _aim(now);
    _drawing.draw(_engine.tick(now, dt, reduced: _reduced, target: target));
    _repaint.ask();
    return _engine.quietUntil(now, reduced: _reduced, target: target);
  }

  // Touch.

  void _onDown(PointerDownEvent event) {
    if (_press != null || event.buttons != kPrimaryButton) return;
    if (widget.gestures == FoldieGestures.tap) {
      final now = _loop.now;
      _engine
        ..react(FoldieReaction.arrive, now, reduced: _reduced)
        ..tap(now, reduced: _reduced);
      _loop.wake(this);
      return;
    }
    final press = _press = _Press(event.pointer, event.position);
    press.timer = Timer(Duration(milliseconds: longPressMs.round()), () {
      if (press.moved) return;
      press.long = true;
      _engine.hold(FoldieModifier.petting, true, _loop.now, reduced: _reduced);
      _loop.wake(this);
    });
  }

  /// A drag past the body pulls less and less, up to 34 units.
  double _elastic(double px) {
    final units = px.abs() / widget.size * 100;
    return px.sign * 34 * (1 - math.exp(-units / 34));
  }

  void _onMove(PointerMoveEvent event) {
    final press = _press;
    if (press == null || press.pointer != event.pointer) return;
    final by = event.position - press.start;
    if (press.long) {
      _engine.setFingerLean(by.dx / 60);
      final distance = reactions[FoldieReaction.stroke.index].distance!;
      if (press.side == 0 && by.dx.abs() >= distance) press.side = by.dx.sign;
      final travel = by.dx * press.side;
      press.peak = math.max(press.peak, travel);
      if (!press.stroked && press.side != 0 && press.peak - travel >= distance) {
        press.stroked = true;
        _engine.react(FoldieReaction.stroke, _loop.now, reduced: _reduced);
      }
      _loop.wake(this);
      return;
    }
    if (!press.moved && by.distance > dragThresholdPx) {
      press.moved = true;
      _engine.hold(FoldieModifier.dragged, true, _loop.now, reduced: _reduced);
    }
    if (press.moved) {
      _engine.setDrag((dx: _elastic(by.dx), dy: _elastic(by.dy)));
      _loop.wake(this);
    }
  }

  void _onEnd(PointerEvent event) {
    final press = _press;
    if (press == null || press.pointer != event.pointer) return;
    _press = null;
    press.timer?.cancel();
    final now = _loop.now;
    if (press.long) {
      _engine
        ..hold(FoldieModifier.petting, false, now, reduced: _reduced)
        ..setFingerLean(0)
        ..react(FoldieReaction.shakeOff, now, reduced: _reduced);
    } else if (press.moved) {
      _engine
        ..setDrag(null)
        ..hold(FoldieModifier.dragged, false, now, reduced: _reduced)
        ..react(FoldieReaction.released, now, reduced: _reduced);
    } else if (event is PointerUpEvent) {
      _engine.tap(now, reduced: _reduced);
    }
    _loop.wake(this);
  }

  void _onHover(bool over) {
    _selfHovered = over;
    if (over && widget.hovered == null) _arrive();
    _loop.wake(this);
  }

  @override
  Widget build(BuildContext context) {
    Widget face = RepaintBoundary(
      key: _picture,
      child: CustomPaint(
        size: Size.square(widget.size),
        painter: _FoldiePainter(_drawing, widget.outline, _repaint),
      ),
    );
    if (widget.gestures != FoldieGestures.none) {
      face = Listener(
        behavior: HitTestBehavior.opaque,
        onPointerDown: _onDown,
        onPointerMove: _onMove,
        onPointerUp: _onEnd,
        onPointerCancel: _onEnd,
        child: face,
      );
    }
    if (widget.gestures == FoldieGestures.full) {
      face = RawGestureDetector(
        gestures: {
          EagerGestureRecognizer: GestureRecognizerFactoryWithHandlers<EagerGestureRecognizer>(
            () => EagerGestureRecognizer(
              supportedDevices: const {PointerDeviceKind.touch, PointerDeviceKind.stylus},
            ),
            (_) {},
          ),
        },
        excludeFromSemantics: true,
        child: face,
      );
    }
    if (widget.attention == FoldieAttention.hover) {
      face = MouseRegion(
        onEnter: (_) => _onHover(true),
        onExit: (_) => _onHover(false),
        child: face,
      );
    }
    return labelled(
      face,
      name: widget.name,
      state: widget.state,
      decorative: widget.decorative,
      strings: widget.strings,
    );
  }
}

/// A face as a screen reader finds it: an image named "name, state", or nothing at all. It keeps its
/// size in the middle of a parent that gives it more room, as a list does.
Widget labelled(
  Widget face, {
  required String name,
  required FoldieState state,
  required bool decorative,
  required FoldieStrings strings,
}) {
  return Center(
    widthFactor: 1,
    heightFactor: 1,
    child: decorative
        ? ExcludeSemantics(child: face)
        : Semantics(
            container: true,
            image: true,
            label: strings.label(
              boundedName(name, strings.unnamed),
              strings.states[state.index].name,
            ),
            child: face,
          ),
  );
}

class _FoldiePainter extends CustomPainter {
  _FoldiePainter(this.drawing, this.separation, this.repaint) : super(repaint: repaint);

  final Drawing drawing;
  final Color? separation;
  final _Repaint repaint;

  @override
  void paint(Canvas canvas, Size size) {
    repaint.due = false;
    paintFoldie(canvas, size.width, drawing, separation: separation);
  }

  @override
  bool shouldRepaint(_FoldiePainter old) =>
      !identical(drawing, old.drawing) || separation != old.separation;
}
