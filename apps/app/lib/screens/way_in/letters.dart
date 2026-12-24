import 'package:flutter/widgets.dart';

import '../../ui/answer.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../words/native_pt_br.dart';
import '../../words/words.dart';
import '../entry/no_contact.dart';

/// One letter under the other.
class Letters extends StatelessWidget {
  const Letters(this.children, {super.key});
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    mainAxisSize: MainAxisSize.min,
    spacing: 16,
    children: children,
  );
}

/// The safe place is there and did not open.
class ShutLetter extends StatelessWidget {
  const ShutLetter({required this.onTryAgain, super.key});
  final VoidCallback onTryAgain;

  @override
  Widget build(BuildContext context) => PaperCard(
    focused: true,
    icon: Pic.stop,
    head: nativeWords.shutHead,
    says: nativeWords.shutSays,
    children: [
      const SizedBox(height: 8),
      Text(nativeWords.shutHint),
      OnlyButton(AnswerButton(t.entry.tryAgain, strong: true, onPress: onTryAgain)),
    ],
  );
}

/// There is no safe place. [onTryAgain]: this device was in, with one that is not there now. [onGoOn]: the letter is all
/// there is on the page, and the app comes after it.
class NoPlaceLetter extends StatelessWidget {
  const NoPlaceLetter({required this.isLinux, this.onTryAgain, this.onGoOn, super.key});
  final bool isLinux;
  final VoidCallback? onTryAgain;
  final VoidCallback? onGoOn;

  @override
  Widget build(BuildContext context) => PaperCard(
    focused: onGoOn != null,
    icon: Pic.stop,
    head: nativeWords.noPlaceHead,
    says: nativeWords.noPlaceSays,
    children: [
      const SizedBox(height: 8),
      Text([nativeWords.noPlaceHint, if (isLinux) nativeWords.noKeyring].join(' ')),
      if (onTryAgain case final onTryAgain?) OnlyButton(AnswerButton(t.entry.tryAgain, onPress: onTryAgain)),
      if (onGoOn case final onGoOn?) OnlyButton(AnswerButton(nativeWords.goOn, strong: true, onPress: onGoOn)),
    ],
  );
}

/// The link let this device in, and it could not keep what the link gave.
class NotKeptLetter extends StatelessWidget {
  const NotKeptLetter({super.key});

  @override
  Widget build(BuildContext context) => PaperCard(
    focused: true,
    icon: Pic.stop,
    head: t.entry.refusedNotKept.head,
    says: nativeWords.notKeptSays,
    children: [const SizedBox(height: 8), Text(nativeWords.notKeptHint)],
  );
}
