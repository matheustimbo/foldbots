import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/physics.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import '../ui/press.dart';
import 'page_turn.dart';

/// On iOS a page goes back under the finger, as the system's own pages do: it follows the finger, with what is below it
/// in sight, and let go it goes on or comes back.
///
/// Only what is painted moves: nothing is built or laid out at each step.
final class SwipeBack {
  SwipeBack(
    TickerProvider vsync, {
    required this.mayBegin,
    required this.onBegin,
    required this.onBack,
    required this.onStays,
  }) : _at = AnimationController(vsync: vsync);

  /// Only there. Android has a back of its own, and so does a browser, on an iPhone too. For the web the compiler knows
  /// it, and leaves all of this out.
  static bool get isHere => !kIsWeb && defaultTargetPlatform == TargetPlatform.iOS;

  /// Whether the page has a way back by a drag now.
  final bool Function() mayBegin;

  /// The page is about to move: what is below it has to be there. False: it cannot any more.
  final bool Function() onBegin;

  /// The page is out of sight. False: it does not go, as when its arrow asks something first.
  final bool Function() onBack;

  /// The page is in its place again.
  final VoidCallback onStays;

  /// How much of the width the page is away from its place.
  final AnimationController _at;

  /// From the first step of a finger until the page is in its place, or gone.
  final _moves = ValueNotifier(false);
  final _around = GlobalKey();
  bool _isHeld = false;

  /// Where the page goes when nobody holds it, and where it was as a finger took it.
  double _to = 0;
  double _from = 0;
  bool _reduced = false;

  /// What was being written in when the page went. The keyboard goes with it, and comes back if the page does.
  FocusNode? _writing;

  void dispose() {
    _at.dispose();
    _moves.dispose();
  }

  /// The app is elsewhere: what was dragged is not there any more.
  void reset() {
    _isHeld = false;
    _writing = null;
    _to = 0;
    _at.value = 0;
    _moves.value = false;
  }

  RenderBox get _box => _around.currentContext!.findRenderObject()! as RenderBox;

  void _start(DragStartDetails _) {
    if (_moves.value) {
      _at.stop();
    } else {
      if (!onBegin()) return;
      _moves.value = true;
    }
    _isHeld = true;
    _from = _at.value;
  }

  void _update(DragUpdateDetails drag) {
    if (_isHeld) _at.value += drag.primaryDelta! / _box.size.width;
  }

  /// From this much of the width on, the page goes as it is let go.
  static const _enough = 0.28;

  /// From this speed on, in widths a second, it is a flick, and only its direction counts.
  static const _flick = 1.0;

  void _end(DragEndDetails drag) {
    if (!_isHeld) return;
    _isHeld = false;
    final width = _box.size.width;
    final speed = drag.primaryVelocity! / width;
    final goes = speed.abs() >= _flick
        ? speed > 0
        // One that only touched it changes nothing.
        : (_at.value - _from).abs() * width < kTouchSlop
        ? _to == 1
        : _at.value > _enough;
    if (goes && isWriting()) _writing = FocusManager.instance.primaryFocus?..unfocus();
    _settle(goes ? 1 : 0, speed);
  }

  void _settle(double to, double speed) {
    _to = to;
    if (_reduced) return _there(to);
    // When a finger takes the page again, or the app goes elsewhere, this never ends.
    unawaited(_at.animateWith(_Settles(_at.value, to, speed)).then((_) => _there(to)));
  }

  void _there(double to) {
    _at.value = to;
    if (to == 1) {
      if (!onBack()) _settle(0, 0);
      return;
    }
    _moves.value = false;
    _writing?.requestFocus();
    _writing = null;
    onStays();
  }

  /// Around the page and what is below it. While the page moves, a finger only moves it. [reduced]: the owner asked for
  /// less motion.
  Widget around({required bool reduced, required Widget child}) {
    _reduced = reduced;
    return RawGestureDetector(
      key: _around,
      excludeFromSemantics: true,
      behavior: HitTestBehavior.opaque,
      gestures: {
        _DragToSide: GestureRecognizerFactoryWithHandlers<_DragToSide>(
          () => _DragToSide(this),
          (drag) => drag
            ..dragStartBehavior = DragStartBehavior.down
            ..onStart = _start
            ..onUpdate = _update
            ..onEnd = _end,
        ),
      },
      child: ValueListenableBuilder(
        valueListenable: _moves,
        child: child,
        builder: (_, moves, child) => IgnorePointer(ignoring: moves, child: child),
      ),
    );
  }

  /// The page; or, with [isBelow], what it covers, which comes to its place as the page leaves: from less far, and out of
  /// a shade. One that was below and is the page now is still the same widget.
  Widget layer({required bool isBelow, required Widget child}) => Flow(
    clipBehavior: Clip.none,
    delegate: _Moves(this, isBelow: isBelow, by: _reduced ? 0 : besideBy),
    children: [
      ClipRRect(
        clipper: _Round(this, isBelow: isBelow),
        child: child,
      ),
      if (isBelow) Builder(builder: (context) => ColoredBox(color: context.fold.color.listBackground)),
    ],
  );
}

/// A drag to the side that leads back. What scrolls to the side is inside, and hears of the finger first.
class _DragToSide extends HorizontalDragGestureRecognizer {
  _DragToSide(this.swipe) : super(supportedDevices: const {PointerDeviceKind.touch, PointerDeviceKind.stylus});
  final SwipeBack swipe;
  bool get _moves => swipe._moves.value;

  @override
  bool isPointerAllowed(PointerEvent event) =>
      super.isPointerAllowed(event) && (_moves || _isAtEdge(event) && swipe.mayBegin() && !_isOfText(event));

  /// From the left edge of the page: further in, a finger is on what the page has.
  bool _isAtEdge(PointerEvent event) => swipe._box.globalToLocal(event.position).dx <= _edge;
  static const _edge = 62.0;

  /// On a field, which moves its cursor; or on what is over the app, such as the ends of a selection.
  bool _isOfText(PointerEvent event) {
    final under = HitTestResult();
    WidgetsBinding.instance.hitTestInView(under, event.position, event.viewId);
    if (under.path.any((entry) => entry.target is RenderEditable)) return true;
    final around = swipe._box;
    RenderObject? first = under.path.map((entry) => entry.target).whereType<RenderObject>().first;
    while (first != null && first != around) {
      first = first.parent;
    }
    return first == null;
  }

  /// A page that moves already is held from the touch on. One that stands waits for the finger to say where it goes.
  @override
  void addAllowedPointer(PointerDownEvent event) {
    onlyAcceptDragOnThreshold = !_moves;
    super.addAllowedPointer(event);
  }

  @override
  bool hasSufficientGlobalDistanceToAccept(PointerDeviceKind pointerDeviceKind, double? deviceTouchSlop) =>
      (_moves || globalDistanceMoved > 0) &&
      super.hasSufficientGlobalDistanceToAccept(pointerDeviceKind, deviceTouchSlop);
}

/// From the finger's speed to rest. It ends as it comes to its place, however fast.
class _Settles extends SpringSimulation {
  _Settles(double from, this.to, double speed)
    : super(_spring, from, to, speed, tolerance: const Tolerance(distance: 0.002, velocity: 0.05));
  final double to;
  static final _spring = SpringDescription.withDurationAndBounce(duration: const Duration(milliseconds: 350));

  @override
  bool isDone(double time) => super.isDone(time) || (to == 1 ? x(time) >= 1 : x(time) <= 0);
}

class _Moves extends FlowDelegate {
  _Moves(this.swipe, {required this.isBelow, required this.by})
    : super(repaint: Listenable.merge([swipe._at, swipe._moves]));
  final SwipeBack swipe;
  final bool isBelow;

  /// How much of the width what is below comes from.
  final double by;

  @override
  void paintChildren(FlowPaintingContext context) {
    final at = swipe._at.value;
    final left = isBelow && swipe._moves.value ? 1 - at : 0.0;
    final x = isBelow ? -by * left : at;
    context.paintChild(0, transform: Matrix4.translationValues(x * context.size.width, 0, 0));
    if (left > 0) context.paintChild(1, opacity: (by == 0 ? 0.0 : besideVeil) * left);
  }

  @override
  bool shouldRepaint(_Moves old) => old.swipe != swipe || old.isBelow != isBelow || old.by != by;
}

/// The corners of the edge that a finger pulls in.
class _Round extends CustomClipper<RRect> {
  _Round(this.swipe, {required this.isBelow}) : super(reclip: isBelow ? null : swipe._at);
  final SwipeBack swipe;
  final bool isBelow;

  @override
  RRect getClip(Size size) {
    final round = Radius.circular(isBelow || swipe._reduced ? 0 : min(26, swipe._at.value * size.width / 2));
    return RRect.fromRectAndCorners(Offset.zero & size, topLeft: round, bottomLeft: round);
  }

  @override
  bool shouldReclip(_Round old) => old.swipe != swipe || old.isBelow != isBelow;
}

/// Where each page was scrolled to, for when the owner comes back to it from one that it led to.
final class PagePlaces {
  final _places = <Object, _Place>{};

  /// [child], the page of [route], in the place it had.
  Widget at(Object route, Widget child) => PageStorage(bucket: _places[route] ??= _Place(), child: child);

  /// Forgets the place of every page but [those].
  void keepOnly(Set<Object> those) => _places.removeWhere((route, _) => !those.contains(route));
}

/// The place of the one thing that scrolls the whole page. A conversation, which goes up from its end, opens there.
class _Place extends PageStorageBucket {
  Object? _at;

  static bool _isPage(BuildContext context) {
    final widget = context.widget;
    return widget is Scrollable &&
        widget.axisDirection == AxisDirection.down &&
        context.findAncestorWidgetOfExactType<Scrollable>() == null &&
        context.findAncestorWidgetOfExactType<EditableText>() == null;
  }

  @override
  void writeState(BuildContext context, dynamic data, {Object? identifier}) {
    if (_isPage(context)) _at = data as Object?;
  }

  @override
  dynamic readState(BuildContext context, {Object? identifier}) => _isPage(context) ? _at : null;
}
