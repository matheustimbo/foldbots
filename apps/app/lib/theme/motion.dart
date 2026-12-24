import 'package:flutter/widgets.dart';

/// What moves, and for how long. All of it stops when the device asks for less motion: [Motion.of].
abstract final class Motion {
  /// A page that comes over the list, on a phone.
  static const Duration page = Duration(milliseconds: 220);
  static const Cubic pageCurve = Cubic(0.2, 0.8, 0.3, 1);

  /// A menu that comes from the foot of a phone.
  static const Duration menu = Duration(milliseconds: 200);

  /// The list going to the start of a group.
  static const Duration scroll = Duration(milliseconds: 300);
  static const Curve scrollCurve = Curves.easeInOut;

  /// The device asks for less motion: Android and the web for no animations, iOS for reduced motion.
  static bool isReduced(BuildContext context) =>
      MediaQuery.disableAnimationsOf(context) || MediaQuery.reduceMotionOf(context);

  /// [duration], or none when the device asks for less motion.
  static Duration of(BuildContext context, Duration duration) => isReduced(context) ? Duration.zero : duration;
}
