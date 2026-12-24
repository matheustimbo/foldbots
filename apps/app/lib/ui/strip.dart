import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import 'folded.dart';
import 'shared_width.dart';
import 'still.dart';

/// A strip over the list, or over a conversation that has the whole screen: what another device did, until the owner
/// says that they know it. An answer to it leaves every device, so its buttons are [StillPress]es about [about].
class Strip extends StatelessWidget {
  const Strip({
    required this.label,
    required this.about,
    required this.says,
    required this.under,
    required this.answers,
    this.face,
    this.behind,
    this.long = false,
    super.key,
  });

  /// What it is, read aloud.
  final String label;

  /// Changes with what it is about.
  final String about;
  final String says;
  final String under;
  final Widget? face;
  final List<({String says, VoidCallback onPress})> answers;

  /// Its sentence is long: on a phone its answers go under it.
  final bool long;

  /// More of the same, below.
  final Widget? behind;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final talk = context.talk;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: label,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(10, 10, 10, 2),
        child: Folded(
          color: talk.balloon,
          line: talk.border,
          flap: SignColors.question,
          fold: 14,
          radius: 14,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(14, 9, 10, 9),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: 8,
              children: [
                SharedWidth(
                  gap: 10,
                  lineGap: 8,
                  children: [
                    Share(
                      from: long ? 230 : 150,
                      of: 1000,
                      child: Row(
                        spacing: 10,
                        children: [
                          ?face,
                          Expanded(
                            child: Column(
                              mainAxisAlignment: MainAxisAlignment.center,
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Text(says, style: TextStyles.strong),
                                Text(under, style: TextStyles.strip.copyWith(color: color.hint)),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                    SharedWidth(
                      gap: 6,
                      children: [
                        for (final answer in answers)
                          StillPress(
                            about: about,
                            onPress: answer.onPress,
                            color: color.plate,
                            radius: const BorderRadius.all(Radius.circular(12)),
                            child: ConstrainedBox(
                              constraints: const BoxConstraints(minHeight: Sizes.touch),
                              child: Padding(
                                padding: const EdgeInsets.symmetric(horizontal: 12),
                                child: Center(
                                  widthFactor: 1,
                                  heightFactor: 1,
                                  child: Text(
                                    answer.says,
                                    textAlign: TextAlign.center,
                                    style: TextStyles.hintStrong.copyWith(color: talk.answerText),
                                  ),
                                ),
                              ),
                            ),
                          ),
                      ],
                    ),
                  ],
                ),
                ?behind,
              ],
            ),
          ),
        ),
      ),
    );
  }
}
