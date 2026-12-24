import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/answer.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/plate.dart';
import '../../ui/said.dart';
import '../../ui/shared_width.dart';
import '../../ui/still.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import 'facts.dart';
import 'removing.dart';

/// After a removal: who had come in by the one that left, for the owner to remove or to keep.
class AfterCard extends StatelessWidget {
  const AfterCard({
    required this.gone,
    required this.left,
    required this.focused,
    required this.removing,
    required this.onRemove,
    required this.onKeep,
    super.key,
  });

  final List<String> gone;
  final List<LeftBehind> left;
  final bool focused;
  final Removing removing;
  final void Function(DeviceFactsOf device) onRemove;
  final VoidCallback onKeep;

  @override
  Widget build(BuildContext context) {
    final words = t.devices.after;
    final first = isolate(gone.first);
    final only = gone.length == 1 ? first : null;
    final talk = context.talk;
    return PaperCard(
      icon: Pic.check,
      head: words.head(gone.length, first),
      says: words.cameBy(left.length, only),
      focused: focused,
      children: [
        const SizedBox(height: 8),
        Text(words.hint(left.length)),
        const SizedBox(height: 10),
        for (final (i, each) in left.indexed)
          DecoratedBox(
            key: ValueKey(each.clientId),
            decoration: BoxDecoration(
              border: i == 0 ? null : Border(top: BorderSide(color: talk.border)),
            ),
            child: _Left(each, isByOne: only != null, removing: removing, onRemove: onRemove),
          ),
        const SizedBox(height: 6),
        Select(
          // Who the owner keeps is what the button is about, by name too.
          (state) => left.map((each) => '${each.clientId.value} ${factsOf(state)[each.clientId]?.name}').join('\n'),
          builder: (context, about, _) => Answers(
            children: [
              StillPress(
                about: about,
                onPress: onKeep,
                radius: AnswerFace.radius,
                child: AnswerFace(
                  child: Text(
                    words.keep(left.length),
                    style: AnswerFace.text.copyWith(color: talk.answerText),
                    textAlign: TextAlign.center,
                  ),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

class _Left extends StatelessWidget {
  const _Left(this.left, {required this.isByOne, required this.removing, required this.onRemove});
  final LeftBehind left;

  /// The head of the card says by whom.
  final bool isByOne;
  final Removing removing;
  final void Function(DeviceFactsOf device) onRemove;

  @override
  Widget build(BuildContext context) => Select(
    (state) => (
      factsOf(state)[left.clientId],
      switch (state.removals[left.clientId]) {
        Failed(:final reason) => reason,
        _ => null,
      },
    ),
    builder: (context, value, _) {
      final (device, why) = value;
      if (device == null) return const SizedBox.shrink();
      final talk = context.talk;
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: 11),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            // With little room beside the name, as in a large font, its buttons go under it.
            SharedWidth(
              gap: 11,
              lineGap: 8,
              children: [
                Share(
                  of: 0,
                  child: Align(
                    alignment: Alignment.topCenter,
                    child: Padding(padding: const EdgeInsets.only(top: 4), child: Plate(picOf(device.name))),
                  ),
                ),
                Share(
                  from: MediaQuery.textScalerOf(context).scale(80),
                  of: 1000,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Said(device.name, style: TextStyles.strong),
                      Now(
                        (context, now) => Text(
                          '${isByOne ? t.devices.cameIn(cameIn(device.addedAt, now)) : t.devices.by(isolate(left.by), dayAdded(device.addedAt, now))}, ${seenAs(device.lastSeenAt, now)}',
                          style: TextStyles.hint.copyWith(color: talk.support),
                        ),
                      ),
                    ],
                  ),
                ),
                Align(
                  alignment: Alignment.topCenter,
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(minWidth: 104),
                    child: RemoveButton(
                      clientId: device.clientId,
                      about: '${device.clientId.value} ${device.name} ${left.by} ${device.letIn}',
                      removing: removing,
                      onRemove: () => onRemove(device),
                      says: t.devices.remove,
                      asks: t.devices.confirmShort,
                      name: device.name,
                      height: Sizes.touch,
                      color: talk.answer,
                    ),
                  ),
                ),
              ],
            ),
            if (why != null)
              Padding(
                padding: const EdgeInsets.only(top: 6, left: 47),
                child: Trouble(t.devices.nothingRemoved(whyNot(why))),
              ),
          ],
        ),
      );
    },
  );
}
