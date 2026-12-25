import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../theme/theme.dart';
import '../../ui/icon.dart';
import '../../ui/moved.dart';

/// What moves in a conversation: its parts as it opens, a message that leaves the field and the lines over it, the field
/// as it gets a line, and a request that folds into its answer. What the owner did is done before any of it, which is only
/// painted: nothing is built or laid out for it, and a motion that is stopped leaves the page as it is.
final class TalkMotion extends ChangeNotifier {
  TalkMotion(this._page) {
    for (final way in _ways) {
      way.addListener(notifyListeners);
    }
  }

  final TickerProviderStateMixin _page;
  late final AnimationController _enter = AnimationController(vsync: _page, duration: _entry);
  late final AnimationController _send = AnimationController(vsync: _page, duration: Motion.send);
  late final AnimationController _grow = AnimationController(vsync: _page, duration: Motion.grow);
  late final AnimationController _fold = AnimationController(vsync: _page, duration: Motion.receipt);
  late final _ways = [_enter, _send, _grow, _fold];

  /// Until the last part is there.
  static final _entry = Motion.rise + const Duration(milliseconds: 100);

  static TalkMotion? maybeOf(BuildContext context) => context.getInheritedWidgetOfExactType<TalkMotionScope>()?.motion;

  bool get _isReduced => !_page.mounted || Motion.isReduced(_page.context);
  bool get isOn => _ways.any((way) => way.isAnimating);

  // What each part listens to: a field that grows paints no line again.
  Listenable get opens => _enter;
  Listenable get goes => _send;
  late final Listenable ofLines = Listenable.merge([_enter, _send]);
  late final Listenable ofBalloons = Listenable.merge([_send, _fold]);
  late final Listenable ofFields = Listenable.merge([_enter, _grow]);

  @override
  void dispose() {
    for (final way in _ways) {
      way.dispose();
    }
    _receipt?._picture?.dispose();
    super.dispose();
  }

  /// Everything is where it stands.
  void stop() {
    _sent = null;
    _growsFrom = null;
    _dropReceipt();
    for (final way in _ways) {
      way.value = 1;
    }
  }

  void _run(AnimationController way, VoidCallback then) =>
      unawaited(way.forward(from: 0).orCancel.then((_) => then(), onError: (_) {}));

  /// How far something is that takes [time] after a wait of [after], while [way] runs. One, when it does not.
  static double _in(AnimationController way, Duration time, {int after = 0}) =>
      !way.isAnimating ? 1 : ((way.value * way.duration!.inMilliseconds - after) / time.inMilliseconds).clamp(0, 1);

  // The page opens.

  void enter() {
    if (!_isReduced) _run(_enter, () {});
  }

  double _rises(int after) => Motion.reveal.transform(_in(_enter, Motion.rise, after: after));

  Drawn? ofTag(RenderBox place) => _part(5, 80);
  Drawn? ofField(RenderBox place) => _field(place) ?? _part(10, 70);
  Drawn? _part(double by, int after) {
    final there = _rises(after);
    return there >= 1 ? null : (at: Matrix4.translationValues(0, by * (1 - there), 0), alpha: there);
  }

  /// A request comes after the lines.
  Away ofAsk(RenderBox place) {
    final there = _rises(100);
    return there >= 1 ? inPlace : (by: Offset(0, 9 * (1 - there)), scale: 1, turn: 0, veil: 1 - there);
  }

  /// All of the log: it comes in, and the lines over a new message go up to where they are now.
  Away ofLog(RenderBox place) {
    final there = _rises(30);
    if (there < 1) {
      final by = place.size.width > 600 ? 8.0 : 12.0;
      return (by: Offset(0, by * (1 - there)), scale: 1, turn: 0, veil: 1 - there);
    }
    final up = _linesUp;
    return up == 0 ? inPlace : (by: Offset(0, up), scale: 1, turn: 0, veil: 0);
  }

  // A message goes.

  /// On what stands under the last message that came: its top is the foot of the lines.
  final foot = GlobalKey(debugLabel: 'the foot of the lines');
  _Sent? _sent;

  static double? _topOf(GlobalKey key) => switch (key.currentContext?.findRenderObject()) {
    final RenderBox box when box.attached && box.hasSize => box.localToGlobal(Offset.zero).dy,
    _ => null,
  };

  /// The owner sends something by [send], which says what is on its way: null when nothing of it is seen here.
  void sends(Object? Function() send) {
    final before = _topOf(foot);
    final id = send();
    if (_isReduced) return;
    _sent = _Sent(id, before);
    _run(_send, () => _sent = null);
  }

  /// Whether [id] is the message on its way, or the same one as the service took it.
  bool Function(Object id, Object sent) isSame = (id, sent) => id == sent;

  double get _linesUp {
    final sent = _sent;
    if (sent == null || sent.id == null || !_send.isAnimating) return 0;
    // Measured as it is first painted, when the new page is laid out.
    final by = sent.up ??= switch ((sent.before, _topOf(foot))) {
      (final before?, final now?) when before - now > 0 && before - now < 180 => before - now,
      _ => 0,
    };
    return by * (1 - Motion.reveal.transform(_in(_send, Motion.makeRoom)));
  }

  /// Of a balloon of the owner's: [id] is that of its message, or of the request that it answers.
  Drawn? Function(RenderBox place) ofBalloon(Object id) => (place) {
    if (_receipt case final receipt? when receipt.id == id) {
      receipt._to = place.localToGlobal(Offset.zero) & place.size;
      final there = Motion.reveal.transform(_in(_fold, const Duration(milliseconds: 139), after: 221));
      return (at: Matrix4.translationValues(0, 12 * (1 - there), 0), alpha: there);
    }
    final sent = _sent;
    if (sent == null || !_send.isAnimating || sent.id == null || !isSame(id, sent.id!)) return null;
    final from = sent.from ??= switch (field.currentContext?.findRenderObject()) {
      final RenderBox box when box.attached && box.hasSize =>
        (box.localToGlobal(Offset.zero).dy +
                box.size.height -
                place.localToGlobal(Offset.zero).dy -
                place.size.height -
                5)
            .clamp(8.0, 130.0),
      _ => 8.0,
    };
    final at = Motion.sendCurve.transform(_send.value);
    final (w, h) = (place.size.width, place.size.height);
    return (
      at:
          Matrix4.translationValues(
              along(at, [(0, -9), (0.74, 0), (1, 0)]) + w,
              along(at, [(0, from), (0.74, -2), (1, 0)]) + h - _linesUp,
              0,
            )
            ..scaleByDouble(
              along(at, const [(0, 0.83), (0.74, 1.01), (1, 1)]),
              along(at, const [(0, 0.62), (0.74, 1.01), (1, 1)]),
              1,
              1,
            )
            ..translateByDouble(-w, -h, 0, 1),
      alpha: along(at, const [(0, 0.15), (0.74, 1), (1, 1)]),
    );
  };

  /// Of the arrow that sent it.
  Drawn? ofArrow(RenderBox place) {
    final at = _in(_send, Motion.arrow);
    if (at >= 1) return null;
    final y = along(at, const [(0, 0), (0.42, -5), (0.43, 5), (1, 0)]);
    return (at: Matrix4.translationValues(0, y, 0), alpha: along(at, const [(0, 1), (0.42, 0), (0.43, 0), (1, 1)]));
  }

  // The field grows.

  /// On the ground of the field.
  final field = GlobalKey(debugLabel: 'the ground of the field');
  double? _growsFrom;

  double? get _fieldHeight => switch (field.currentContext?.findRenderObject()) {
    final RenderBox box when box.hasSize => box.size.height,
    _ => null,
  };

  /// What is in the field changes, and with it maybe its height.
  void types() {
    final before = _fieldHeight;
    if (before == null || _isReduced) return;
    _growsFrom = before;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_page.mounted || _growsFrom != before) return;
      final now = _fieldHeight;
      if (now == null || (now - before).abs() < 1) {
        if (!_grow.isAnimating) _growsFrom = null;
        return;
      }
      _run(_grow, () => _growsFrom = null);
    });
  }

  Drawn? _field(RenderBox place) {
    final (from, now) = (_growsFrom, place.size.height);
    if (from == null || (from - now).abs() < 1) return null;
    final at = Motion.reveal.transform(_grow.isAnimating ? _grow.value : 0);
    final scale = along(at, [(0, (from / now).clamp(0.7, 1.4)), (0.75, from < now ? 1.02 : 0.99), (1, 1)]);
    return (
      at: Matrix4.translationValues(0, now, 0)
        ..scaleByDouble(1, scale, 1, 1)
        ..translateByDouble(0, -now, 0, 1),
      alpha: 1,
    );
  }

  // A request folds into its answer.

  /// The picture that folds, or null when none does.
  Receipt? get receipt => _receipt;
  Receipt? _receipt;

  /// The owner answers the request [id] by [answer], which says whether the answer is on its way. [letter] is what they
  /// saw.
  bool folds(BotRequestId id, GlobalKey letter, bool Function() answer) {
    final box = letter.currentContext?.findRenderObject();
    Receipt? receipt;
    if (!_isReduced && box is RenderRepaintBoundary && box.attached && box.hasSize) {
      receipt = Receipt._(id, box.localToGlobal(Offset.zero) & box.size, _pictureOf(box));
    }
    final isOnItsWay = answer();
    if (receipt == null) return isOnItsWay;
    if (!isOnItsWay) {
      receipt._picture?.dispose();
      return false;
    }
    _dropReceipt();
    _receipt = receipt;
    _run(_fold, _dropReceipt);
    notifyListeners();
    return true;
  }

  /// Null when it cannot be had: then the sheet folds with no words on it.
  static ui.Image? _pictureOf(RenderRepaintBoundary box) {
    try {
      return box.toImageSync(pixelRatio: 1.5);
    } on Object {
      return null;
    }
  }

  /// The answer to [id] did not go: its letter is back.
  void unfolds(BotRequestId id) {
    if (_receipt?.id == id) _dropReceipt();
  }

  void _dropReceipt() {
    final receipt = _receipt;
    if (receipt == null) return;
    _receipt = null;
    _fold.value = 1;
    receipt._picture?.dispose();
    if (_page.mounted) notifyListeners();
  }

  double get _folded => _fold.value * Motion.receipt.inMilliseconds;

  /// For the tests: where [box] is painted on the screen.
  @visibleForTesting
  Matrix4 drawnAt(RenderBox box) {
    var to = Matrix4.identity();
    for (RenderObject at = box; at.parent != null; at = at.parent!) {
      final up = at.parent!;
      final step = Matrix4.identity();
      if (up is! RenderView) up.applyPaintTransform(at, step);
      to = (switch (up) {
        RenderDrawing() => step..multiply(up.drawn?.at ?? Matrix4.identity()),
        RenderMoved() => step..multiply(up.movedBy),
        _ => step,
      })..multiply(to);
    }
    return to;
  }
}

final class _Sent {
  _Sent(this.id, this.before);
  final Object? id;

  /// Where the lines ended.
  final double? before;
  double? up;
  double? from;
}

/// A request as the owner saw it when they answered.
final class Receipt {
  Receipt._(this.id, this._from, this._picture);
  final BotRequestId id;
  final Rect _from;
  final ui.Image? _picture;

  /// The balloon with the answer. Null: it has no words of its own.
  Rect? _to;
}

class TalkMotionScope extends InheritedWidget {
  const TalkMotionScope({required this.motion, required super.child, super.key});
  final TalkMotion motion;

  @override
  bool updateShouldNotify(TalkMotionScope old) => old.motion != motion;
}

/// Over the conversation: the request that folds. It is a picture, which takes no press and says nothing.
class ReceiptLayer extends StatelessWidget {
  const ReceiptLayer(this.motion, {super.key});
  final TalkMotion motion;

  @override
  Widget build(BuildContext context) => IgnorePointer(
    child: ExcludeSemantics(
      child: Builder(
        builder: (context) => CustomPaint(
          painter: _ReceiptPainter(
            motion,
            place: () => context.findRenderObject()! as RenderBox,
            ground: context.talk.background,
            own: context.talk.own,
            glass: context.fold.color.glass,
            check: context.fold.color.brand,
          ),
          child: const SizedBox.expand(),
        ),
      ),
    ),
  );
}

class _ReceiptPainter extends CustomPainter {
  _ReceiptPainter(
    this.motion, {
    required this.place,
    required this.ground,
    required this.own,
    required this.glass,
    required this.check,
  }) : super(repaint: motion);
  final TalkMotion motion;
  final RenderBox Function() place;
  final Color ground;
  final Color own;
  final Color glass;
  final Color check;

  static const _foldCurve = Cubic(0.39, 0.1, 0.32, 1);
  static const _goCurve = Cubic(0.34, 0.04, 0.22, 1);

  @override
  void paint(Canvas canvas, Size size) {
    final receipt = motion.receipt;
    if (receipt == null) return;
    double part(double after, double time) => ((motion._folded - after) / time).clamp(0, 1);
    final from = receipt._from;
    final to = receipt._to == null ? from : Rect.lerp(from, receipt._to, _goCurve.transform(part(74, 241)))!;
    final origin = place().localToGlobal(Offset.zero);
    final (w, h) = (from.width, from.height);
    final all = Offset.zero & from.size;
    final leaves = 1 - part(270, 90);
    canvas
      ..save()
      ..translate(to.left - origin.dx, to.top - origin.dy)
      ..scale(to.width / w, to.height / h)
      ..saveLayer(all, Paint()..color = const Color(0xFF000000).withValues(alpha: leaves))
      ..clipRRect(RRect.fromRectAndRadius(all, const Radius.circular(Sizes.rowRadius)))
      ..drawRect(all, Paint()..color = ground);
    if (receipt._picture case final picture?) {
      canvas.drawImageRect(
        picture,
        Offset.zero & Size(picture.width.toDouble(), picture.height.toDouble()),
        all,
        Paint()
          ..filterQuality = FilterQuality.medium
          ..color = const Color(0xFF000000).withValues(alpha: 1 - part(40, 116)),
      );
    }
    final folded = _foldCurve.transform(part(0, 225));
    canvas.drawPath(
      Path()
        ..moveTo(w * (0.95 + (-1.06 - 0.95) * folded), 0)
        ..lineTo(w, 0)
        ..lineTo(w, h * (0.15 + (2.16 - 0.15) * folded))
        ..close(),
      Paint()
        ..shader = LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: [own, Color.alphaBlend(glass, ground)],
        ).createShader(all),
    );
    final checked = part(100, 100);
    if (checked > 0) {
      final side = 27 * (0.6 + 0.4 * checked);
      canvas
        ..translate(w / 2, h / 2)
        // As it is on the page, whatever the sheet does.
        ..scale(w / to.width, h / to.height)
        ..translate(-side / 2, -side / 2);
      paintPic(canvas, Size.square(side), Pic.check, color: check.withValues(alpha: checked));
    }
    canvas
      ..restore()
      ..restore();
  }

  @override
  bool shouldRepaint(_ReceiptPainter old) =>
      old.motion != motion || old.ground != ground || old.own != own || old.glass != glass || old.check != check;
}
