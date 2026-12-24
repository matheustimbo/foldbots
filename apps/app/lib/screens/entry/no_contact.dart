import 'package:flutter/widgets.dart';

import '../../store/select.dart';
import '../../ui/answer.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../words/words.dart';

/// The device may be in: nothing answers it.
class NoContact extends StatelessWidget {
  const NoContact({super.key});

  @override
  Widget build(BuildContext context) {
    final words = t.entry.noContact;
    return PaperCard(
      focused: true,
      icon: Pic.network,
      head: words.head,
      aside: Row(mainAxisSize: MainAxisSize.min, spacing: 7, children: [const Dots.small(), Text(words.trying)]),
      says: words.says,
      children: [
        const SizedBox(height: 8),
        Text(words.hint),
        OnlyButton(AnswerButton(words.tryNow, strong: true, onPress: ClientScope.of(context).client.tryAgain)),
      ],
    );
  }
}

/// The one button of a letter.
class OnlyButton extends StatelessWidget {
  const OnlyButton(this.button, {super.key});
  final Widget button;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: 16),
    child: Answers(children: [button]),
  );
}
