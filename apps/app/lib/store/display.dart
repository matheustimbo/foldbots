import 'package:flutter/foundation.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../text/address.dart';
import '../text/names.dart';
import '../words/tasks_pt_br.dart';
import '../words/words.dart';

/// The client, with every name and label the service or a bot chose cleaned for display. The client
/// keeps what the service sent; the screens see only this.
///
/// What an event did not touch stays the same object, so a slice of it is not a change.
final class Shown implements Listenable {
  Shown(this.client);

  /// For what the owner does: `ClientScope.of(context).client.markRead(…)`.
  final FoldClient client;

  /// The host the service is reached by, without the point at its end. Empty when it is not known.
  late final String home = hostOf(client.origin ?? '');

  ClientState? _raw;
  late ClientState _state;

  ClientState get state {
    final raw = client.state;
    if (!identical(raw, _raw)) {
      _state = _display(raw);
      _raw = raw;
    }
    return _state;
  }

  final _heard = <VoidCallback, Cancel>{};

  @override
  void addListener(VoidCallback listener) => _heard[listener] ??= client.listen(listener);
  @override
  void removeListener(VoidCallback listener) => _heard.remove(listener)?.call();

  /// [check] says whether what a screen holds would be lost with the app: a text half written, an answer half filled in.
  /// Returns what stops it.
  Cancel holdsUnsent(bool Function() check) => client.holdsUnsent(check);

  /// Whether an app that starts anew loses anything of the owner's that was not sent.
  bool hasUnsent() => client.losesOnClosing;

  final _spaces = _Each<SpaceProfile>((space) => SpaceProfile(name: displayName(space.name)));
  final _bots = _Each<Bot>(_bot);
  final _channels = _Each<Channel>(_channel);
  final _removed = _Each<RemovedBot>(_removedBot);
  final _devices = _Each<Device>(_device);
  final _out = _Each<RemovedDevice>(_removedDevice);
  final _folders = _Each<Space>((space) => Space(spaceId: space.spaceId, name: displayName(space.name)));
  final _faces = _Each<BotFace>(_face);
  final _notices = _Each<RemovedBotNotice>(_notice);
  final _tasks = _Each<Task>(_task);
  late final _heldTasks = _Each<HeldTasks>(
    (held) => held.copyWith(
      byId: held.byId.map((id, task) => MapEntry(id, _tasks.one(task))),
      faded: held.faded.map((id, task) => MapEntry(id, _tasks.one(task))),
    ),
  );

  ClientState _display(ClientState raw) => raw.copyWith(
    space: (raw.space == null ? null : _spaces.one(raw.space!),),
    spaces: _folders.all(raw.spaces),
    bots: _bots.all(raw.bots),
    channels: _channels.all(raw.channels),
    devices: (raw.devices == null ? null : _devices.all(raw.devices!),),
    removed: _out.all(raw.removed),
    removedBots: (raw.removedBots == null ? null : _removed.all(raw.removedBots!),),
    removedNotices: _notices.all(raw.removedNotices),
    tasks: _heldTasks.one(raw.tasks),
    faces: raw.faces.map((botId, face) => MapEntry(botId, _faces.one(face))),
  );
}

/// Cleans each object once, for as long as someone holds it.
final class _Each<T extends Object> {
  _Each(this._clean);
  final T Function(T) _clean;
  final _done = Expando<Object>();

  T one(T raw) => (_done[raw] ??= _clean(raw)) as T;
  List<T> all(List<T> raw) => (_done[raw] ??= List<T>.unmodifiable(raw.map(one))) as List<T>;
}

String? _job(String? job) => switch (displayName(job ?? '')) {
  '' => null,
  final shown => shown,
};

String _name(String name, String unnamed) => switch (displayName(name)) {
  '' => unnamed,
  final shown => shown,
};

Bot _bot(Bot bot) => Bot(
  botId: bot.botId,
  name: _name(bot.name, t.bot.unnamed),
  role: displayName(bot.role),
  job: _job(bot.job),
  look: bot.look,
  pinned: bot.pinned,
  // One that cannot work until the owner does something shows as stopped, whatever keeps it.
  activity: bot.trouble == null || bot.activity == BotActivityKnown.paused ? bot.activity : BotActivityKnown.error,
  spaceId: bot.spaceId,
  paused: bot.paused,
  madeInFile: bot.madeInFile,
  trouble: bot.trouble,
  folderNotice: bot.folderNotice,
);

Channel _channel(Channel channel) => channel.name == null
    ? channel
    : Channel(
        channelId: channel.channelId,
        name: displayName(channel.name!),
        botIds: channel.botIds,
        unread: channel.unread,
        readUpTo: channel.readUpTo,
        lastMessage: channel.lastMessage,
        spaceId: channel.spaceId,
      );

RemovedBot _removedBot(RemovedBot bot) => RemovedBot(
  botId: bot.botId,
  name: _name(bot.name, t.bot.unnamed),
  job: _job(bot.job),
  look: bot.look,
  spaceId: bot.spaceId,
  channelId: bot.channelId,
  removedAt: bot.removedAt,
  lastMessage: bot.lastMessage,
  folderNotice: bot.folderNotice,
);

BotFace _face(BotFace bot) =>
    BotFace(botId: bot.botId, name: _name(bot.name, t.bot.unnamed), job: _job(bot.job), look: bot.look);

RemovedBotNotice _notice(RemovedBotNotice each) => RemovedBotNotice(bot: _face(each.bot), notice: each.notice);

Device _device(Device device) => Device(
  clientId: device.clientId,
  name: _name(device.name, t.devices.unnamed),
  addedAt: device.addedAt,
  lastSeenAt: device.lastSeenAt,
  way: device.way,
  noticed: device.noticed,
  addedBy: device.addedBy,
  authorRemoved: device.authorRemoved,
);

RemovedDevice _removedDevice(RemovedDevice device) => RemovedDevice(
  clientId: device.clientId,
  name: _name(device.name, t.devices.unnamed),
  letIn: device.letIn,
  looked: device.looked,
);

/// Its title and its steps are the bot's own words. What the owner asked for stays as they wrote it.
Task _task(Task task) => Task(
  taskId: task.taskId,
  botId: task.botId,
  channelId: task.channelId,
  messageId: task.messageId,
  origin: task.origin,
  title: _name(task.title, taskWords.untitled),
  state: task.state,
  steps: [for (final step in task.steps) TaskStep(text: _name(step.text, taskWords.unnamedStep), doneAt: step.doneAt)],
  attempt: task.attempt,
  createdAt: task.createdAt,
  since: task.since,
  resumedAt: task.resumedAt,
  outcome: task.outcome,
);
