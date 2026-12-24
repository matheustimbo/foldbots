import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../channel/channel_arrived.dart';

/// THE SEAM: what a conversation shows and the folders of other pages draw. When and where each stands is the
/// conversation's, and so is what they are given. A null shows nothing. To join them, each body here becomes the widget
/// that its line names.
abstract final class TalkSeams {
  /// `ChannelArrived` of `screens/channel/channel_arrived.dart`: a channel with nothing said yet.
  static Widget? channelArrived({required Channel channel}) => ChannelArrived(channel);

  /// `Arrived` of `screens/new_bot/first_bot.dart`: a bot with nothing said yet. Its `folder` is
  /// `BotPages.of(context).arrived[bot.botId]`. [text]: what is in the field. [onTake]: the owner takes one of the first requests, and it goes to the field.
  static Widget? arrived({
    required Bot bot,
    required bool isFirst,
    required String text,
    required void Function(String request) onTake,
  }) => null;

  /// `Held` of `screens/edit_bot/bot_stands.dart`: over the field, why what the owner writes waits. [onResume]:
  /// null when the bot is not paused.
  static Widget? held({required String says, required VoidCallback? onResume}) => null;

  /// `NoFolder` of the same file: the folder of the bot is gone. [onChoose]: null when it cannot be changed here.
  static Widget? noFolder({required Bot bot, required FolderPath? path, required VoidCallback? onChoose}) => null;

  /// `Silent` of the same file: it did not answer for two minutes.
  static Widget? silent({required Bot bot}) => null;

  /// `openBotEdit` of `screens/edit_bot/bot_pages.dart`: the page that edits the bot. [folder]: with the row of its
  /// folder open, which is `EditFold.folder`.
  static void editBot(BuildContext context, BotId botId, {required ChannelId back, bool folder = false}) =>
      RouterScope.of(context).go(EditBotRoute(EditPart.all, botId, back: back), beside: context.shellWidth.beside);
}
