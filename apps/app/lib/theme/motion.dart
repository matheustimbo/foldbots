import 'dart:math';

import 'package:flutter/widgets.dart';

/// What moves, and for how long. All of it stops when the device asks for less motion: [Motion.of].
///
/// What the owner did is done by the state before anything moves, and never waits for it.
abstract final class Motion {
  /// How a thing comes in, unless its own name here says otherwise.
  static const Cubic reveal = Cubic(0.2, 0.82, 0.26, 1);

  /// A page that comes over the list from the side, on a phone.
  static const Duration page = Duration(milliseconds: 340);
  static const Cubic pageCurve = Cubic(0.23, 0.84, 0.28, 1);

  /// A conversation that opens out of its row, on a phone, and the rows around it, which part.
  static const Duration expand = Duration(milliseconds: 365);
  static const Cubic expandCurve = Cubic(0.23, 0.77, 0.21, 1);
  static const Duration part = Duration(milliseconds: 255);

  /// A face that goes from one place to another.
  static const Duration carry = Duration(milliseconds: 380);
  static const Duration carryBack = Duration(milliseconds: 340);
  static const Duration carryProfile = Duration(milliseconds: 355);
  static const Duration carryProfileBack = Duration(milliseconds: 310);
  static const Duration carryForm = Duration(milliseconds: 300);
  static const Cubic carryCurve = Cubic(0.3, 0.08, 0.19, 1);

  static const Duration profile = Duration(milliseconds: 175);

  /// A part of a page that comes from a little under its place, once the page is there.
  static const Duration rise = Duration(milliseconds: 270);

  /// A menu that opens from its button, and goes back to it.
  static const Duration menu = Duration(milliseconds: 280);
  static const Cubic menuCurve = Cubic(0.21, 0.66, 0.22, 1);
  static const Duration menuOut = Duration(milliseconds: 165);

  /// The drawer of the places, and the light that goes from one of its rows to another.
  static const Duration drawer = Duration(milliseconds: 300);
  static const Cubic drawerCurve = Cubic(0.2, 0.76, 0.2, 1);
  static const Duration drawerOut = Duration(milliseconds: 185);
  static const Duration rail = Duration(milliseconds: 325);
  static const Cubic railCurve = Cubic(0.25, 0.78, 0.28, 1.12);

  /// The field, as it gets a line more or less.
  static const Duration grow = Duration(milliseconds: 230);

  /// A message that leaves the field, the ones over it, and the arrow that sent it.
  static const Duration send = Duration(milliseconds: 330);
  static const Cubic sendCurve = Cubic(0.21, 0.68, 0.22, 1);
  static const Duration makeRoom = Duration(milliseconds: 245);
  static const Duration arrow = Duration(milliseconds: 290);

  /// A request that folds into its answer.
  static const Duration receipt = Duration(milliseconds: 360);

  /// A row that is elsewhere in the list now.
  static const Duration settle = Duration(milliseconds: 320);

  /// Rows that open under what was pressed.
  static const Duration unfold = Duration(milliseconds: 230);

  /// What a page has, as it comes beside another; and the folders, as one opens.
  static const Duration inner = Duration(milliseconds: 245);
  static const Duration folder = Duration(milliseconds: 215);

  /// The parts of a face: the line under the open tab, and the face that turns into another.
  static const Duration tab = Duration(milliseconds: 330);
  static const Cubic tabCurve = Cubic(0.3, 0.65, 0.24, 1);
  static const Duration morph = Duration(milliseconds: 350);

  /// Another theme, which comes from where it was chosen.
  static const Duration wave = Duration(milliseconds: 450);
  static const Cubic waveCurve = Cubic(0.32, 0.08, 0.22, 1);
  static const Duration bounce = Duration(milliseconds: 335);

  /// The list going to the start of a group.
  static const Duration scroll = Duration(milliseconds: 300);
  static const Curve scrollCurve = Curves.easeInOut;

  /// The device asks for less motion: Android and the web for no animations, iOS for reduced motion.
  static bool isReduced(BuildContext context) =>
      MediaQuery.disableAnimationsOf(context) || MediaQuery.reduceMotionOf(context);

  /// [duration], or none when the device asks for less motion.
  static Duration of(BuildContext context, Duration duration) => isReduced(context) ? Duration.zero : duration;
}

extension AsksForLess on State {
  /// What an observer does in `didChangeAccessibilityFeatures`: [stop], when the device asks for less motion now. The
  /// app reads that in the frame after it was told.
  void whenReduced(VoidCallback stop) => WidgetsBinding.instance
    ..addPostFrameCallback((_) {
      if (mounted && Motion.isReduced(context)) stop();
    })
    ..ensureVisualUpdate();
}

/// Values at given moments of a motion, from 0 to 1, with a straight line between each two.
double along(double at, List<(double, double)> stops) {
  for (var i = 1; i < stops.length; i++) {
    final (from, was) = stops[i - 1];
    final (to, is_) = stops[i];
    if (at <= to) return was + (is_ - was) * ((at - from) / (to - from)).clamp(0.0, 1.0);
  }
  return stops.last.$2;
}

/// A spring that passes its end once and comes back: how much of the way is done at [t], from 0 to 1. One, at the end.
double springAt(double t) => t >= 1 ? 1 : 1 - exp(-6.2 * t) * cos(6.6 * t);
