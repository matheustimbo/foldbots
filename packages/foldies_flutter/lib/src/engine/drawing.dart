import 'dart:math' as math;

import '../generated/geometry.g.dart';
import '../generated/keys.g.dart';
import '../generated/look.g.dart';
import 'engine.dart';
import 'geometry_types.dart';
import 'look.dart';
import 'outline.dart';

double _clamp(double v, double a, double b) => v < a ? a : (v > b ? b : v);

/// Two 0xAARRGGBB colours mixed, [t] of the way from [a] to [b]. The result is opaque.
int mix(int a, int b, double t) {
  int part(int shift) {
    final from = (a >> shift) & 0xff;
    return (from + (((b >> shift) & 0xff) - from) * t).round() << shift;
  }

  return 0xff000000 | part(16) | part(8) | part(0);
}

/// Whether an avatar of this size in px draws no mouth: the small faces of a channel.
bool mouthless(double size) => size <= geometry.mouthlessSize;

/// Every number and colour one frame draws a look with, in the 100-unit box. One instance is kept
/// per avatar and written over by each frame.
class Drawing {
  Drawing(this.look, {required this.small})
    : shape = geometry.shapes[look.shape.index],
      eye = geometry.eyes[look.eyes.index];

  final FoldieLook look;

  /// A face with no mouth.
  final bool small;
  final BodyShape shape;
  final EyeDrawing eye;

  double bodyX = 0;
  double bodyY = 0;

  /// Degrees, about (50, 55).
  double spin = 0;

  /// Degrees, about (50, 91), where the body also scales.
  double tilt = 0;
  double scaleX = 1;
  double scaleY = 1;

  int skin = 0;
  int fold = 0;
  int foldedTo = 0;

  /// The crease's or the band's colour.
  int trim = 0;

  /// The point between the eyes at rest.
  double faceX = 0;
  double faceY = 0;

  /// How far the eyes, and what follows them, moved from there.
  double gazeX = 0;
  double gazeY = 0;
  double eyeScaleX = 1;
  double eyeScaleY = 1;

  /// Half the height of an upright stroke eye.
  double strokeHalf = 0;

  /// The eyes drawn in place of the look's own, or null.
  DrawnEyes? drawnEyes;
  double drawnEyeWidth = 0;
  double browLift = 0;

  MouthShape mouth = const NoMouth();
  double mouthX = 0;

  /// How far down the middle of a stroke mouth moves.
  double mouthBend = 0;

  /// Half the width and height of the mouth when it is an ellipse, or null.
  Vec? mouthEllipse;

  double sleepOpacity = 0;
  double sleepY = 0;

  /// Where an end of a brow is, from the middle of its eye.
  Vec browEnd(BrowEnd end) => (end.$1, end.$2 + end.$3 * browLift);

  void draw(Frame frame) {
    final v = frame.values;
    bodyX = v[Channel.bodyX];
    bodyY = v[Channel.bodyY];
    spin = v[Channel.bodySpin];
    tilt = v[Channel.bodyTilt] + shape.tilt;
    scaleX = 1 + v[Channel.bodyScaleX];
    scaleY = 1 + v[Channel.bodyScaleY];

    final paint = geometry.paints[look.paint.index];
    skin = mix(paint, geometry.paused, _clamp(v[Channel.pauseTint], 0, 1));
    trim = switch (look.cheek) {
      FoldieCheek.crease => mix(skin, geometry.ink, geometry.creaseInk),
      FoldieCheek.band => mix(skin, geometry.white, geometry.bandWhite),
      _ => 0,
    };
    fold = frame.foldColor == FoldColor.own
        ? mix(paint, geometry.white, geometry.ownFoldWhite)
        : geometry.foldColors[frame.foldColor.index];
    final depth = (v[Channel.foldOpen] + v[Channel.foldPeek]) * frame.foldClose;
    foldedTo = foldStep(depth * shape.foldScale);

    faceX = shape.face.$1 + v[Channel.faceX] + v[Channel.asideX] * shape.fold.room.$1;
    faceY = shape.face.$2 + v[Channel.faceY] + v[Channel.asideY] * shape.fold.room.$2;
    gazeX = v[Channel.gazeX] * geometry.gazeTravel.$1;
    gazeY = v[Channel.gazeY] * geometry.gazeTravel.$2;

    final drawn = drawnEyes = geometry.drawnEyes[frame.eyes.index];
    final open = math.max(0.06, 1 + v[Channel.eyeOpen]);
    final size = 1 + v[Channel.eyeSize];
    eyeScaleX = size;
    eyeScaleY = size * open;
    if (eye case StrokeEye(:final half)) {
      // An upright stroke gets shorter as it closes, and only flattens once it is a dot.
      if (drawn == null) eyeScaleY = size * math.min(1, open * 2);
      strokeHalf = half * math.max(open, 0.5);
    }
    if (drawn != null) {
      final squeezed = frame.eyes == EyeShape.happy && look.cheek == FoldieCheek.glasses;
      drawnEyeWidth = squeezed ? geometry.glassesHappyEyes : drawn.width;
    }
    browLift = _clamp(v[Channel.browLift], 0, 1);

    if (!small) {
      mouth = geometry.mouths[(frame.mouth ?? look.mouth).index];
      mouthX = v[Channel.mouthX];
      mouthBend = geometry.mouthBend * v[Channel.mouthCurve];
      final open = v[Channel.mouthOpen];
      // A look without a mouth stays without one while it talks or gasps.
      if (mouth is! NoMouth && open > geometry.mouthOpenThreshold) {
        final (rx, wider) = geometry.mouthOpenRx;
        final (ry, taller) = geometry.mouthOpenRy;
        mouthEllipse = (rx + wider * open, ry + taller * open);
      } else {
        mouthEllipse = mouth is DotMouth ? geometry.mouthDot : null;
      }
    }

    final zz = v[Channel.fxSleep];
    sleepOpacity = zz > 0 ? math.sin(math.pi * _clamp(zz, 0, 1)) : 0;
    sleepY = -8 * zz;
  }
}
