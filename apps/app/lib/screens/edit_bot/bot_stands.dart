import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/page_buttons.dart';
import '../../ui/press.dart';
import '../../ui/shared_width.dart';
import '../../words/words.dart';
import '../bot_folder/folder_trail.dart';

/// What stands in a bot's conversation while it does nothing, `BotStands.tsx`: over the field, that it is paused; in
/// the log, that its folder is gone, or that it gave no sign. The conversation mounts them.

/// Why nothing starts, over the field.
class Held extends StatelessWidget {
  const Held({required this.says, required this.onResume, super.key});
  final String says;

  /// Null: the owner cannot end it here.
  final VoidCallback? onResume;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final onResume = this.onResume;
    final words = Semantics(container: true, liveRegion: true, child: Text(says, style: TextStyles.hint));
    return DecoratedBox(
      decoration: BoxDecoration(
        color: talk.balloon,
        border: Border.all(color: talk.border),
        borderRadius: const BorderRadius.all(Radius.circular(16)),
      ),
      child: Padding(
        padding: onResume == null
            ? const EdgeInsets.symmetric(horizontal: 16, vertical: 13)
            : const EdgeInsets.fromLTRB(16, 9, 9, 9),
        child: onResume == null
            ? words
            : SharedWidth(
                gap: 12,
                lineGap: 6,
                children: [
                  Share(from: 170, child: words),
                  Share(
                    of: 0,
                    child: Press(
                      onPress: onResume,
                      color: talk.answer,
                      radius: const BorderRadius.all(Radius.circular(12)),
                      child: ConstrainedBox(
                        constraints: const BoxConstraints(minHeight: Sizes.touch),
                        child: Padding(
                          padding: const EdgeInsets.symmetric(horizontal: 16),
                          child: Center(
                            widthFactor: 1,
                            heightFactor: 1,
                            child: Text(
                              t.editBot.resume.name,
                              style: TextStyles.strong.copyWith(color: talk.answerText),
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
                ],
              ),
      ),
    );
  }
}

/// The folder of [bot] is not where it was.
class NoFolder extends StatelessWidget {
  const NoFolder({required this.bot, required this.path, required this.onChoose, super.key});
  final Bot bot;

  /// Null until the service says it.
  final FolderPath? path;

  /// Null where a bot cannot change its folder.
  final VoidCallback? onChoose;

  @override
  Widget build(BuildContext context) {
    final words = t.noFolder;
    final name = isolate(bot.name);
    return PaperCard(
      icon: Pic.folder,
      head: words.head,
      says: words.says(name),
      wrong: true,
      children: [
        Padding(
          padding: const EdgeInsets.only(top: 8),
          child: Text.rich(
            TextSpan(
              children: [
                TextSpan(text: '${words.was} '),
                if (path case final path?) ...[trailOf(context, path), const TextSpan(text: ' ')],
                TextSpan(text: words.gone),
              ],
            ),
            style: TextStyles.body,
          ),
        ),
        Padding(
          padding: const EdgeInsets.only(top: 8),
          child: Text(words.then(name), style: TextStyles.body),
        ),
        if (onChoose case final onChoose?)
          Padding(
            padding: const EdgeInsets.only(top: 12),
            child: MainButton(words.choose, onPress: onChoose),
          ),
      ],
    );
  }
}

/// [bot] was asked, and gave no sign for too long.
class Silent extends StatelessWidget {
  const Silent(this.bot, {super.key});
  final Bot bot;

  @override
  Widget build(BuildContext context) {
    final words = t.silent;
    final name = isolate(bot.name);
    return PaperCard(
      icon: Pic.clock,
      head: words.head,
      says: words.says(name),
      children: [
        Padding(
          padding: const EdgeInsets.only(top: 8),
          child: Text(words.why, style: TextStyles.body),
        ),
        for (final (i, step) in words.steps(name).indexed)
          Padding(
            padding: EdgeInsets.only(top: i == 0 ? 10 : 5),
            child: MergeSemantics(
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.baseline,
                textBaseline: TextBaseline.alphabetic,
                children: [
                  ConstrainedBox(
                    constraints: const BoxConstraints(minWidth: 21),
                    child: Text(
                      '${i + 1}.\u00a0',
                      style: TextStyles.body.copyWith(fontWeight: FontWeight.w600),
                      textAlign: TextAlign.end,
                    ),
                  ),
                  Expanded(child: Text(step, style: TextStyles.body)),
                ],
              ),
            ),
          ),
      ],
    );
  }
}
