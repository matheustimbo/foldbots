import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/card.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/words.dart';

/// Whether [bot] is shown at work under the last message. Waiting for the owner is not work, what was last heard of a
/// bot that cannot be reached may be old, and an answer that is coming in shows the work by itself, in its balloon.
bool showsAtWork(ClientState state, Bot bot, Message? last) =>
    state.status == ConnectionStatus.live &&
    !state.computerAway &&
    bot.paused != true &&
    bot.trouble == null &&
    isAtWork(bot) &&
    bot.activity != BotActivityKnown.awaitingApproval &&
    bot.activity != BotActivityKnown.asking &&
    !(last?.author is BotAuthor && last?.state == MessageStateKnown.writing);

/// "há 2 min" within the hour, "desde 07:44" after it, and nothing in the first minute.
String? _waited(Timestamp at, DateTime now) {
  final date = DateTime.tryParse(at.value);
  final minutes = date == null ? 0 : now.difference(date).inMinutes;
  if (minutes >= 60) return t.time.since(shortTime(at, now));
  return minutes >= 1 ? t.time.minutesAgo(minutes) : null;
}

/// What a bot does, and since how long the owner waits. The face at the top says the first alone, and is easy to miss.
class AtWork extends StatelessWidget {
  const AtWork(this.bot, {required this.since, super.key});
  final Bot bot;

  /// When what the bot works on was said. Null: nothing to count from.
  final Timestamp? since;

  @override
  Widget build(BuildContext context) {
    final style = TextStyles.hint.copyWith(color: context.talk.support);
    return Semantics(
      container: true,
      child: Wrap(
        crossAxisAlignment: WrapCrossAlignment.center,
        spacing: 8,
        children: [
          Avatar(bot, size: 34),
          Text(activityText(bot.activity), style: style),
          const Dots.small(),
          if (since case final since?)
            Now((context, now) {
              final waited = _waited(since, now);
              return waited == null ? const SizedBox.shrink() : Text('· $waited', style: style);
            }),
        ],
      ),
    );
  }
}
