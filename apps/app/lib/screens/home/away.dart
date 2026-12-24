import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/confirm.dart';
import '../../ui/icon.dart';
import '../../ui/notice.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/words.dart';

/// What happened while the owner was away, until they dismiss it. No device shows it again then, so it asks first:
/// beside the cross, where its own text was.
class AwayStrip extends StatelessWidget {
  const AwayStrip({required this.onDismissed, super.key});
  final VoidCallback onDismissed;

  @override
  Widget build(BuildContext context) => Select(
    (state) => switch (state.away) {
      AwayNotice(dismissed: false) && final away => away,
      _ => null,
    },
    builder: (context, away, _) => away == null ? const SizedBox.shrink() : _notice(context, away),
  );

  Widget _notice(BuildContext context, AwayNotice away) {
    final color = context.fold.color;
    Widget says(String strong, String rest, {required bool shown, bool asks = false}) => Visibility.maintain(
      visible: shown,
      child: Text.rich(
        TextSpan(
          text: '$strong ',
          style: TextStyles.hintStrong,
          children: [TextSpan(text: rest, style: TextStyles.hint)],
        ),
        style: TextStyle(color: asks ? color.stoppedTalk : color.hintStrong),
      ),
    );
    return NoticeSheet(
      padding: const EdgeInsets.fromLTRB(12, 2, 0, 2),
      child: Confirm.custom(
        of: '${away.since.value} ${awayText(away)}',
        says: t.away.dismiss,
        does: t.confirm.awayDoes,
        onConfirm: () {
          ClientScope.of(context).client.dismissAway();
          onDismissed();
        },
        builder: (context, asking, control) => Row(
          children: [
            Expanded(
              child: Padding(
                padding: const EdgeInsets.symmetric(vertical: 6),
                // Both have their room from the start: nothing moves when it asks.
                child: Stack(
                  alignment: AlignmentDirectional.centerStart,
                  children: [
                    Semantics(
                      container: true,
                      liveRegion: true,
                      child: Now(
                        (context, now) =>
                            says(t.away.since(shortTime(away.since, now)), awayText(away), shown: !asking.isAsking),
                      ),
                    ),
                    ExcludeSemantics(
                      child: says(
                        t.confirm.asks(t.away.dismiss),
                        t.confirm.awayDoes,
                        shown: asking.isAsking,
                        asks: true,
                      ),
                    ),
                  ],
                ),
              ),
            ),
            control(
              const SizedBox.square(
                dimension: Sizes.touch,
                child: Center(child: PicIcon(Pic.close, size: 18)),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
