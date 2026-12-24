import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/icon.dart';

/// STAND-IN for the shared plate. What is no bot has a neutral plate: the colour stays with them.
class Plate extends StatelessWidget {
  const Plate(this.pic, {this.color, super.key});
  static const double size = 36;
  final Pic pic;

  /// The theme's plate when null.
  final Color? color;

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: size,
    child: DecoratedBox(
      decoration: BoxDecoration(
        color: color ?? context.fold.color.plate,
        borderRadius: const BorderRadius.all(Radius.circular(10)),
      ),
      child: Center(child: PicIcon(pic, size: 21, stroke: 1.8)),
    ),
  );
}
