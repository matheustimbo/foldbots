import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/said.dart';
import '../../words/words.dart';

/// The bots of [botIds] that are in the space, in that order.
List<Bot> botsOf(ClientState state, List<BotId> botIds) => [for (final id in botIds) ?botById(state, id)];

/// Whether two lists of bots look the same and are called the same. What a bot does now is not among it.
bool sameBots(List<Bot> a, List<Bot> b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (!sameBot(a[i], b[i])) return false;
  }
  return true;
}

bool sameBot(Bot a, Bot b) =>
    identical(a, b) || a.botId == b.botId && a.name == b.name && a.job == b.job && sameLook(a.look, b.look);

/// A bot that does nothing now, for where what it does is not said. One that is paused may stay so.
Bot atRest(Bot bot, {bool showsPause = true}) =>
    bot.activity == BotActivityKnown.idle || showsPause && bot.activity == BotActivityKnown.paused
    ? bot
    : Bot(botId: bot.botId, name: bot.name, role: '', look: bot.look, pinned: false, activity: BotActivityKnown.idle);

/// A channel by the faces of its bots, in the box of one face: `ChannelFaces.tsx`. The words beside it say who they are.
class ChannelFaces extends StatelessWidget {
  const ChannelFaces(this.botIds, {this.around, super.key});
  final List<BotId> botIds;

  /// The colour behind it, which keeps two faces apart where one is over the other. Null: that of a sheet.
  final Color? around;

  /// Up to four faces fit. Past them, three and how many more.
  static const _fit = 4;
  static const _box = Sizes.rowFace;
  static const _small = 22.0;
  static const _far = _box - _small;

  static double _sizeFor(int faces) => switch (faces) {
    1 => 36,
    2 => 28,
    _ => _small,
  };

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
    child: SizedBox.square(
      dimension: _box,
      child: Select(
        (state) => botsOf(state, botIds),
        same: sameBots,
        builder: (context, bots, _) {
          if (bots.isEmpty) return const Center(child: Text('#', style: TextStyles.title));
          final shown = bots.length > _fit ? bots.sublist(0, _fit - 1) : bots;
          final size = _sizeFor(shown.length);
          final color = context.fold.color;
          return Stack(
            children: [
              for (final (i, bot) in shown.indexed)
                Positioned(
                  left: _left(i, bots.length),
                  top: _top(i, bots.length),
                  child: Avatar.still(
                    atRest(bot, showsPause: false),
                    key: ValueKey(bot.botId),
                    size: size,
                    outline: bots.length == 2 && i == 1 ? around ?? color.sheet : null,
                  ),
                ),
              if (bots.length > _fit)
                Positioned(
                  left: _far,
                  top: _far,
                  child: Container(
                    width: _small,
                    height: _small,
                    alignment: Alignment.center,
                    decoration: BoxDecoration(color: color.hover, shape: BoxShape.circle),
                    child: Text(
                      '+${bots.length - shown.length}',
                      // Drawn with the faces, so it keeps their scale. The words beside them say how many.
                      textScaler: TextScaler.noScaling,
                      softWrap: false,
                      style: TextStyles.clock.copyWith(color: color.text, fontWeight: FontWeight.w600),
                    ),
                  ),
                ),
            ],
          );
        },
      ),
    ),
  );

  // One in the middle, two one over the other, three as a pyramid, and four in the corners.
  static double _left(int i, int n) => switch (n) {
    1 => 5,
    2 => 16.0 * i,
    3 => const [_far / 2, 0.0, _far][i],
    _ => i.isEven ? 0 : _far,
  };
  static double _top(int i, int n) => switch (n) {
    1 => 5,
    2 => 16.0 * i,
    3 => i == 0 ? 0 : _far,
    _ => i < 2 ? 0 : _far,
  };
}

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
