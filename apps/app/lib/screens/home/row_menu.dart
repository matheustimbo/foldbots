import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/icon.dart';
import '../../ui/menu.dart';
import '../../ui/rows.dart';
import '../../ui/said.dart';
import '../../words/words.dart';
import 'home_list.dart';

/// Whether the row of [channel] has a menu: there is something to do about its bot, other than to open its conversation.
bool hasMenu(ClientState state, Channel channel) {
  final bot = directBot(state, channel);
  if (bot == null) return false;
  return removedIn(state, channel.channelId) == null ? hasRowMenu(state, bot) : offers(state, AbilityKnown.removeBots);
}

/// Opens the menu of the row of [bot]'s conversation. It starts under the name, and over the row's own foot.
void openRowMenu(
  BuildContext context,
  HomeListState list, {
  required FocusNode row,
  required Bot bot,
  required ChannelId channelId,
}) => MenuLayer.of(context)
    .open(opener: row, label: spokenName(bot), at: const Offset(70, -8), rows: (_) => _RowMenu(list, bot, channelId));

class _RowMenu extends StatelessWidget {
  const _RowMenu(this.list, this.was, this.channelId);
  final HomeListState list;

  /// The bot as it was when the menu opened.
  final Bot was;
  final ChannelId channelId;

  @override
  Widget build(BuildContext context) => Select(
    (state) {
      final bot = botById(state, was.botId);
      return (bot: bot ?? was, edits: bot != null && hasEditPage(state, bot), pauses: bot != null && mayPause(state));
    },
    builder: (context, has, _) {
      final menu = MenuLayer.of(context);
      final bot = has.bot;
      final isPaused = bot.paused == true;
      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(12, 6, 12, 10),
            child: Row(
              spacing: 10,
              children: [
                Avatar(bot, size: Sizes.rowBot),
                Expanded(child: Said.bot(bot, style: TextStyles.strong, lines: 1)),
              ],
            ),
          ),
          SheetRows.bare(
            children: [
              MenuRow(
                icon: Pic.talk,
                name: t.rowMenu.open,
                onPress: () {
                  menu.leave();
                  list.open(channelId);
                },
              ),
              if (has.edits)
                MenuRow(
                  icon: Pic.pencil,
                  name: t.rowMenu.edit,
                  onPress: () {
                    menu.leave();
                    list.edit(bot.botId, channelId);
                  },
                ),
              if (has.pauses)
                MenuRow(
                  icon: isPaused ? Pic.play : Pic.pause,
                  name: isPaused ? t.editBot.resume.name : t.editBot.pause.name,
                  says: !isPaused && isAtWork(bot) ? t.editBot.pause.atWork : null,
                  onPress: () {
                    menu.close();
                    ClientScope.of(context).client.setPaused(bot.botId, paused: !isPaused);
                  },
                ),
            ],
          ),
        ],
      );
    },
  );
}
