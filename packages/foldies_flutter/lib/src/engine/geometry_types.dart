import '../generated/look.g.dart';

typedef Vec = (double x, double y);

/// The body before it folds: rounded corners, or a circle with a wobble.
sealed class BodyOutline {
  const BodyOutline();
}

class CornersOutline extends BodyOutline {
  const CornersOutline(this.corners);

  final List<(double x, double y, double radius)> corners;
}

class CircleOutline extends BodyOutline {
  const CircleOutline({
    required this.center,
    required this.r,
    required this.wobble,
    required this.phase,
  });

  final Vec center;
  final double r;
  final double wobble;
  final double phase;
}

/// Where a fold line cuts: across [toward], with [room] of the face's step aside.
class FoldPlace {
  const FoldPlace({required this.toward, required this.room});

  final Vec toward;
  final Vec room;
}

class BodyShape {
  const BodyShape({
    required this.outline,
    required this.fold,
    required this.foldScale,
    required this.face,
    required this.eyeGap,
    required this.tilt,
    required this.crease,
  });

  final BodyOutline outline;
  final FoldPlace fold;
  final double foldScale;

  /// x between the eyes, y of the eyes.
  final Vec face;

  /// Half the distance between the eyes.
  final double eyeGap;
  final double tilt;

  /// x of the crease's right edge.
  final double crease;
}

sealed class EyeDrawing {
  const EyeDrawing();
}

class FilledEye extends EyeDrawing {
  const FilledEye(this.d, {required this.highlight});

  /// SVG path data.
  final String d;
  final bool highlight;
}

/// An upright stroke.
class StrokeEye extends EyeDrawing {
  const StrokeEye({required this.half, required this.width});

  final double half;
  final double width;
}

/// Eyes that a state or a reaction draws in place of the look's own.
class DrawnEyes {
  const DrawnEyes({required this.left, required this.right, required this.width});

  /// SVG path data.
  final String left;
  final String right;
  final double width;
}

sealed class MouthShape {
  const MouthShape();
}

class NoMouth extends MouthShape {
  const NoMouth();
}

class DotMouth extends MouthShape {
  const DotMouth();
}

class StrokeMouth extends MouthShape {
  const StrokeMouth({required this.from, required this.control, required this.to});

  final Vec from;
  final Vec control;
  final Vec to;
}

typedef BrowEnd = (double x, double y, double lift);

/// data/geometry.json, typed. Colours are 0xAARRGGBB.
class Geometry {
  const Geometry({
    required this.ink,
    required this.highlightColor,
    required this.white,
    required this.paused,
    required this.paints,
    required this.foldColors,
    required this.ownFoldWhite,
    required this.swellSides,
    required this.swellEnds,
    required this.shapes,
    required this.gazeTravel,
    required this.eyes,
    required this.highlightCenter,
    required this.highlightR,
    required this.drawnEyes,
    required this.mouthY,
    required this.mouthWidth,
    required this.mouthBend,
    required this.mouths,
    required this.mouthDotY,
    required this.mouthDot,
    required this.mouthOpenRx,
    required this.mouthOpenRy,
    required this.mouthOpenThreshold,
    required this.mouthlessSize,
    required this.glassesR,
    required this.glassesWidth,
    required this.glassesHappyEyes,
    required this.browLeft,
    required this.browRight,
    required this.browWidth,
    required this.creaseInk,
    required this.bandFrom,
    required this.bandTo,
    required this.bandWhite,
    required this.spot,
    required this.spotR,
    required this.separation,
    required this.sleep,
  });

  final int ink;
  final int highlightColor;
  final int white;
  final int paused;

  /// By [FoldiePaint.index].
  final List<int> paints;

  /// By [FoldColor.index]; `own` is the paint mixed with white, so its entry is 0.
  final List<int> foldColors;
  final double ownFoldWhite;
  final double swellSides;
  final double swellEnds;

  /// By [FoldieShape.index].
  final List<BodyShape> shapes;

  /// How much further than the face the eyes travel at a gaze of 1.
  final Vec gazeTravel;

  /// By [FoldieEyes.index].
  final List<EyeDrawing> eyes;
  final Vec highlightCenter;
  final double highlightR;

  /// By [EyeShape.index]; `open` has none.
  final List<DrawnEyes?> drawnEyes;
  final double mouthY;
  final double mouthWidth;
  final double mouthBend;

  /// By [FoldieMouth.index].
  final List<MouthShape> mouths;
  final double mouthDotY;
  final Vec mouthDot;
  final Vec mouthOpenRx;
  final Vec mouthOpenRy;
  final double mouthOpenThreshold;
  final double mouthlessSize;
  final double glassesR;
  final double glassesWidth;
  final double glassesHappyEyes;
  final (BrowEnd, BrowEnd) browLeft;
  final (BrowEnd, BrowEnd) browRight;
  final double browWidth;
  final double creaseInk;
  final double bandFrom;
  final double bandTo;
  final double bandWhite;
  final Vec spot;
  final double spotR;
  final double separation;

  /// SVG path data and stroke width of each floating z.
  final List<(String, double)> sleep;
}
