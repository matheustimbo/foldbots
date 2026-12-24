import 'package:foldbots_client/foldbots_client.dart';

import '../../store/channels.dart';
import '../../store/groups.dart';
import '../../text/marks.dart';
import '../../text/names.dart';
import '../../words/words.dart';

/// What the list says of its rows, and which of them a search leaves.

/// The most of a message that a preview has: `PREVIEW_MAX` of the contract.
const _previewMax = 200;

/// The newest message as the row says it: who wrote it, when that is not the row's own bot. With none yet, [none].
/// [writer]: the bot that wrote it, in a channel.
String lastWords(MessagePreview? last, {required PersonId? owner, required Bot? writer, required String none}) {
  if (last == null) return none;
  switch (last.author) {
    case PersonAuthor(:final personId):
      return personId == owner ? t.home.you(last.text) : last.text;
    case BotAuthor():
      final words = shortWords(last.text, cut: last.text.runes.length >= _previewMax);
      return writer == null ? words : t.conversation.said(calledBy(writer), words);
    default:
      return last.text;
  }
}

/// A bot that ended what it did, and what it wrote is not read yet.
bool hasFinished(Bot? bot, Channel channel) => bot?.activity == BotActivityKnown.done && channel.unread > 0;

/// What a closed group has to say: whose rows are in it, or how many of them have news.
String insideOf(ClientState state, RowGroup group, List<HomeRowId> rows) {
  final bots = _botsOf(state);
  final channels = _channelsOf(state);
  String unread(Iterable<Channel> channels) {
    final sum = channels.fold(0, (sum, channel) => sum + channel.unread);
    return sum > 0 ? t.home.newCount(sum) : '';
  }

  final ofRows = [for (final row in rows) (bot: bots[row.botId], channel: channels[row.channelId])];
  final inRows = [for (final row in ofRows) ?row.channel];
  final names = {for (final (:bot, channel: _) in ofRows) ?bot?.botId: isolate(calledBy(bot!))}.values.toList();
  final finished = [
    for (final (:bot, :channel) in ofRows)
      if (channel != null && hasFinished(bot, channel)) channel,
  ];
  return [
    ...switch (group) {
      RowGroup.waiting => [namesOf(names)],
      RowGroup.working => [namesOf(names), unread(inRows)],
      RowGroup.talks => [
        if (finished.isNotEmpty) t.home.finishedCount(finished.length),
        unread(inRows.where((channel) => !finished.contains(channel))),
      ],
    },
  ].where((part) => part.isNotEmpty).join(', ');
}

/// What of a search counts: with no `@` or `#` at its start, and no matter the case.
String wantedIn(String? query) => (query ?? '').replaceFirst(RegExp('^[@#]'), '').trim().toLowerCase();

/// The rows whose bot or channel has [wanted] in its name.
HomeRows matching(ClientState state, HomeRows rows, String wanted) {
  final bots = _botsOf(state);
  final channels = _channelsOf(state);
  bool has(String? name) => name != null && name.toLowerCase().contains(wanted);
  List<HomeRowId> those(List<HomeRowId> rows) => [
    for (final row in rows)
      if (bots[row.botId] ?? _gone(state, row.botId) case final bot
          when has(bot?.job) || has(bot?.name) || has(channels[row.channelId]?.name))
        row,
  ];
  return HomeRows(waiting: those(rows.waiting), working: those(rows.working), talks: those(rows.talks));
}

Map<BotId, Bot> _botsOf(ClientState state) => {for (final bot in state.bots) bot.botId: bot};
Map<ChannelId, Channel> _channelsOf(ClientState state) => {
  for (final channel in state.channels) channel.channelId: channel,
};
Bot? _gone(ClientState state, BotId? botId) => botId == null ? null : writerIn(state, botId);
