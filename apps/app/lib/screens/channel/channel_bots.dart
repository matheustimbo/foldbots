import 'package:foldbots_client/foldbots_client.dart';

/// The bots of [botIds] that are in the space, in that order.
List<Bot> botsOf(ClientState state, List<BotId> botIds) => [for (final id in botIds) ?botById(state, id)];

/// Whether two lists of bots are the same where what a bot does is not said.
bool sameBots(List<Bot> a, List<Bot> b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (!sameBot(a[i], b[i])) return false;
  }
  return true;
}

/// They look the same, are called the same, and are both paused or both not: see [atRest].
bool sameBot(Bot a, Bot b) =>
    identical(a, b) ||
    a.botId == b.botId &&
        a.name == b.name &&
        a.job == b.job &&
        sameLook(a.look, b.look) &&
        atRest(a).activity == atRest(b).activity;

/// A bot that does nothing now, for where what it does is not said. One that is paused stays so: it may not answer.
Bot atRest(Bot bot) => bot.activity == BotActivityKnown.idle || bot.activity == BotActivityKnown.paused
    ? bot
    : Bot(botId: bot.botId, name: bot.name, role: '', look: bot.look, pinned: false, activity: BotActivityKnown.idle);
