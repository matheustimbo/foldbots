import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/channel_faces.dart';
import '../../ui/said.dart';
import '../../words/words.dart';
import 'channel_bots.dart';

/// A channel where nothing was said yet: who reads what the owner writes. For the conversation.
class ChannelArrived extends StatelessWidget {
  const ChannelArrived(this.channel, {super.key});
  final Channel channel;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    return ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 440),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 20),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            ChannelFaces(channel.botIds, around: talk.background),
            const SizedBox(height: 10),
            Said(t.channel.named(channel.name ?? ''), style: TextStyles.title),
            const SizedBox(height: 6),
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 330),
              child: Select(
                (state) => botsOf(state, channel.botIds),
                same: sameBots,
                builder: (context, bots, _) => Text(
                  t.channelPage.reads(t.newBot.list([for (final bot in bots) isolate(bot.name)]), bots.length),
                  textAlign: TextAlign.center,
                  style: TextStyles.body.copyWith(color: talk.support),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
