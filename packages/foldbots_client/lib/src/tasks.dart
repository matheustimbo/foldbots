// The tasks of the bots, as the client holds them: each once, by its id, whichever page or event
// brought it. `reduce.dart` changes them, and the screens read the lists here.
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'collections.dart';
import 'history.dart';
import 'offers.dart';
import 'read.dart';
import 'state.dart';
import 'status.dart';

/// Whether the service tells of tasks. When it does not, there is no word of them in the app.
bool hasTasks(ClientState state) =>
    (state.serviceVersion ?? 0) >= tasksSince &&
    offers(state, AbilityKnown.tasks);

/// It did not end, also when this build does not know its state.
bool isTaskOpen(Task task) => task.state is! TaskStateFinished;

/// It waits for the owner: for an answer to a request, or for one in the conversation.
bool waitsForOwner(Task task) => switch (task.state) {
  Suspension(:final reason) =>
    reason == SuspendReasonKnown.awaitingAuthorization ||
        reason == SuspendReasonKnown.stepsLeft,
  _ => false,
};

/// How many of its steps are done.
int stepsDone(Task task) => task.steps.where((s) => s.doneAt != null).length;

/// The place of the step the bot is at: the first that is not done. Null when there is none.
int? stepNow(Task task) {
  final at = task.steps.indexWhere((s) => s.doneAt == null);
  return at < 0 ? null : at;
}

/// What was read of one list of tasks, from its newest page back.
final class TaskPages {
  const TaskPages({
    this.isRead = false,
    this.first,
    this.from = 0,
    this.hasOlder = true,
    this.refusal,
  });

  /// The newest page was read.
  final bool isRead;

  /// The first task of the page read last: the next one ends before it.
  final TaskId? first;

  /// Its time in the order of the list, in ms.
  final int from;
  final bool hasOlder;

  /// Why the last read failed. No more of the list is asked for until the owner asks again.
  final Reason? refusal;

  TaskPages refused(Reason? refusal) => TaskPages(
    isRead: isRead,
    first: first,
    from: from,
    hasOlder: hasOlder,
    refusal: refusal,
  );
}

/// A list of tasks to show.
final class TaskList {
  const TaskList(
    this.tasks, {
    this.isRead = false,
    this.hasOlder = false,
    this.refusal,
  });

  /// Those that did not end by when they were asked for, the first first. Those that ended by when
  /// they did, the last first.
  final List<Task> tasks;

  /// False while nothing says yet that the list is whole. What it had before a new connection stays.
  final bool isRead;

  /// There are more, still to be read.
  final bool hasOlder;

  /// Why the last read failed.
  final Reason? refusal;

  @override
  bool operator ==(Object other) =>
      other is TaskList &&
      other.isRead == isRead &&
      other.hasOlder == hasOlder &&
      other.refusal == refusal &&
      sameList(other.tasks, tasks);
  @override
  int get hashCode =>
      Object.hash(isRead, hasOlder, refusal, Object.hashAll(tasks));
}

/// Everything that the client holds of tasks.
final class HeldTasks {
  const HeldTasks({
    this.byId = const {},
    this.faded = const {},
    this.open = const TaskPages(),
    this.ended = const {},
    this.requests = const {},
    this.refusals = const {},
    this.cancels = const {},
  });

  /// As the service has them now.
  final Map<TaskId, Task> byId;

  /// As they were before the last state read. One is shown until it, or its list, is read again.
  final Map<TaskId, Task> faded;

  /// The list of those that did not end.
  final TaskPages open;

  /// The lists of those that ended: of one bot, or of all by null.
  final Map<BotId?, TaskPages> ended;

  /// The owner's message that began each task that was read by itself. It never changes.
  final Map<TaskId, String> requests;

  /// Why the last read of a task by itself failed.
  final Map<TaskId, Reason> refusals;

  /// The tasks that the owner cancels. One stays until the app said what came of it.
  final Map<TaskId, ActStatus> cancels;

  Task? operator [](TaskId id) => byId[id] ?? faded[id];

  /// Every task to show, each once.
  Iterable<Task> get _all => [
    ...byId.values,
    for (final MapEntry(key: id, value: task) in faded.entries)
      if (!byId.containsKey(id)) task,
  ];

  /// Those that did not end, the one asked for first first. The owner sees them all: a bot has one in
  /// a conversation at most.
  TaskList get openList => _listsOf(this).open ??= TaskList(
    [
      for (final task in sortedBy(
        open.isRead ? byId.values : _all,
        (a, b) => _created(a).compareTo(_created(b)),
      ))
        if (isTaskOpen(task)) task,
    ],
    isRead: open.isRead && !open.hasOlder,
    refusal: open.refusal,
  );

  /// Those that ended, the last one first: of one bot, or of all by null. A task that is older than
  /// the pages read of this list, which another brought, is left out: more would be missing between.
  TaskList endedList(BotId? botId) => _listsOf(this).ended[botId] ??= () {
    final pages = ended[botId] ?? const TaskPages();
    return TaskList(
      [
        for (final task in sortedBy(
          pages.isRead ? byId.values : _all,
          (a, b) => _ended(b).compareTo(_ended(a)),
        ))
          if (!isTaskOpen(task) &&
              (botId == null || task.botId == botId) &&
              !(pages.isRead && pages.hasOlder && _ended(task) < pages.from))
            task,
      ],
      isRead: pages.isRead,
      hasOlder: pages.isRead && pages.hasOlder,
      refusal: pages.refusal,
    );
  }();

  /// Those of a conversation that did not end, the one asked for first first.
  List<Task> openIn(ChannelId channelId) =>
      _listsOf(this).openIn[channelId] ??= [
        for (final task in openList.tasks)
          if (task.channelId == channelId) task,
      ];

  HeldTasks copyWith({
    Map<TaskId, Task>? byId,
    Map<TaskId, Task>? faded,
    TaskPages? open,
    Map<BotId?, TaskPages>? ended,
    Map<TaskId, String>? requests,
    Map<TaskId, Reason>? refusals,
    Map<TaskId, ActStatus>? cancels,
  }) => HeldTasks(
    byId: byId ?? this.byId,
    faded: faded ?? this.faded,
    open: open ?? this.open,
    ended: ended ?? this.ended,
    requests: requests ?? this.requests,
    refusals: refusals ?? this.refusals,
    cancels: cancels ?? this.cancels,
  );
}

/// The lists made of each one held, so that each reader of a state does not make them again.
final class _Lists {
  TaskList? open;
  final ended = <BotId?, TaskList>{};
  final openIn = <ChannelId, List<Task>>{};
}

final _lists = Expando<_Lists>();
_Lists _listsOf(HeldTasks held) => _lists[held] ??= _Lists();

int _created(Task task) => milliseconds(task.createdAt);
int _ended(Task task) => milliseconds(task.since);

/// The bot whose ended tasks a conversation reads: the one that is alone in it. Null: those of all.
BotId? taskReaderOf(ClientState state, ChannelId channelId) {
  final channel = talkIn(state, channelId);
  return channel != null && channel.name == null
      ? channel.botIds.firstOrNull
      : null;
}

/// The tasks of a conversation that ended, by the message that each one's line goes after; null:
/// before every message shown. One that ended before the messages held is left out until they are read.
Map<MessageId?, List<Task>> taskLines(ClientState state, ChannelId channelId) {
  final shown = shownHistory(state, channelId);
  if (shown == null) return const {};
  final tasks = state.tasks.endedList(taskReaderOf(state, channelId)).tasks;
  final lines = <MessageId?, List<Task>>{};
  for (final task in tasks.reversed) {
    if (task.channelId != channelId) continue;
    final after = _lastUntil(shown, _ended(task));
    if (after == null && shown.hasOlder) continue;
    (lines[after] ??= []).add(task);
  }
  return lines;
}

MessageId? _lastUntil(History shown, int ended) => shown.messages.reversed
    .find((m) => milliseconds(m.sentAt) <= ended)
    ?.messageId;

/// The next page of ended tasks that a conversation needs, by the task it ends before: every one that
/// ended among the messages held has its line. Null: none.
({TaskId? before})? endedTasksWanted(ClientState state, ChannelId channelId) {
  final pages = state.tasks.ended[taskReaderOf(state, channelId)];
  if (pages == null) return (before: null);
  if (pages.refusal != null) return null;
  if (!pages.isRead) return (before: null);
  final first = state.histories[channelId]?.messages.firstOrNull;
  return pages.hasOlder &&
          first != null &&
          pages.from >= milliseconds(first.sentAt)
      ? (before: pages.first)
      : null;
}

// Changes

/// [held] without a word of the pages: they are of a state before.
HeldTasks fadedTasks(HeldTasks held) => HeldTasks(
  faded: {...held.faded, ...held.byId},
  requests: held.requests,
  cancels: held.cancels,
);

HeldTasks withTask(HeldTasks held, Task task) => held.copyWith(
  byId: held.byId.plus(task.taskId, task),
  faded: held.faded.minus(task.taskId),
  refusals: held.refusals.minus(task.taskId),
);

HeldTasks withoutTask(HeldTasks held, TaskId id) =>
    held.copyWith(byId: held.byId.minus(id), faded: held.faded.minus(id));

HeldTasks withoutTasksOf(HeldTasks held, ChannelId channelId) => held.copyWith(
  byId: held.byId.only((_, task) => task.channelId != channelId),
  faded: held.faded.only((_, task) => task.channelId != channelId),
);

TaskPages _pagesOf(HeldTasks held, ReadTasks read) =>
    (read.ended ? held.ended[read.botId] : held.open) ?? const TaskPages();

HeldTasks _withPages(HeldTasks held, ReadTasks read, TaskPages pages) =>
    read.ended
    ? held.copyWith(ended: held.ended.plus(read.botId, pages))
    : held.copyWith(open: pages);

/// A page of tasks came.
HeldTasks withTasksRead(HeldTasks held, ReadTasks command, TasksRead read) {
  final pages = _pagesOf(held, command);
  final next = held.copyWith(
    byId: {...held.byId, for (final task in read.tasks) task.taskId: task},
  );
  // It is not the one before those held: the tasks count, and say nothing of the list.
  if (command.before != (pages.isRead ? pages.first : null)) return next;
  final first = read.tasks.firstOrNull;
  return _withPages(
    next,
    command,
    TaskPages(
      isRead: true,
      first: first?.taskId ?? pages.first,
      from: first == null
          ? pages.from
          : command.ended
          ? _ended(first)
          : _created(first),
      // An empty page moves nothing: asking again would not either.
      hasOlder: read.hasOlder && first != null,
    ),
  );
}

/// A page of tasks is asked for, or, with a [refusal], did not come.
HeldTasks withPageRefusal(HeldTasks held, ReadTasks read, Reason? refusal) {
  final pages = _pagesOf(held, read);
  return pages.refusal == refusal
      ? held
      : _withPages(held, read, pages.refused(refusal));
}

HeldTasks withCancelOf(HeldTasks held, TaskId id, ActStatus status) =>
    held.copyWith(cancels: held.cancels.plus(id, status));

/// What came of a cancelling whose answer was lost, by what the service says of the task now.
/// [clock]: the client's.
HeldTasks settledCancels(HeldTasks held, int clock) {
  var next = held;
  for (final MapEntry(key: id, value: status) in held.cancels.entries) {
    if (status case Unsure(:final until)) {
      final task = held.byId[id];
      if (task != null && !isTaskOpen(task)) {
        next = withCancelOf(
          next,
          id,
          task.outcome is TaskOutcomeCancelled
              ? const Accepted()
              : const Failed(Rejected(CommandRejectionKnown.taskEnded)),
        );
      } else if (clock >= (until ?? 0)) {
        next = withCancelOf(
          next,
          id,
          Failed(task == null ? Unheard.neverKnown : Unheard.noAnswer),
        );
      }
    }
  }
  return next;
}
