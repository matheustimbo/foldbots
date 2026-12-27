import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../theme/theme.dart';
import '../../ui/icon.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';
import '../../words/routines_pt_br.dart';
import '../../words/time.dart';
import '../routines/routine_facts.dart';
import 'boxes.dart';
import 'facts.dart';
import 'message_row.dart' show talkText;

/// What a routine asked of its bot: at the side of the owner, who wrote it once, in a line and not in their balloon, for
/// they did not write it now. Its name leads to the routine.
class RoutineBalloon extends StatelessWidget {
  const RoutineBalloon(this.message, {required this.writer, super.key});
  final Message message;
  final RoutineWrote writer;

  static const _radius = BorderRadius.only(
    topLeft: Radius.circular(Sizes.balloonRadius),
    topRight: Radius.circular(Sizes.balloonRadius),
    bottomLeft: Radius.circular(Sizes.balloonRadius),
    bottomRight: Radius.circular(Sizes.balloonCorner),
  );

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final RoutineWrote(:mark, :name, :opens, :bot) = writer;
    final head = ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Sizes.touch),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: 6,
        children: [
          PicIcon(Pic.clock, size: 16, color: color.brand),
          Flexible(
            child: Said(name, style: TextStyles.hintStrong.copyWith(color: color.brand)),
          ),
          if (opens != null) PicIcon(Pic.chevronRight, size: 13, color: color.brand),
        ],
      ),
    );
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Align(
        alignment: Alignment.centerRight,
        heightFactor: 1,
        child: PartOfWidth(
          part: 0.86,
          max: Sizes.ownMax,
          child: DecoratedBox(
            decoration: BoxDecoration(
              borderRadius: _radius,
              border: Border.all(color: color.edge),
            ),
            child: Padding(
              padding: const EdgeInsets.fromLTRB(14, 0, 14, 11),
              child: Semantics(
                container: true,
                explicitChildNodes: true,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (opens == null)
                      Semantics(label: routineWords.writtenBy(name), excludeSemantics: true, child: head)
                    else
                      Press(
                        onPress: () =>
                            RouterScope.of(context).go(RoutineRoute(opens), beside: context.shellWidth.beside),
                        label: routineWords.open(name),
                        radius: const BorderRadius.all(Radius.circular(8)),
                        focusOutside: true,
                        child: head,
                      ),
                    Said(message.text, style: talkText(context).copyWith(color: color.text)),
                    const SizedBox(height: 5),
                    Now((context, now) {
                      final late = mark?.lateWhy;
                      final clock = clockTime(message.sentAt);
                      return Text(
                        mark == null || late == null
                            ? clock
                            : '$clock · ${routineWords.wasDue(dueSays(mark.dueAt, message.sentAt, now), lateReason(late, bot ?? routineWords.theBot))}',
                        style: TextStyles.hint.copyWith(color: context.talk.support),
                      );
                    }),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
