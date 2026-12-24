import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/icon.dart';

/// Stand-in for a shared one, as `Plate` of the React app's `Settings.tsx`: an icon on a ground of its own, at the start
/// of a row.
class Plate extends StatelessWidget {
  const Plate(this.pic, {this.goes = false, super.key});
  final Pic pic;

  /// What it stands for is about to leave.
  final bool goes;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: color.plate,
        borderRadius: const BorderRadius.all(Radius.circular(10)),
        border: goes ? Border.all(color: color.stoppedTalk, width: 1.5) : null,
      ),
      child: SizedBox.square(
        dimension: 36,
        child: Center(
          child: PicIcon(pic, size: 21, stroke: 1.8, color: goes ? color.stoppedTalk : context.talk.answerText),
        ),
      ),
    );
  }
}
