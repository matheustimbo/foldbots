import 'dart:async';
import 'dart:math';

import 'package:flutter/widgets.dart';

import '../routes/route.dart';
import '../theme/theme.dart';
import '../ui/moved.dart';

/// How one page takes the place of another on a phone: from the side, or out of the row that was pressed; and back to
/// the side as it goes. The route has changed already, and a turn that is stopped leaves only the page that is open.
final class PageTurn extends ChangeNotifier {
  PageTurn(TickerProvider vsync) : _way = AnimationController(vsync: vsync, value: 1);

  final AnimationController _way;
  VoidCallback? _then;
  Rect? _outOf;
  bool _isOn = false;

  /// A page comes, or goes.
  bool get isOn => _isOn;

  /// The page that goes, over the one that is open now.
  AppRoute? get leaving => _leaving;
  AppRoute? _leaving;

  /// The page that the one that comes goes over.
  AppRoute? get under => _under;
  AppRoute? _under;

  @override
  void dispose() {
    _way.dispose();
    super.dispose();
  }

  /// A page comes, over the page [over] or over the list; [outOf] a row of it, or else from the side.
  void comes({required AppRoute? over, required Rect? outOf, required VoidCallback then}) {
    _under = over;
    _outOf = outOf;
    _begin(outOf == null ? Motion.page : Motion.expand, then);
  }

  /// [from] goes.
  void goes(AppRoute from, {required VoidCallback then}) {
    _leaving = from;
    _begin(Motion.page, then);
  }

  void _begin(Duration time, VoidCallback then) {
    _isOn = true;
    _then = then;
    _way.duration = time;
    unawaited(_way.forward(from: 0).then((_) => _end()));
    notifyListeners();
  }

  void _end() {
    final then = _then;
    stop();
    then?.call();
  }

  void stop() {
    _way
      ..stop()
      ..value = 1;
    _then = null;
    _leaving = _under = null;
    _outOf = null;
    if (!_isOn) return;
    _isOn = false;
    notifyListeners();
  }

  double get _slid => Motion.pageCurve.transform(_way.value);

  /// Around each page. Only the one that moves is painted elsewhere. One that is still coming in takes no tap yet.
  Widget around(AppRoute route, {required bool isMain, required Widget child}) => AbsorbPointer(
    absorbing: isMain && _isOn && _leaving == null,
    child: ClipRRect(
      clipper: _Opens(_way, () => isMain ? _outOf : null),
      child: Moved(
        listens: _way,
        away: (place) {
          if (!_isOn) return inPlace;
          final wide = place.size.width;
          if (route == _leaving) return (by: Offset(wide * _slid, 0), scale: 1, turn: 0, veil: 0);
          if (!isMain || _leaving != null || _outOf != null) return inPlace;
          return (by: Offset(wide * (1 - _slid), 0), scale: 1, turn: 0, veil: 0);
        },
        child: child,
      ),
    ),
  );

  /// Around the list, which goes aside for a page that comes from the side, and comes back as it goes.
  Widget ofList({required Color color, required Widget child}) => Moved(
    listens: _way,
    veil: color,
    away: (place) {
      if (!_isOn || _outOf != null || _under != null) return inPlace;
      final aside = _leaving == null ? _slid : 1 - _slid;
      return (by: Offset(-besideBy * place.size.width * aside, 0), scale: 1, turn: 0, veil: besideVeil * aside);
    },
    child: child,
  );
}

/// How far to the side what is under a page stands, in its own widths, and how much of it is not seen.
const besideBy = 0.19;
const besideVeil = 0.52;

/// The page seen through a hole that grows from the row that was pressed.
class _Opens extends CustomClipper<RRect> {
  _Opens(this.way, this.outOf) : super(reclip: way);
  final Animation<double> way;
  final Rect? Function() outOf;

  @override
  RRect getClip(Size size) {
    final page = Offset.zero & size;
    final row = outOf();
    if (row == null) return RRect.fromRectAndRadius(page, Radius.zero);
    final at = Motion.expandCurve.transform(way.value);
    final left = along(at, const [(0, 1), (0.63, 0.11), (1, 0)]);
    final round = along(at, const [(0, 22), (0.63, 26), (1, 0)]);
    return RRect.fromRectAndRadius(
      Rect.fromLTRB(
        max(0, row.left * left),
        max(0, row.top * left),
        size.width - max(0, (size.width - row.right) * left),
        size.height - max(0, (size.height - row.bottom) * left),
      ),
      Radius.circular(round),
    );
  }

  @override
  bool shouldReclip(_Opens old) => true;
}
