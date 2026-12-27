import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../text/names.dart';
import '../../ui/menu.dart';
import '../table.dart';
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
    .open(opener: row, label: spokenName(bot), at: const Offset(70, -8), rows: (_) => rowMenu(list, bot, channelId));
