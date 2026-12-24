import 'package:flutter/widgets.dart';

/// What moves, and for how long. All of it stops when the device asks for less motion: [Motion.of].
abstract final class Motion {
  /// A page that comes over the list, on a phone.
  static const Duration page = Duration(milliseconds: 220);
  static const Cubic pageCurve = Cubic(0.2, 0.8, 0.3, 1);

  /// The list going to the start of a group.
  static const Duration scroll = Duration(milliseconds: 300);
  static const Curve scrollCurve = Curves.easeInOut;

  /// [duration], or none when the device asks for less motion.
  static Duration of(BuildContext context, Duration duration) =>
      MediaQuery.disableAnimationsOf(context) ? Duration.zero : duration;
}
