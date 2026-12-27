import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/folded.dart';
import '../../ui/icon.dart';
import '../../ui/press.dart';
import '../../ui/rows.dart';

/// How a task is, and what the owner can do about it.
class StateBox extends StatelessWidget {
  const StateBox({
    required this.pic,
    required this.head,
    required this.says,
    this.ink,
    this.act,
    this.onAct,
    this.isFolded = false,
    super.key,
  });
  final Pic pic;
  final String head;
  final String says;

  /// Of the picture.
  final Color? ink;

  /// Both, or no button.
  final String? act;
  final VoidCallback? onAct;

  /// It waits for the owner, as a letter does.
  final bool isFolded;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final support = context.talk.support;
    final inside = Padding(
      padding: EdgeInsets.fromLTRB(15, 15, 15, act == null || onAct == null ? 15 : 6),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: 13,
        children: [
          PicIcon(pic, size: 23, stroke: 1.75, color: ink ?? support),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Semantics(
                  container: true,
                  liveRegion: true,
                  child: Padding(
                    padding: EdgeInsets.only(right: isFolded ? 12 : 0),
                    child: Text(head, style: TextStyles.strong.copyWith(color: color.text)),
                  ),
                ),
                const SizedBox(height: 4),
                Text(
                  says,
                  style: TextStyles.choice.copyWith(color: support, fontWeight: FontWeight.w400, height: 1.5),
                ),
                if ((act, onAct) case (final act?, final onAct?)) BoxAct(act, onPress: onAct),
              ],
            ),
          ),
        ],
      ),
    );
    return isFolded ? Folded(color: color.wash, radius: Sizes.sheetRadius, child: inside) : WashBox(child: inside);
  }
}

/// The button of a [StateBox].
class BoxAct extends StatelessWidget {
  const BoxAct(this.says, {required this.onPress, super.key});
  final String says;
  final VoidCallback onPress;

  @override
  Widget build(BuildContext context) => Press(
    onPress: onPress,
    focusOutside: true,
    radius: const BorderRadius.all(Radius.circular(8)),
    child: ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Sizes.touch),
      child: Align(
        alignment: AlignmentDirectional.centerStart,
        widthFactor: 1,
        heightFactor: 1,
        child: Text(
          says,
          style: TextStyles.choice.copyWith(color: context.fold.color.brand, fontWeight: FontWeight.w600),
        ),
      ),
    ),
  );
}
