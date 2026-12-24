import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import 'icon.dart';

/// The picture of what is no bot, on a neutral ground: the colour stays with them.
class Plate extends StatelessWidget {
  const Plate(this.pic, {this.ground, this.color, this.leaving = false, super.key});
  final Pic pic;

  /// Null: the plate's own.
  final Color? ground;

  /// Of the picture. Null: as on a page.
  final Color? color;

  /// What it stands for is about to go.
  final bool leaving;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: ground ?? color.plate,
        borderRadius: const BorderRadius.all(Radius.circular(10)),
        border: leaving ? Border.all(color: color.stoppedTalk, width: 1.5) : null,
      ),
      child: SizedBox.square(
        dimension: 36,
        child: Center(
          child: PicIcon(
            pic,
            size: 21,
            stroke: 1.8,
            color: leaving ? color.stoppedTalk : this.color ?? context.talk.answerText,
          ),
        ),
      ),
    );
  }
}
