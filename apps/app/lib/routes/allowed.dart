import 'package:foldbots_client/foldbots_client.dart';

import 'route.dart';

/// Where the app can be with what this service has and this space holds: an address may ask for what an older service
/// does not have, or for what is not there any more. The shell shows this one. The address stays as it was asked for.
AppRoute allowed(ClientState state, AppRoute asked) => switch (asked) {
  FixedRoute.devices || FixedRoute.addDevice when state.devices == null => FixedRoute.settings,
  FixedRoute.update when !canUpdate(state) => FixedRoute.settings,
  FixedRoute.newBot || FixedRoute.botFace || FixedRoute.botFolder => _allowedMaking(state, asked),
  FixedRoute.notMine when !_hasFolderNotices(state) => FixedRoute.home,
  FixedRoute.newChannel when !canMakeChannels(state) => FixedRoute.home,
  EditChannelRoute(:final channelId) when editable(state, channelId) == null => FixedRoute.home,
  TalkRoute(:final channelId) when talkIn(state, channelId) == null => FixedRoute.home,
  EditBotRoute() => _allowedEdit(state, asked),
  TasksRoute() || TaskRoute() when !hasTasks(state) => FixedRoute.home,
  RoutinesRoute() ||
  RoutineRoute() ||
  EditRoutineRoute() ||
  NewRoutineRoute() when !hasRoutines(state) => FixedRoute.home,
  _ => asked,
};

AppRoute _allowedMaking(ClientState state, AppRoute asked) {
  if (!canMakeBots(state)) return FixedRoute.home;
  // A bot that is being made stays as it was asked for.
  if (state.making?.status is Sending) return FixedRoute.newBot;
  if (asked == FixedRoute.botFolder && !offers(state, AbilityKnown.existingFolders)) return FixedRoute.newBot;
  return asked;
}

AppRoute _allowedEdit(ClientState state, EditBotRoute asked) {
  final bot = botById(state, asked.botId);
  if (bot == null || !hasEditPage(state, bot)) return AppRoute.talkOf(asked.back);
  final opens = switch (asked.part) {
    EditPart.all => true,
    EditPart.face => mayEdit(state, bot),
    EditPart.folder => mayMove(state, bot),
  };
  // What is being saved stays as it was asked for.
  return opens && !isInAir(state.savings[asked.botId]?.status) ? asked : asked.at(EditPart.all);
}

/// While the service is asked to dismiss them, they are still there to be read.
bool _hasFolderNotices(ClientState state) =>
    state.pending.values.any((command) => command is NoticeBots) || noticeQueue(state).any((n) => n is FolderNotices);
