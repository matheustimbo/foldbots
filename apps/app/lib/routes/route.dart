import 'package:foldbots_client/foldbots_client.dart';

/// Where the app is. On the web it lives in the hash of the address, so the device's back and a reload
/// both work, and no address ever holds what a link does. A place above another one is its parent:
/// going back leads there. The hashes are those of the React app (`apps/web/src/ui/route.ts`), so a
/// link the owner already has opens the same place.
sealed class AppRoute {
  const AppRoute();

  String get hash;

  /// The place above.
  AppRoute get parent;

  /// The place that [hash] names. One that names nothing is the home.
  static AppRoute of(String hash) {
    if (_talk.firstMatch(hash) case final match?) {
      final channelId = ChannelId(_decoded(match[1]!));
      return match[2] == null ? TalkRoute(channelId) : EditChannelRoute(channelId);
    }
    if (_bot.firstMatch(hash) case final match?) {
      final back = match[3];
      for (final part in EditPart.values) {
        if (part.path == (match[2] ?? '')) {
          return EditBotRoute(part, BotId(_decoded(match[1]!)), back: back == null ? null : ChannelId(_decoded(back)));
        }
      }
    }
    if (_tasks.firstMatch(hash) case final match?) {
      final (id, of) = (match[1], match[2]);
      final only = of == null ? null : BotId(_decoded(of));
      return id == null ? TasksRoute(of: only) : TaskRoute(TaskId(_decoded(id)), of: only);
    }
    if (_routines.firstMatch(hash) case final match?) {
      final (id, edits, of) = (match[1], match[2] != null, match[3]);
      final only = of == null ? null : BotId(_decoded(of));
      if (id == null) return RoutinesRoute(of: only);
      final routineId = RoutineId(_decoded(id));
      return edits ? EditRoutineRoute(routineId, of: only) : RoutineRoute(routineId, of: only);
    }
    if (_newRoutine.firstMatch(hash) case final match?) {
      final of = match[1];
      return NewRoutineRoute(of: of == null ? null : BotId(_decoded(of)));
    }
    return FixedRoute.values.firstWhere((place) => place.hash == hash, orElse: () => FixedRoute.home);
  }

  /// The conversation [channelId], or the home without one.
  static AppRoute talkOf(ChannelId? channelId) => channelId == null ? FixedRoute.home : TalkRoute(channelId);
}

/// The places with nothing of their own to name.
enum FixedRoute implements AppRoute {
  home('#/'),
  settings('#/ajustes'),
  devices('#/ajustes/aparelhos'),
  addDevice('#/ajustes/aparelhos/adicionar'),
  look('#/ajustes/aparencia'),
  update('#/ajustes/atualizacao'),
  newBot('#/novo-bot'),
  botFace('#/novo-bot/rosto'),
  botFolder('#/novo-bot/pasta'),
  newChannel('#/novo-canal'),
  notMine('#/pasta-sua');

  const FixedRoute(this.hash);

  @override
  final String hash;

  @override
  AppRoute get parent => switch (this) {
    home || settings || newBot || newChannel || notMine => home,
    devices || look || update => settings,
    addDevice => devices,
    botFace || botFolder => newBot,
  };
}

/// A conversation.
final class TalkRoute extends AppRoute {
  const TalkRoute(this.channelId);
  final ChannelId channelId;

  @override
  String get hash => '#/c/${Uri.encodeComponent(channelId.value)}';
  @override
  AppRoute get parent => FixedRoute.home;
  @override
  bool operator ==(Object other) => other is TalkRoute && other.channelId == channelId;
  @override
  int get hashCode => Object.hash(TalkRoute, channelId);
}

/// The page that changes a channel. It is over its conversation.
final class EditChannelRoute extends AppRoute {
  const EditChannelRoute(this.channelId);
  final ChannelId channelId;

  @override
  String get hash => '${TalkRoute(channelId).hash}/editar';
  @override
  AppRoute get parent => TalkRoute(channelId);
  @override
  bool operator ==(Object other) => other is EditChannelRoute && other.channelId == channelId;
  @override
  int get hashCode => Object.hash(EditChannelRoute, channelId);
}

/// The page that edits a bot, and what opens over it, with what each adds to the address.
enum EditPart {
  all(''),
  face('/rosto'),
  folder('/pasta');

  const EditPart(this.path);
  final String path;
}

final class EditBotRoute extends AppRoute {
  const EditBotRoute(this.part, this.botId, {this.back});
  final EditPart part;
  final BotId botId;

  /// The conversation it was opened from. Null: from the home.
  final ChannelId? back;

  EditBotRoute at(EditPart part) => EditBotRoute(part, botId, back: back);

  @override
  String get hash {
    final from = back;
    return '#/bot/${Uri.encodeComponent(botId.value)}${part.path}'
        '${from == null ? '' : '?c=${Uri.encodeComponent(from.value)}'}';
  }

  @override
  AppRoute get parent => part == EditPart.all ? AppRoute.talkOf(back) : at(EditPart.all);
  @override
  bool operator ==(Object other) =>
      other is EditBotRoute && other.part == part && other.botId == botId && other.back == back;
  @override
  int get hashCode => Object.hash(part, botId, back);
}

/// The tasks of the bots: of all of them, or of one. The React app has none of it.
final class TasksRoute extends AppRoute {
  const TasksRoute({this.of});
  final BotId? of;

  @override
  String get hash => '#/tarefas${_only(of)}';
  @override
  AppRoute get parent => FixedRoute.home;
  @override
  bool operator ==(Object other) => other is TasksRoute && other.of == of;
  @override
  int get hashCode => Object.hash(TasksRoute, of);
}

/// One task. [of]: whose tasks the list above it has.
final class TaskRoute extends AppRoute {
  const TaskRoute(this.taskId, {this.of});
  final TaskId taskId;
  final BotId? of;

  @override
  String get hash => '#/tarefas/${Uri.encodeComponent(taskId.value)}${_only(of)}';
  @override
  AppRoute get parent => TasksRoute(of: of);
  @override
  bool operator ==(Object other) => other is TaskRoute && other.taskId == taskId && other.of == of;
  @override
  int get hashCode => Object.hash(TaskRoute, taskId, of);
}

/// The routines of the bots: of all of them, or of one. The React app has none of it.
final class RoutinesRoute extends AppRoute {
  const RoutinesRoute({this.of});
  final BotId? of;

  @override
  String get hash => '#/rotinas${_only(of)}';
  @override
  AppRoute get parent => FixedRoute.home;
  @override
  bool operator ==(Object other) => other is RoutinesRoute && other.of == of;
  @override
  int get hashCode => Object.hash(RoutinesRoute, of);
}

/// One routine. [of]: whose routines the list above it has.
final class RoutineRoute extends AppRoute {
  const RoutineRoute(this.routineId, {this.of});
  final RoutineId routineId;
  final BotId? of;

  @override
  String get hash => '#/rotinas/${Uri.encodeComponent(routineId.value)}${_only(of)}';
  @override
  AppRoute get parent => RoutinesRoute(of: of);
  @override
  bool operator ==(Object other) => other is RoutineRoute && other.routineId == routineId && other.of == of;
  @override
  int get hashCode => Object.hash(RoutineRoute, routineId, of);
}

/// The page that changes a routine. It is over that routine.
final class EditRoutineRoute extends AppRoute {
  const EditRoutineRoute(this.routineId, {this.of});
  final RoutineId routineId;
  final BotId? of;

  @override
  String get hash => '#/rotinas/${Uri.encodeComponent(routineId.value)}/editar${_only(of)}';
  @override
  AppRoute get parent => RoutineRoute(routineId, of: of);
  @override
  bool operator ==(Object other) => other is EditRoutineRoute && other.routineId == routineId && other.of == of;
  @override
  int get hashCode => Object.hash(EditRoutineRoute, routineId, of);
}

/// The page that makes a routine.
final class NewRoutineRoute extends AppRoute {
  const NewRoutineRoute({this.of});
  final BotId? of;

  @override
  String get hash => '#/nova-rotina${_only(of)}';
  @override
  AppRoute get parent => RoutinesRoute(of: of);
  @override
  bool operator ==(Object other) => other is NewRoutineRoute && other.of == of;
  @override
  int get hashCode => Object.hash(NewRoutineRoute, of);
}

String _only(BotId? of) => of == null ? '' : '?bot=${Uri.encodeComponent(of.value)}';

extension KindOfPlace on AppRoute {
  /// The list of the tasks stands where the conversations do.
  bool get isTasks => this is TasksRoute || this is TaskRoute;

  /// The list of the routines stands there too.
  bool get isRoutines =>
      this is RoutinesRoute || this is RoutineRoute || this is EditRoutineRoute || this is NewRoutineRoute;

  bool get isSettings => switch (this) {
    FixedRoute.settings || FixedRoute.devices || FixedRoute.addDevice || FixedRoute.look || FixedRoute.update => true,
    _ => false,
  };

  /// The page that makes a bot, and what opens over it.
  bool get isMaking => switch (this) {
    FixedRoute.newBot || FixedRoute.botFace || FixedRoute.botFolder => true,
    _ => false,
  };

  /// The page of a channel: of a new one, or of one that is there.
  bool get isChannelPage => this == FixedRoute.newChannel || this is EditChannelRoute;
}

// An id is written with no slash of its own.
final _talk = RegExp(r'^#/c/(.+?)(/editar)?$');
final _bot = RegExp(r'^#/bot/([^/?]+)(/[a-z]+)?(?:\?c=(.+))?$');

final _tasks = RegExp(r'^#/tarefas(?:/([^/?]+))?(?:\?bot=(.+))?$');

final _routines = RegExp(r'^#/rotinas(?:/([^/?]+)(/editar)?)?(?:\?bot=(.+))?$');
final _newRoutine = RegExp(r'^#/nova-rotina(?:\?bot=(.+))?$');

/// A person may write an address by hand: one that does not decode names an id that is not there.
String _decoded(String part) {
  try {
    return Uri.decodeComponent(part);
  } on ArgumentError {
    return part;
  }
}
