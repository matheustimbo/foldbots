import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import 'boxes.dart';

/// What of something was on screen: stretches of its height, apart and in order. They hold while its size does.
typedef _Shown = ({Size size, List<(double, double)> stretches});

/// Whether the owner had the whole of something on screen: every part of it, at some moment, inside the window and
/// inside every box that scrolls around it, with nothing over it.
final class SeenWhole extends ChangeNotifier {
  /// Goes on what is to be seen.
  final region = GlobalKey();

  Object? _subject;
  final _shown = <RenderBox, _Shown>{};
  bool _whole = false;
  bool _looking = false;
  bool _gone = false;

  /// Positions are fractions of a pixel: this much missing is nothing missing, in px.
  static const _slack = 1.0;

  /// All of it was on screen since it came to be what it shows.
  bool get isWhole => _whole;

  /// What it shows: another starts over. Null: nothing that can be seen yet.
  void watch(Object? subject) {
    if (identical(subject, _subject)) return;
    _subject = subject;
    _shown.clear();
    _whole = false;
    if (subject == null || _looking) return;
    _looking = true;
    WidgetsBinding.instance.addPostFrameCallback(_afterFrame);
  }

  /// Nothing comes on screen without a frame, so each is looked at. It asks for none.
  void _afterFrame(Duration _) {
    if (_gone || _subject == null || _whole) {
      _looking = false;
      return;
    }
    if (lookNow()) {
      _looking = false;
      _whole = true;
      notifyListeners();
      return;
    }
    WidgetsBinding.instance.addPostFrameCallback(_afterFrame);
  }

  /// Adds what is on screen now. Returns whether all of it was, now or before.
  @visibleForTesting
  bool lookNow() {
    final state = WidgetsBinding.instance.lifecycleState;
    final context = region.currentContext;
    final box = context?.findRenderObject();
    if (state != null && state != AppLifecycleState.resumed || box is! RenderBox || !box.attached || !box.hasSize) {
      return false;
    }
    final view = View.of(context!);
    var top = 0.0;
    var bottom = (view.physicalSize.height - view.viewInsets.bottom) / view.devicePixelRatio;
    for (RenderObject? around = box; around != null; around = around.parent) {
      if (around is RenderBehind && around.isBehind) return false;
      if (around is! RenderAbstractViewport || around is! RenderBox) continue;
      final at = _heightOf(around as RenderBox);
      final (over, under) = around is Covered
          ? ((around as Covered).coveredTop, (around as Covered).coveredFoot)
          : (0.0, 0.0);
      if (at.$1 + over > top) top = at.$1 + over;
      if (at.$2 - under < bottom) bottom = at.$2 - under;
    }
    var whole = true;
    void look(RenderObject each) {
      if (each is! RenderBox || each is RenderParagraph || !_hasChildren(each)) {
        if (each is RenderBox && !_seen(each, top, bottom)) whole = false;
      } else {
        each.visitChildren(look);
      }
    }

    look(box);
    return whole;
  }

  bool _seen(RenderBox box, double top, double bottom) {
    final size = box.size;
    if (size.height <= _slack) return true;
    final (start, end) = _heightOf(box);
    var stretches = _shown[box]?.stretches ?? const <(double, double)>[];
    // Laid out anew, its lines are elsewhere in it: what was seen of it says nothing now.
    if (_shown[box]?.size != size) stretches = const [];
    final from = top > start ? top - start : 0.0;
    final to = bottom < end ? bottom - start : size.height;
    if (to > from) stretches = _with(stretches, from, to);
    _shown[box] = (size: size, stretches: stretches);
    return stretches.length == 1 && stretches.first.$1 <= _slack && stretches.first.$2 >= size.height - _slack;
  }

  static (double, double) _heightOf(RenderBox box) {
    final rect = MatrixUtils.transformRect(box.getTransformTo(null), Offset.zero & box.size);
    return (rect.top, rect.bottom);
  }

  static bool _hasChildren(RenderObject of) {
    var any = false;
    of.visitChildren((_) => any = true);
    return any;
  }

  static List<(double, double)> _with(List<(double, double)> stretches, double from, double to) {
    final out = <(double, double)>[];
    for (final (a, b) in [...stretches, (from, to)]..sort((x, y) => x.$1.compareTo(y.$1))) {
      if (out.isNotEmpty && a <= out.last.$2) {
        if (b > out.last.$2) out.last = (out.last.$1, b);
      } else {
        out.add((a, b));
      }
    }
    return out;
  }

  @override
  void dispose() {
    _gone = true;
    super.dispose();
  }
}
