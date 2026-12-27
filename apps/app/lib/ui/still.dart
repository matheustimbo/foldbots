import 'dart:async';

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import '../words/words.dart';
import 'press.dart';
import 'toast.dart';

/// How long something was on screen before a press on it counts, when it cannot be taken back.
const answerGuard = Duration(milliseconds: 1000);

/// A button that takes the place of Done must not receive the rest of a double tap.
final class ReturnGuard {
  Timer? _wait;
  Duration? _shown;
  bool _blocked = false;
  bool _gone = false;

  void start() {
    _blocked = true;
    SchedulerBinding.instance.addPostFrameCallback((_) {
      if (_gone) return;
      _shown = SchedulerBinding.instance.currentSystemFrameTimeStamp;
      _wait = Timer(answerGuard, () => _blocked = false);
    });
  }

  bool _early = false;
  void began(Duration stamp) {
    final shown = _shown;
    _early = _blocked || shown != null && _stampTooSoon(shown, answerGuard, stamp);
  }

  bool get allows => !_blocked && !_early;

  void dispose() {
    _gone = true;
    _wait?.cancel();
  }
}

bool _stampTooSoon(Duration since, Duration least, Duration stamp) {
  if (stamp == Duration.zero) return false;
  final short = since + least - stamp;
  // Longer than any question stays: this platform's presses are on a clock of their own.
  return short > Duration.zero && short < const Duration(seconds: 10);
}

/// Where [context]'s box is on the screen, or null when it is on none.
Rect? placeOf(BuildContext? context) {
  final box = context?.findRenderObject();
  if (box is! RenderBox || !box.attached || !box.hasSize) return null;
  return MatrixUtils.transformRect(box.getTransformTo(null), Offset.zero & box.size);
}

/// A position is a fraction of a pixel: less than one is no move.
bool samePlace(Rect? a, Rect? b) =>
    a != null &&
    b != null &&
    (a.left - b.left).abs() < 1 &&
    (a.top - b.top).abs() < 1 &&
    (a.right - b.right).abs() < 1 &&
    (a.bottom - b.bottom).abs() < 1;

/// Since when a control is on screen as it is now: in the same place, and about the same thing.
///
/// A press counts when it *began* [least] or more after that. A finger that went down before and comes up later does
/// not, nor does a press that a busy app hears of late: a press and a frame carry times of one clock, and those are
/// what is compared. [key] goes on the control, and [began] and [saw] are told of its press.
final class Stillness extends ChangeNotifier {
  Stillness({this.least = answerGuard, this.onMoved});

  final Duration least;

  /// The control moved, for what is then not asked about any more. It is told after the frame that moved it, or at the
  /// press that finds it.
  final VoidCallback? onMoved;
  final key = GlobalKey();

  String? _about;
  Rect? _place;

  /// The time of the frame that had it on screen, on the clock of the engine.
  Duration? _since;
  Timer? _wait;
  bool _ready = false;
  bool _beganWell = false;

  /// Each time that starts again, so that a frame that was waited for before says nothing.
  int _turn = 0;
  bool _looking = false;
  bool _gone = false;

  /// It has no place yet, or had its first one in the last frame. What came with it may still scroll it into view: the
  /// time starts again, and nothing is withdrawn.
  bool _arriving = false;

  /// Whether a press that begins now counts.
  bool get ready => _ready;

  /// All of what the act is about, or null while there is none. The same as before changes nothing.
  void watch(String? about) {
    // Seen from the next frame on: what it is about now may have another size.
    if (about != _about) _from(about, null);
  }

  /// It is about [about] from now on, and the time starts again. [here]: the control has room for all it will say, so
  /// where it is now is where it has to stay.
  void watchAnew(String about, {required bool here}) => _from(about, here ? placeOf(key.currentContext) : null);

  void _from(String? about, Rect? place) {
    _about = about;
    _place = place;
    _arriving = place == null;
    _restart(drawn: false);
    if (about != null && !_looking) {
      _looking = true;
      WidgetsBinding.instance.addPostFrameCallback(_afterFrame);
    }
  }

  /// [drawn]: the last frame has it as it is now. Else the next one will.
  void _restart({required bool drawn}) {
    final turn = ++_turn;
    _since = null;
    _wait?.cancel();
    _ready = false;
    _beganWell = false;
    if (_about == null) return;
    // When the frame after the one that has it begins, that one is on screen.
    void next() {
      if (turn != _turn) return;
      SchedulerBinding.instance.scheduleFrameCallback((_) {
        if (turn != _turn) return;
        _since = SchedulerBinding.instance.currentSystemFrameTimeStamp;
        _wait = Timer(least, () {
          _ready = true;
          notifyListeners();
        });
      });
    }

    if (drawn) return next();
    WidgetsBinding.instance.addPostFrameCallback((_) => next());
    SchedulerBinding.instance.ensureVisualUpdate();
  }

  /// Nothing moves without a frame, so each is looked at. It asks for none.
  void _afterFrame(Duration _) {
    if (_gone || _about == null) {
      _looking = false;
      return;
    }
    _look();
    WidgetsBinding.instance.addPostFrameCallback(_afterFrame);
  }

  void _look() {
    final now = placeOf(key.currentContext);
    final arriving = _arriving;
    if (_place != null) _arriving = false;
    if (samePlace(now, _place)) return;
    final moved = _place != null;
    _place = now;
    if (!moved) return;
    _restart(drawn: true);
    if (!arriving) onMoved?.call();
  }

  /// A press went down on it at [stamp]. Zero, from a screen reader, is now.
  void began(Duration stamp) => _beganWell = _ready && !_tooSoon(stamp);

  bool _tooSoon(Duration stamp) {
    final since = _since;
    return since == null || _stampTooSoon(since, least, stamp);
  }

  /// Whether the press that is made now is one on what the owner saw.
  bool saw() {
    if (_about != null) _look();
    final well = _beganWell;
    _beganWell = false;
    return well;
  }

  @override
  void dispose() {
    _gone = true;
    _turn++;
    _wait?.cancel();
    super.dispose();
  }
}

/// A press that did nothing is not left without a word: the control is faint until one counts, and the page says why.
final class Refusal extends ValueNotifier<bool> {
  Refusal(this._still) : super(false) {
    _still.addListener(_clear);
  }

  /// Less, and nobody would see it.
  static const _faint = Duration(milliseconds: 400);
  static const _tells = Duration(milliseconds: 2500);
  final Stillness _still;
  Timer? _least;

  void say(BuildContext context) {
    value = true;
    _least?.cancel();
    _least = Timer(_faint, _clear);
    Toaster.of(context).say(t.early, stays: _tells);
  }

  void _clear() {
    if (_still.ready && !(_least?.isActive ?? false)) value = false;
  }

  @override
  void dispose() {
    _least?.cancel();
    _still.removeListener(_clear);
    super.dispose();
  }
}

/// How faint a control is while a press on it does nothing yet.
const faintOpacity = 0.6;

/// For one press that cannot be taken back and asks nothing first: it does nothing to what the owner did not see under
/// the finger. [about] is all of what the act is about; whatever changes it, or moves the button, starts the time again.
class StillPress extends StatefulWidget {
  const StillPress({
    required this.about,
    required this.onPress,
    required this.child,
    this.label,
    this.color,
    this.hoverColor,
    this.radius = BorderRadius.zero,
    this.focusNode,
    this.least = answerGuard,
    super.key,
  });

  final String about;

  /// As of [Stillness].
  final Duration least;
  final VoidCallback onPress;
  final Widget child;
  final String? label;
  final Color? color;
  final Color? hoverColor;
  final BorderRadius radius;
  final FocusNode? focusNode;

  @override
  State<StillPress> createState() => _StillPressState();
}

class _StillPressState extends State<StillPress> {
  late final _still = Stillness(least: widget.least);
  late final _refusal = Refusal(_still);

  @override
  void initState() {
    super.initState();
    _still.watch(widget.about);
  }

  @override
  void didUpdateWidget(StillPress old) {
    super.didUpdateWidget(old);
    _still.watch(widget.about);
  }

  @override
  void dispose() {
    _refusal.dispose();
    _still.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: _refusal,
    builder: (context, faint, child) => Opacity(opacity: faint ? faintOpacity : 1, child: child),
    child: Press(
      key: _still.key,
      label: widget.label,
      color: widget.color,
      hoverColor: widget.hoverColor,
      radius: widget.radius,
      focusNode: widget.focusNode,
      onBegan: _still.began,
      onPress: () => _still.saw() ? widget.onPress() : _refusal.say(context),
      child: widget.child,
    ),
  );
}
