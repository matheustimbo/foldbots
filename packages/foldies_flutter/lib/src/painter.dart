import 'dart:math' as math;

import 'package:flutter/widgets.dart' hide Cubic;

import 'engine/drawing.dart';
import 'engine/engine.dart';
import 'engine/geometry_types.dart';
import 'engine/look.dart';
import 'engine/outline.dart';
import 'generated/geometry.g.dart';
import 'generated/keys.g.dart';
import 'generated/look.g.dart';

/// The bot's colour.
Color colorOf(FoldiePaint paint) => Color(geometry.paints[paint.index]);

Path _join(List<Cubic> outline) {
  final path = Path();
  if (outline.isEmpty) return path;
  path.moveTo(outline.first[0], outline.first[1]);
  for (final s in outline) {
    path.cubicTo(s[2], s[3], s[4], s[5], s[6], s[7]);
  }
  return path..close();
}

final _tokens = RegExp(r'[A-Za-z]|-?\d+(?:\.\d+)?');

/// The SVG path data that packages/foldies/data/geometry.json uses.
Path _parse(String d) {
  final tokens = [for (final m in _tokens.allMatches(d)) m[0]!];
  final path = Path();
  var x = 0.0;
  var y = 0.0;
  var command = '';
  var i = 0;
  double next() => double.parse(tokens[i++]);
  while (i < tokens.length) {
    if (double.tryParse(tokens[i]) == null) command = tokens[i++];
    switch (command) {
      case 'M':
        path.moveTo(x = next(), y = next());
      case 'L':
        path.lineTo(x = next(), y = next());
      case 'l':
        path.lineTo(x += next(), y += next());
      case 'H':
        path.lineTo(x = next(), y);
      case 'h':
        path.lineTo(x += next(), y);
      case 'V':
        path.lineTo(x, y = next());
      case 'Q':
        path.quadraticBezierTo(next(), next(), x = next(), y = next());
      case 'C':
        path.cubicTo(next(), next(), next(), next(), x = next(), y = next());
      case 'A':
        final radius = Radius.elliptical(next(), next());
        final rotation = next();
        final large = next() == 1;
        final clockwise = next() == 1;
        path.arcToPoint(
          Offset(x = next(), y = next()),
          radius: radius,
          rotation: rotation,
          largeArc: large,
          clockwise: clockwise,
        );
      case 'Z':
        path.close();
      default:
        throw FormatException('no path command $command', d);
    }
  }
  return path;
}

/// Paths are made once and shared by every avatar.
final _parsed = <String, Path>{};
Path _svg(String d) => _parsed[d] ??= _parse(d);

final _folded = <(FoldieShape, int), (Path sheet, Path flap)>{};
(Path, Path) _foldedPaths(FoldieShape shape, int step) => _folded[(shape, step)] ??= () {
  final (:sheet, :flap) = folded(shape, step);
  return (_join(sheet), _join(flap));
}();

final _creases = <FoldieShape, Path>{};
final _bands = <FoldieShape, Path>{};

final _mouthLine = Path();
final _fill = Paint();
final _pen = Paint()
  ..style = PaintingStyle.stroke
  ..strokeCap = StrokeCap.round
  ..strokeJoin = StrokeJoin.round;

Paint _filled(int color) => _fill..color = Color(color);
Paint _stroke(int color, double width) => _pen
  ..color = Color(color)
  ..strokeWidth = width;

void _turn(Canvas canvas, double degrees, double x, double y) {
  if (degrees == 0) return;
  canvas
    ..translate(x, y)
    ..rotate(degrees * math.pi / 180)
    ..translate(-x, -y);
}

/// Draws a face into a square of [size] logical px. [separation] is the colour of an outline
/// around the body, for faces that overlap.
void paintFoldie(Canvas canvas, double size, Drawing d, {Color? separation}) {
  final look = d.look;
  canvas
    ..save()
    ..scale(size / 100);

  canvas
    ..save()
    ..translate(d.bodyX, d.bodyY);
  _turn(canvas, d.spin, 50, 55);
  _turn(canvas, d.tilt, 50, 91);
  canvas
    ..translate(50, 91)
    ..scale(d.scaleX, d.scaleY)
    ..translate(-50, -91);

  final (sheet, flap) = _foldedPaths(look.shape, d.foldedTo);
  if (separation != null) {
    canvas.drawPath(sheet, _stroke(0, geometry.separation)..color = separation);
  }
  canvas.drawPath(sheet, _filled(d.skin));
  if (look.cheek == FoldieCheek.crease) {
    canvas.drawPath(_creases[look.shape] ??= _join(creaseOf(look.shape)), _filled(d.trim));
  } else if (look.cheek == FoldieCheek.band) {
    canvas.drawPath(_bands[look.shape] ??= _join(bandOf(look.shape)), _filled(d.trim));
  }
  if (d.foldedTo > 0) canvas.drawPath(flap, _filled(d.fold));
  _paintFace(canvas, d);
  canvas.restore();

  if (d.sleepOpacity > 0) {
    canvas.translate(0, d.sleepY);
    final color = Color(geometry.paints[look.paint.index]).withValues(alpha: d.sleepOpacity);
    for (final (path, width) in geometry.sleep) {
      canvas.drawPath(_svg(path), _stroke(0, width)..color = color);
    }
  }
  canvas.restore();
}

/// The body outline of [look] in the 100×100 drawing box at rest in [state].
Path foldieSheetPath(FoldieLook look, {FoldieState state = FoldieState.idle, double size = 100}) {
  final d = Drawing(look, small: mouthless(size))..draw(stillFrame(state, look.temperament, size));
  return _foldedPaths(look.shape, d.foldedTo).$1;
}

/// Draws a face with a transitional [sheet] outline (in 100×100 box units) and [skin] colour while
/// morphing between shapes or paints, keeping the target features and fading the folded corner in.
void paintFoldieMorph(
  Canvas canvas,
  double size,
  FoldieLook look, {
  required Path sheet,
  required Color skin,
  required double flapOpacity,
  FoldieState state = FoldieState.idle,
}) {
  final d = Drawing(look, small: mouthless(size))..draw(stillFrame(state, look.temperament, size));
  canvas
    ..save()
    ..scale(size / 100);

  canvas
    ..save()
    ..translate(d.bodyX, d.bodyY);
  _turn(canvas, d.spin, 50, 55);
  _turn(canvas, d.tilt, 50, 91);
  canvas
    ..translate(50, 91)
    ..scale(d.scaleX, d.scaleY)
    ..translate(-50, -91);

  canvas.drawPath(sheet, _fill..color = skin);
  if (flapOpacity > 0 && d.foldedTo > 0) {
    final (_, flap) = _foldedPaths(look.shape, d.foldedTo);
    canvas.drawPath(flap, _fill..color = Color(d.fold).withValues(alpha: flapOpacity.clamp(0, 1)));
  }
  _paintFace(canvas, d);
  canvas.restore();
  canvas.restore();
}

void _paintFace(Canvas canvas, Drawing d) {
  final look = d.look;
  final ink = geometry.ink;
  canvas
    ..save()
    ..translate(d.faceX, d.faceY);
  final gap = d.shape.eyeGap;
  _eye(canvas, d, -gap, d.drawnEyes?.left);
  _eye(canvas, d, gap, d.drawnEyes?.right);
  if (!d.small) _mouth(canvas, d);
  canvas.translate(d.gazeX, d.gazeY);
  if (look.cheek == FoldieCheek.glasses) {
    final pen = _stroke(ink, geometry.glassesWidth);
    final r = gap * geometry.glassesR;
    canvas
      ..drawCircle(Offset(-gap, 0), r, pen)
      ..drawCircle(Offset(gap, 0), r, pen)
      ..drawLine(Offset(r - gap, 0), Offset(gap - r, 0), pen);
  } else if (look.cheek == FoldieCheek.brows) {
    final pen = _stroke(ink, geometry.browWidth);
    for (final (x, (from, to)) in [(-gap, geometry.browLeft), (gap, geometry.browRight)]) {
      final (ax, ay) = d.browEnd(from);
      final (bx, by) = d.browEnd(to);
      canvas.drawLine(Offset(x + ax, ay), Offset(x + bx, by), pen);
    }
  }
  canvas.restore();

  if (look.cheek == FoldieCheek.spot) {
    final (x, y) = d.shape.face;
    final (dx, dy) = geometry.spot;
    canvas.drawCircle(Offset(x - gap + dx, y + dy), geometry.spotR, _filled(ink));
  }
}

void _eye(Canvas canvas, Drawing d, double x, String? drawn) {
  canvas
    ..save()
    ..translate(d.gazeX + x, d.gazeY)
    ..scale(d.eyeScaleX, d.eyeScaleY);
  if (drawn != null) {
    canvas.drawPath(_svg(drawn), _stroke(geometry.ink, d.drawnEyeWidth));
  } else {
    switch (d.eye) {
      case StrokeEye(:final width):
        final end = Offset(0, d.strokeHalf);
        canvas.drawLine(-end, end, _stroke(geometry.ink, width));
      case FilledEye(d: final path, :final highlight):
        canvas.drawPath(_svg(path), _filled(geometry.ink));
        if (highlight) {
          final (cx, cy) = geometry.highlightCenter;
          final shine = _filled(geometry.highlightColor);
          canvas.drawCircle(Offset(cx, cy), geometry.highlightR, shine);
        }
    }
  }
  canvas.restore();
}

void _mouth(Canvas canvas, Drawing d) {
  final x = d.mouthX;
  final y = geometry.mouthY;
  if (d.mouthEllipse case (final rx, final ry)) {
    final center = Offset(x, y + geometry.mouthDotY);
    final oval = Rect.fromCenter(center: center, width: 2 * rx, height: 2 * ry);
    canvas.drawOval(oval, _filled(geometry.ink));
  } else if (d.mouth case StrokeMouth(:final from, :final control, :final to)) {
    // Its middle moves with the mood, so no path of it can be kept; the object is.
    final path = _mouthLine
      ..reset()
      ..moveTo(x + from.$1, y + from.$2)
      ..quadraticBezierTo(x + control.$1, y + control.$2 + d.mouthBend, x + to.$1, y + to.$2);
    canvas.drawPath(path, _stroke(geometry.ink, geometry.mouthWidth));
  }
}
