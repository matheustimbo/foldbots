import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import 'icon.dart';

/// The look of one of a few that stand side by side, or of a small act: words in a pill, in the colour of the page once
/// it is [taken].
class PillFace extends StatelessWidget {
  const PillFace(this.says, {this.taken = false, this.pic, this.sides = 15, this.least = Sizes.touch, super.key});
  final String says;
  final bool taken;
  final Pic? pic;

  /// The room beside the words.
  final double sides;

  /// How high it is at least.
  final double least;

  static const radius = BorderRadius.all(Radius.circular(Sizes.actionRadius));

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final talk = context.talk;
    final ink = taken ? talk.actionText : color.text;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: taken ? talk.action : color.wash,
        borderRadius: radius,
        border: Border.all(color: taken ? talk.action : color.edge),
      ),
      child: ConstrainedBox(
        constraints: BoxConstraints(minHeight: least),
        child: Padding(
          padding: EdgeInsets.symmetric(horizontal: sides, vertical: 6),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            mainAxisAlignment: MainAxisAlignment.center,
            spacing: 7,
            children: [
              if (pic case final pic?) PicIcon(pic, size: 18, color: ink),
              Flexible(
                child: Text(
                  says,
                  style: TextStyles.choice.copyWith(color: ink),
                  textAlign: TextAlign.center,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
