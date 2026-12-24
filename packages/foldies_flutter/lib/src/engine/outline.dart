import 'dart:math' as math;
import 'dart:typed_data';

import '../generated/geometry.g.dart';
import '../generated/look.g.dart';
import 'geometry_types.dart';

/// A cubic Bézier: x and y of its start, two controls and end.
typedef Cubic = Float64List;
typedef _Curve = Vec Function(double u);

/// Fold depths are drawn in steps of this many box units, so a moving fold reuses its paths.
const _depthStep = 0.1;

/// An arc is drawn in pieces that turn by at most this much.
const _pieceTurn = math.pi / 4;

double _hypot(double x, double y) => math.sqrt(x * x + y * y);

/// The cubic that passes through a curve at 0, 1/3, 2/3 and 1.
Cubic _through(_Curve curve) {
  final a = curve(0);
  final p = curve(1 / 3);
  final q = curve(2 / 3);
  final b = curve(1);
  double first(double a, double p, double q, double b) => (-5 * a + 18 * p - 9 * q + 2 * b) / 6;
  double second(double a, double p, double q, double b) => (2 * a - 9 * p + 18 * q - 5 * b) / 6;
  return Cubic(8)
    ..[0] = a.$1
    ..[1] = a.$2
    ..[2] = first(a.$1, p.$1, q.$1, b.$1)
    ..[3] = first(a.$2, p.$2, q.$2, b.$2)
    ..[4] = second(a.$1, p.$1, q.$1, b.$1)
    ..[5] = second(a.$2, p.$2, q.$2, b.$2)
    ..[6] = b.$1
    ..[7] = b.$2;
}

/// The body's rounded corners in order, or its circle, before they swell. Straight sides join them.
List<_Curve> _corners(BodyOutline outline) {
  switch (outline) {
    case CircleOutline(:final center, :final r, :final wobble, :final phase):
      const n = 8;
      return [
        for (var i = 0; i < n; i++)
          (u) {
            final a = (i + u) / n * 2 * math.pi;
            final k = r * (1 + wobble * math.sin(2 * a + phase));
            return (center.$1 + k * math.cos(a), center.$2 + k * math.sin(a));
          },
      ];
    case CornersOutline(:final corners):
      final n = corners.length;
      return [
        for (var i = 0; i < n; i++)
          ..._corner(corners[i], corners[(i + n - 1) % n], corners[(i + 1) % n]),
      ];
  }
}

typedef _Corner = (double x, double y, double radius);

/// A corner rounded with an arc that touches both sides, taking at most 0.497 of a side.
Iterable<_Curve> _corner(_Corner corner, _Corner previous, _Corner next) sync* {
  final (x, y, radius) = corner;
  ({double x, double y, double length}) toward(_Corner to) {
    final length = _hypot(to.$1 - x, to.$2 - y);
    return (x: (to.$1 - x) / length, y: (to.$2 - y) / length, length: length);
  }

  final before = toward(previous);
  final after = toward(next);
  final half = math.acos(before.x * after.x + before.y * after.y) / 2;
  final reach = [
    radius / math.tan(half),
    before.length * 0.497,
    after.length * 0.497,
  ].reduce(math.min);
  final r = reach * math.tan(half);
  final out = r / math.sin(half) / _hypot(before.x + after.x, before.y + after.y);
  final cx = x + (before.x + after.x) * out;
  final cy = y + (before.y + after.y) * out;
  final start = math.atan2(y + before.y * reach - cy, x + before.x * reach - cx);
  final turn = math.atan2(y + after.y * reach - cy, x + after.x * reach - cx) - start;
  final sweep = turn > math.pi ? turn - 2 * math.pi : (turn < -math.pi ? turn + 2 * math.pi : turn);
  final pieces = (sweep.abs() / _pieceTurn).ceil();
  for (var p = 0; p < pieces; p++) {
    yield (u) {
      final a = start + sweep * (p + u) / pieces;
      return (cx + r * math.cos(a), cy + r * math.sin(a));
    };
  }
}

/// Joins pieces in order with straight sides where one ends away from the next, and closes them.
List<Cubic> _close(List<Cubic> pieces) {
  final out = <Cubic>[];
  for (var i = 0; i < pieces.length; i++) {
    final s = pieces[i];
    final next = pieces[(i + 1) % pieces.length];
    out.add(s);
    final dx = next[0] - s[6];
    final dy = next[1] - s[7];
    if (_hypot(dx, dy) > 1e-3) out.add(_through((u) => (s[6] + dx * u, s[7] + dy * u)));
  }
  return out;
}

/// The body's outline as closed cubics. The corners swell; the sides between them stay straight.
List<Cubic> _outlineOf(BodyOutline body) {
  final curves = _corners(body);
  var top = double.infinity;
  var bottom = double.negativeInfinity;
  for (final curve in curves) {
    for (var i = 0; i < 12; i++) {
      final y = curve(i / 12).$2;
      top = math.min(top, y);
      bottom = math.max(bottom, y);
    }
  }
  Vec swell(Vec p) {
    final (x, y) = p;
    final wide = 1 + geometry.swellSides * math.sin(math.pi * (y - top) / (bottom - top));
    final long = geometry.swellEnds * math.sin(math.pi * math.min(1, math.max(0, x / 100)));
    return (50 + (x - 50) * wide, y + (y - 50) * long);
  }

  return _close([for (final curve in curves) _through((u) => swell(curve(u)))]);
}

double _bezier(double a, double b, double c, double d, double u) {
  final v = 1 - u;
  return v * v * v * a + 3 * v * v * u * b + 3 * v * u * u * c + u * u * u * d;
}

Vec _at(Cubic s, double u) =>
    (_bezier(s[0], s[2], s[4], s[6], u), _bezier(s[1], s[3], s[5], s[7], u));

/// What of a closed outline lies where x·nx + y·ny ≤ limit, closed along the cut.
List<Cubic> _cut(List<Cubic> outline, Vec normal, double limit) {
  final (nx, ny) = normal;
  final kept = <Cubic>[];
  for (final s in outline) {
    double over(double u) {
      final (x, y) = _at(s, u);
      return x * nx + y * ny - limit;
    }

    final crossings = [0.0];
    const samples = 8;
    for (var i = 0; i < samples; i++) {
      var lo = i / samples;
      var hi = (i + 1) / samples;
      final rising = over(lo) <= 0;
      if (rising == over(hi) <= 0) continue;
      for (var k = 0; k < 30; k++) {
        final mid = (lo + hi) / 2;
        if (over(mid) <= 0 == rising) {
          lo = mid;
        } else {
          hi = mid;
        }
      }
      crossings.add(lo);
    }
    crossings.add(1);
    for (var i = 1; i < crossings.length; i++) {
      final from = crossings[i - 1];
      final to = crossings[i];
      if (to - from <= 1e-6 || over((from + to) / 2) > 0) continue;
      final whole = from == 0 && to == 1;
      kept.add(whole ? s : _through((u) => _at(s, from + (to - from) * u)));
    }
  }
  return _close(kept);
}

/// The cubics mirrored over the line x·nx + y·ny = limit, with (nx, ny) of length 1.
List<Cubic> _mirror(List<Cubic> outline, Vec normal, double limit) {
  final (nx, ny) = normal;
  return [
    for (final s in outline)
      () {
        final out = Cubic(8);
        for (var i = 0; i < 8; i += 2) {
          final d = 2 * (s[i] * nx + s[i + 1] * ny - limit);
          out[i] = s[i] - d * nx;
          out[i + 1] = s[i + 1] - d * ny;
        }
        return out;
      }(),
  ];
}

class _Body {
  factory _Body(BodyShape shape) {
    final outline = _outlineOf(shape.outline);
    final (x, y) = shape.fold.toward;
    final length = _hypot(x, y);
    final normal = (x / length, y / length);
    var edge = double.negativeInfinity;
    for (final s in outline) {
      for (var i = 0; i < 16; i++) {
        final p = _at(s, i / 16);
        edge = math.max(edge, p.$1 * normal.$1 + p.$2 * normal.$2);
      }
    }
    return _Body._(outline, normal, edge);
  }

  const _Body._(this.outline, this.normal, this.edge);

  final List<Cubic> outline;
  final Vec normal;

  /// How far the outline reaches along the normal: the fold line starts here.
  final double edge;
}

final _bodies = <FoldieShape, _Body>{};
_Body _bodyOf(FoldieShape shape) => _bodies[shape] ??= _Body(geometry.shapes[shape.index]);

/// The step whose paths draw a fold this deep, in box units. 0 is no fold.
int foldStep(double depth) => math.max(0, (depth / _depthStep).round());

/// The body with its fold cut off, and what was cut off, turned over the fold line.
({List<Cubic> sheet, List<Cubic> flap}) folded(FoldieShape shape, int step) {
  final body = _bodyOf(shape);
  if (step == 0) return (sheet: body.outline, flap: const []);
  final normal = body.normal;
  final limit = body.edge - step * _depthStep;
  return (
    sheet: _cut(body.outline, normal, limit),
    flap: _mirror(_cut(body.outline, (-normal.$1, -normal.$2), -limit), normal, limit),
  );
}

/// The crease: the body left of the shape's crease line.
List<Cubic> creaseOf(FoldieShape shape) =>
    _cut(_bodyOf(shape).outline, (1, 0), geometry.shapes[shape.index].crease);

/// The band: the body between two heights above the eyes.
List<Cubic> bandOf(FoldieShape shape) {
  final eyes = geometry.shapes[shape.index].face.$2;
  final below = _cut(_bodyOf(shape).outline, (0, 1), eyes + geometry.bandTo);
  return _cut(below, (0, -1), -(eyes + geometry.bandFrom));
}
