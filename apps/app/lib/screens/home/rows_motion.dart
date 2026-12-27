import 'dart:async';
import 'dart:math';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../theme/theme.dart';
import '../../ui/moved.dart';

/// What moves in the list: the rows that part as a page opens out of one, those that go to another place, those of a
/// group that opens, and the face of the row that was pressed. One thing at a time, and all of it only painted.
class RowsMotion extends ChangeNotifier {
  RowsMotion(this._list) {
    _way = AnimationController(vsync: _list)..addListener(notifyListeners);
  }

  final TickerProviderStateMixin _list;
  late final AnimationController _way;
  _Moving _now = const _Still();

  @override
  void dispose() {
    _way.dispose();
    super.dispose();
  }

  void _begin(_Moving moving, Duration time) {
    _way.stop();
    if (Motion.isReduced(_list.context)) return stop();
    _now = moving;
    _way.duration = time;
    unawaited(
      _way.forward(from: 0).then((_) {
        // Behind the page that opened, they stay apart until the list is seen again.
        if (moving is! _Part) stop();
      }),
    );
  }

  /// All of it is in its place.
  void stop() {
    _way.stop();
    if (_now is _Still) return;
    _now = const _Still();
    notifyListeners();
  }

  /// The rows make way for the page that opens out of [from], on the screen.
  void part(Rect from) => _begin(_Part(from), Motion.part);

  /// The face of the row of [channelId] says that it heard.
  void nod(ChannelId channelId) => _begin(_Nod(channelId), const Duration(milliseconds: 340));

  /// The rows of a group come out from under its name.
  void unfold(List<HomeRowId> rows) => _begin(_Unfold(rows), Motion.unfold + const Duration(milliseconds: 50));

  /// The rows in [nodes] go from where they are to where the next frame has them.
  void settle(Map<HomeRowId, FocusNode> nodes) {
    if (Motion.isReduced(_list.context)) return;
    Map<HomeRowId, double> tops() => {
      for (final MapEntry(key: id, value: node) in nodes.entries)
        if (node.context?.findRenderObject() case final RenderBox box when box.attached && box.hasSize)
          id: box.localToGlobal(Offset.zero).dy,
    };
    final before = tops();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_list.mounted) return;
      final off = {
        for (final MapEntry(key: id, value: top) in tops().entries)
          if (before[id] case final was? when (was - top).abs() >= 1) id: was - top,
      };
      if (off.isNotEmpty) _begin(_Settle(off), Motion.settle);
    });
  }

  double get _at => Motion.reveal.transform(_way.value);

  Away ofHead(RenderBox place) => switch (_now) {
    final _Part part => part.of(place, _at),
    _ => inPlace,
  };

  /// Of the row of [id].
  Away Function(RenderBox place) ofRow(HomeRowId id) => (place) {
    switch (_now) {
      case final _Part part:
        return part.of(place, _at);
      case _Settle(:final off):
        final by = off[id];
        if (by == null) return inPlace;
        // One that goes far does not cross the list: it comes in where it is.
        return by.abs() > 130
            ? (by: Offset(0, -9 * (1 - _at)), scale: 1, turn: 0, veil: 1 - _at)
            : (by: Offset(0, by * (1 - _at)), scale: 1, turn: 0, veil: 0);
      case _Unfold(:final rows) when rows.contains(id):
        final time = _way.value * 280 - 25 * min(rows.indexOf(id), 2);
        final there = Curves.easeOut.transform((time / 230).clamp(0, 1));
        return (by: Offset(0, -6 * (1 - there)), scale: 1, turn: 0, veil: 0.9 * (1 - there));
      case _:
        return inPlace;
    }
  };

  /// Of the face of the row of [channelId].
  Away Function(RenderBox place) ofFace(ChannelId channelId) =>
      (_) => switch (_now) {
        _Nod(channelId: final heard) when heard == channelId => (
          by: Offset(0, along(_at, const [(0, 0), (0.48, -3), (1, 0)])),
          scale: 1,
          turn: along(_at, const [(0, 0), (0.48, -5), (1, 0)]) * pi / 180,
          veil: 0,
        ),
        _ => inPlace,
      };
}

sealed class _Moving {
  const _Moving();
}

final class _Still extends _Moving {
  const _Still();
}

final class _Part extends _Moving {
  const _Part(this.from);
  final Rect from;

  /// Those over what was pressed go up, and those under it go down: the near ones the most.
  Away of(RenderBox place, double at) {
    final off = place.localToGlobal(place.size.center(Offset.zero)).dy - from.center.dy;
    return (by: Offset(0, off.sign * max(10, 32 - off.abs() * 0.04) * at), scale: 1 - 0.025 * at, turn: 0, veil: at);
  }
}

final class _Nod extends _Moving {
  const _Nod(this.channelId);
  final ChannelId channelId;
}

final class _Unfold extends _Moving {
  const _Unfold(this.rows);
  final List<HomeRowId> rows;
}

final class _Settle extends _Moving {
  const _Settle(this.off);
  final Map<HomeRowId, double> off;
}
