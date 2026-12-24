import 'package:flutter/widgets.dart';

import '../routes/route.dart';
import 'add_device/add_device_screen.dart' deferred as add_device;
import 'bot_face/bot_face_screen.dart' deferred as bot_face;
import 'bot_folder/bot_folder_screen.dart' deferred as bot_folder;
import 'channel/channel_screen.dart' deferred as channel;
import 'deferred.dart';
import 'devices/devices_screen.dart' deferred as devices;
import 'edit_bot/edit_bot_screen.dart' deferred as edit_bot;
import 'look/look_screen.dart' deferred as look;
import 'new_bot/new_bot_screen.dart' deferred as new_bot;
import 'not_mine/not_mine_screen.dart' deferred as not_mine;
import 'talk/talk_screen.dart';

/// The one table of screens: the page of each route, or null for the two that stand where the list does.
/// A route with no line here does not compile.
///
/// The list and a conversation are in the first load. Every other screen is a part of its own, which the
/// web fetches when it is first opened.
Widget? pageOf(AppRoute route) => switch (route) {
  FixedRoute.home || FixedRoute.settings => null,
  TalkRoute(:final channelId) => TalkScreen(channelId),
  FixedRoute.devices => Deferred(devices.loadLibrary, () => devices.DevicesScreen()),
  FixedRoute.addDevice => Deferred(add_device.loadLibrary, () => add_device.AddDeviceScreen()),
  FixedRoute.look => Deferred(look.loadLibrary, () => look.LookScreen()),
  FixedRoute.newBot => Deferred(new_bot.loadLibrary, () => new_bot.NewBotScreen()),
  FixedRoute.botFace => Deferred(bot_face.loadLibrary, () => bot_face.BotFaceScreen()),
  FixedRoute.botFolder => Deferred(bot_folder.loadLibrary, () => bot_folder.BotFolderScreen()),
  FixedRoute.notMine => Deferred(not_mine.loadLibrary, () => not_mine.NotMineScreen()),
  FixedRoute.newChannel => Deferred(channel.loadLibrary, () => channel.ChannelScreen()),
  EditChannelRoute(:final channelId) => Deferred(
    channel.loadLibrary,
    () => channel.ChannelScreen(channelId: channelId),
  ),
  EditBotRoute(part: EditPart.all) => Deferred(edit_bot.loadLibrary, () => edit_bot.EditBotScreen(route)),
  EditBotRoute(part: EditPart.face) => Deferred(bot_face.loadLibrary, () => bot_face.BotFaceScreen(editing: route)),
  EditBotRoute(part: EditPart.folder) => Deferred(
    bot_folder.loadLibrary,
    () => bot_folder.BotFolderScreen(editing: route),
  ),
};
