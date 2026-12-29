import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../routes/route.dart';
import '../routes/router.dart';
import '../shell/empty_side.dart' deferred as empty_side;
import '../shell/layout.dart';
import '../shell/menus.dart' deferred as menus;
import '../shell/notices.dart' deferred as notices;
import '../shell/places.dart';
import '../shell/spine.dart';
import '../store/select.dart';
import '../theme/theme.dart';
import '../ui/icon.dart';
import '../ui/round_button.dart';
import '../words/tasks_pt_br.dart';
import '../words/words.dart';
import 'add_device/add_device_screen.dart' deferred as add_device;
import 'bot_face/bot_face_screen.dart' deferred as bot_face;
import 'bot_folder/bot_folder_screen.dart' deferred as bot_folder;
import 'channel/channel_screen.dart' deferred as channel;
import 'deferred.dart';
import 'devices/devices_screen.dart' deferred as devices;
import 'edit_bot/edit_bot_screen.dart' deferred as edit_bot;
import 'entry/naming.dart' deferred as naming;
import 'entry/refused.dart' deferred as refused;
import 'home/home_list.dart' show HomeListState;
import 'home/search_field.dart' deferred as search;
import 'look/look_screen.dart' deferred as look;
import 'new_bot/first_bot.dart' deferred as first_bot;
import 'new_bot/new_bot_screen.dart' deferred as new_bot;
import 'not_mine/not_mine_screen.dart' deferred as not_mine;
import 'panel/panel_screen.dart' deferred as panel;
import 'routines/routine_form.dart' deferred as routine_form;
import 'routines/routine_screen.dart' deferred as routine;
import 'routines/routine_watch.dart' deferred as routine_watch;
import 'routines/routines_screen.dart' deferred as routines;
import 'settings/settings_screen.dart' deferred as settings;
import 'talk/talk_screen.dart' deferred as talk;
import 'tasks/task_screen.dart' deferred as task;
import 'tasks/tasks_screen.dart' deferred as tasks;
import 'update/update_screen.dart' deferred as update;

// The first load of the web has the shell, the door and the list. Everything else is a part of its own here, and this
// is where they are asked for: an import of one in what the first load reaches puts it back there.

final _addDevice = Part(add_device.loadLibrary);
final _botFace = Part(bot_face.loadLibrary);
final _botFolder = Part(bot_folder.loadLibrary);
final _channel = Part(channel.loadLibrary);
final _devices = Part(devices.loadLibrary);
final _editBot = Part(edit_bot.loadLibrary);
final _emptySide = Part(empty_side.loadLibrary);
final _firstBot = Part(first_bot.loadLibrary);
final _look = Part(look.loadLibrary);
final _menus = Part(menus.loadLibrary);
final _naming = Part(naming.loadLibrary);
final _newBot = Part(new_bot.loadLibrary);
final _notMine = Part(not_mine.loadLibrary);
final _notices = Part(notices.loadLibrary);
final _panel = Part(panel.loadLibrary);
final _refused = Part(refused.loadLibrary);
final _routine = Part(routine.loadLibrary);
final _routineForm = Part(routine_form.loadLibrary);
final _routines = Part(routines.loadLibrary);
final _routineWatch = Part(routine_watch.loadLibrary);
final _search = Part(search.loadLibrary);
final _settings = Part(settings.loadLibrary);
final _talk = Part(talk.loadLibrary);
final _task = Part(task.loadLibrary);
final _tasks = Part(tasks.loadLibrary);
final _update = Part(update.loadLibrary);

/// What one press from the list shows. The shell asks for it once the list is on screen.
final besideTheList = [_emptySide, _menus, _notices, _talk, _panel, _search, _settings];

/// For the tests.
final everyPart = [
  ...besideTheList,
  _addDevice,
  _botFace,
  _botFolder,
  _channel,
  _devices,
  _editBot,
  _firstBot,
  _look,
  _naming,
  _newBot, //
  _notMine, _refused, _routine, _routineForm, _routines, _routineWatch, _task, _tasks, _update,
];

/// The one table of screens: the page of each route, or null for those that stand where the list does.
/// A route with no line here does not compile.
Widget? pageOf(AppRoute route) => switch (route) {
  FixedRoute.home || FixedRoute.settings || TasksRoute() || RoutinesRoute() => null,
  TaskRoute() => Deferred(_task, () => task.TaskScreen(route)),
  RoutineRoute() => Deferred(_routine, () => routine.RoutineScreen(route)),
  NewRoutineRoute(:final of) => Deferred(_routineForm, () => routine_form.RoutineForm(null, of: of)),
  EditRoutineRoute(:final routineId, :final of) => Deferred(
    _routineForm,
    () => routine_form.RoutineForm(routineId, of: of),
  ),
  TalkRoute(:final channelId) => Deferred(_talk, () => talk.TalkScreen(channelId)),
  FixedRoute.devices => Deferred(_devices, () => devices.DevicesScreen()),
  FixedRoute.addDevice => Deferred(_addDevice, () => add_device.AddDeviceScreen()),
  FixedRoute.look => Deferred(_look, () => look.LookScreen()),
  FixedRoute.update => Deferred(_update, () => update.UpdateScreen()),
  FixedRoute.newBot => Deferred(_newBot, () => new_bot.NewBotScreen()),
  FixedRoute.botFace => Deferred(_botFace, () => bot_face.BotFaceScreen()),
  FixedRoute.botFolder => Deferred(_botFolder, () => bot_folder.BotFolderScreen()),
  FixedRoute.notMine => Deferred(_notMine, () => not_mine.NotMineScreen()),
  FixedRoute.newChannel => Deferred(_channel, () => channel.ChannelScreen()),
  EditChannelRoute(:final channelId) => Deferred(_channel, () => channel.ChannelScreen(channelId: channelId)),
  EditBotRoute(part: EditPart.all) => Deferred(_editBot, () => edit_bot.EditBotScreen(route)),
  EditBotRoute(part: EditPart.face) => Deferred(_botFace, () => bot_face.BotFaceScreen(editing: route)),
  EditBotRoute(part: EditPart.folder) => Deferred(_botFolder, () => bot_folder.BotFolderScreen(editing: route)),
};

/// Where the list was.
Widget settingsPage({@visibleForTesting Part? part}) =>
    _whereListWas(part ?? _settings, () => settings.SettingsScreen(), t.settings.title);

Widget tasksPage() => _whereListWas(_tasks, () => tasks.TasksScreen(), taskWords.all);

Widget routinesPage() => _whereListWas(_routines, () => routines.RoutinesScreen(), t.places.routines);

/// Says what came of what the owner asked of a routine, wherever they are. It shows nothing.
Widget routineWatch() => Select(
  hasRoutines,
  builder: (context, has, _) =>
      has ? Deferred(_routineWatch, () => routine_watch.RoutineWatch(), meanwhile: const SizedBox()) : const SizedBox(),
);

Widget _whereListWas(Part part, Widget Function() child, String title) => Deferred(
  part,
  child,
  meanwhile: const SizedBox.expand(),
  frame: (context, child) => Spine(
    start: RoundButton(
      Pic.back,
      label: t.conversation.back,
      onPress: () => RouterScope.of(context).toBots(beside: context.shellWidth.beside),
    ),
    title: Semantics(header: true, child: Text(title, maxLines: 1, overflow: TextOverflow.ellipsis)),
    child: child,
  ),
);

/// Asks who leaves the page of a bot about its changes. It comes with that page.
Widget leavingSheet({required VoidCallback onStay}) =>
    Deferred(_editBot, () => edit_bot.LeavingSheet(onStay: onStay), meanwhile: const SizedBox());

/// Beside the conversation, on the widest windows.
Widget panelOf(ChannelId channelId) =>
    Deferred(_panel, () => panel.PanelScreen(channelId), meanwhile: const SizedBox.expand());

/// Over the conversation, where there is no room beside it. [arrives]: how much of it has come.
Widget profileOf(ChannelId channelId, {required VoidCallback onClose, required Animation<double> arrives}) =>
    Deferred(_panel, () => panel.PanelScreen(channelId, over: (onClose: onClose, arrives: arrives)));

/// Before there is a bot: the letter that leads to the first one. On a phone it is in the list, and with [beside] on the
/// empty side.
Widget noBotYet({bool beside = false}) =>
    Deferred(_firstBot, () => first_bot.NoBotYet(beside: beside), meanwhile: const SizedBox());

/// What the drawer has, and the menus over the list.
Widget placesMenu({required void Function(ChannelId channelId) open}) => _menu(() => menus.Places(open: open));

/// The same, always there, beside the list.
Widget placesRail({required FocusNode focusNode, required void Function(ChannelId channelId) open}) => Deferred(
  _menus,
  () => menus.Places.rail(focusNode: focusNode, open: open),
  meanwhile: const SizedBox.expand(),
);
Widget plusMenu(Makes makes) => _menu(() => menus.PlusMenu(makes));
Widget actionsMenu(Makes makes) => _menu(() => menus.ActionsMenu(makes));
Widget rowMenu(HomeListState list, Bot bot, ChannelId channelId) => _menu(() => menus.RowMenu(list, bot, channelId));

Widget _menu(Widget Function() child) => Deferred(_menus, child, meanwhile: const SizedBox(height: Sizes.touch));

/// What stands where the list does.
enum ListPlace {
  bots,
  settings,
  tasks,
  routines;

  static ListPlace of(AppRoute route) => route.isSettings
      ? settings
      : route.isTasks
      ? tasks
      : route.isRoutines
      ? routines
      : bots;
}

/// The side beside the list, when nothing of it is open.
Widget emptySide({required ListPlace beside}) => Deferred(
  _emptySide,
  () => beside == ListPlace.tasks || beside == ListPlace.routines
      ? empty_side.SideGround(child: const SizedBox())
      : beside == ListPlace.settings
      ? empty_side.SideGround(
          child: Builder(
            builder: (context) =>
                Text(t.settings.choose, style: TextStyles.emptySide.copyWith(color: context.fold.color.hint)),
          ),
        )
      : empty_side.EmptySide(),
  meanwhile: const SizedBox.expand(),
);

/// What another device did, over the list or conversation. Loads only when there is something to tell.
Widget noticesStrip({required VoidCallback onLast}) => Select(
  (state) => noticeQueue(state).isNotEmpty,
  builder: (context, has, _) => has
      ? Deferred(_notices, () => notices.NoticesStrip(onLast: onLast), meanwhile: const SizedBox())
      : const SizedBox(),
);

/// What another device did, read out once when it arrives.
Widget noticesAloud({required bool shown}) => Select(
  (state) => noticeQueue(state).isNotEmpty,
  builder: (context, has, _) => has
      ? Deferred(_notices, () => notices.NoticesAloud(shown: shown), meanwhile: const SizedBox())
      : const SizedBox(),
);

/// At the foot of the list. A field is an eighth of the program, which nobody needs to see the list.
Widget searchField({
  required String label,
  required String hint,
  required ValueNotifier<String> query,
  required FocusNode focusNode,
}) => Deferred(
  _search,
  () => search.SearchField(label: label, hint: hint, query: query, focusNode: focusNode),
  meanwhile: const SizedBox(height: Sizes.touch),
);

/// The letter of the door that says why this device is not in, and how it gets in.
Widget refusedLetter(EntryBarred entry) =>
    Deferred(_refused, () => refused.Refused(entry), meanwhile: const SizedBox(), key: ValueKey(entry.why));

Widget alreadyInLetter() => Deferred(_refused, () => refused.AlreadyIn(), meanwhile: const SizedBox());

/// The letter of the door that asks for the name of this device.
Widget namingLetter({required String name, required bool entering}) => Deferred(
  _naming,
  () => naming.Naming(name: name, entering: entering),
  meanwhile: const SizedBox(),
);
