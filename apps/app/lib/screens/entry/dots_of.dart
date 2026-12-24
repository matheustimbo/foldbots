import 'package:flutter/widgets.dart';

import '../../ui/card.dart';

/// STAND-IN for a colour and a size in [Dots] itself, which takes neither. `scale` 5/7 has the dots of 5 of `.trying`.
class DotsOf extends StatelessWidget {
  const DotsOf({this.color, this.scale = 1, super.key});
  final Color? color;
  final double scale;

  @override
  Widget build(BuildContext context) {
    const dots = Dots();
    return SizedBox(
      width: 31 * scale,
      height: 22 * scale,
      child: FittedBox(
        child: switch (color) {
          null => dots,
          final color => ColorFiltered(colorFilter: ColorFilter.mode(color, BlendMode.srcIn), child: dots),
        },
      ),
    );
  }
}
