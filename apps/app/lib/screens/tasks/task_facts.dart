import 'package:foldbots_client/foldbots_client.dart';

import '../../words/sentences.dart';
import '../../words/tasks_pt_br.dart';
import '../talk/facts.dart';
import '../talk/memory.dart';

// What the app says of a task, and nothing it draws. A state, a reason or an end that this build does not know says only
// that the task is stopped, or that it ended.

/// How a task is, for its mark, its words and its place in the list.
enum TaskLook {
  running,

  /// The bot asked, in a request.
  asks,

  /// The bot stopped with steps undone, and may have asked in the conversation.
  left,
  limit,

  /// The bot is at work elsewhere.
  turn,

  /// Another try is about to begin.
  again,
  paused,
  offline,
  stopped,
  done,
  failed,
  cancelled,
  ended;

  bool get isOpen => index < done.index;
  bool get waitsForOwner => this == asks || this == left;

  static TaskLook of(Task task) => switch (task.state) {
    TaskStateRunning() => running,
    TaskStateWaiting() => task.attempt > 1 ? again : turn,
    Suspension(:final reason) => switch (reason) {
      SuspendReasonKnown.awaitingAuthorization => asks,
      SuspendReasonKnown.stepsLeft => left,
      SuspendReasonKnown.rateLimited => limit,
      SuspendReasonKnown.botPaused => paused,
      SuspendReasonKnown.serverOffline => offline,
      SuspendReasonUnknown() => stopped,
    },
    TaskStateFinished() => switch (task.outcome) {
      TaskOutcomeDone() => done,
      FailedTask() => failed,
      TaskOutcomeCancelled() => cancelled,
      TaskOutcomeUnknown() || null => ended,
    },
    TaskStateUnknown() => stopped,
  };
}

/// Something may have been done of it.
bool hasBegun(Task task) =>
    task.state is! TaskStateWaiting || task.attempt > 1 || task.resumedAt != null || stepsDone(task) > 0;

/// How it is, in a few words. [name]: the bot's, isolated.
String shortOf(Task task, String name) => switch (TaskLook.of(task)) {
  TaskLook.running => switch (stepNow(task)) {
    null => taskWords.working,
    final at => taskWords.step(at + 1, task.steps.length),
  },
  TaskLook.asks => taskWords.waitsForYou,
  TaskLook.left => switch (task.steps.length - stepsDone(task)) {
    0 => taskWords.stopped,
    final n => taskWords.stepsLeft(n),
  },
  TaskLook.limit => taskWords.waitsForLimit,
  TaskLook.turn => taskWords.waitsTurn,
  TaskLook.again => taskWords.triesAgain,
  TaskLook.paused => taskWords.paused(name),
  TaskLook.offline => taskWords.offline,
  TaskLook.stopped => taskWords.stopped,
  TaskLook.done => taskWords.done,
  TaskLook.failed => taskWords.failed,
  TaskLook.cancelled => taskWords.cancelled,
  TaskLook.ended => taskWords.ended,
};

/// What the bot asks for the task to go on, when it is known.
String? questionFor(ClientState state, Task task) => switch (state.requests
    .where((request) => request.botId == task.botId && request.channelId == task.channelId)
    .firstOrNull) {
  null => null,
  final request => questionOf(request),
};

/// Those of a conversation that its strip tells of. One that did not begin has nothing to follow yet.
List<Task> followedIn(ClientState state, ChannelId channelId) => !hasTasks(state)
    ? const []
    : [
        for (final task in state.tasks.openIn(channelId))
          if (hasBegun(task)) task,
      ];

/// Whether the bot of a task that failed wrote a message in the try that failed. Null: it did not fail, or it is not
/// known, and then no message is promised.
bool? saidWhy(Task task) => switch (task.outcome) {
  FailedTask(:final saidWhy) => saidWhy,
  _ => null,
};

/// The task failed in silence, and as far as the app knows the bot has written nothing since.
bool isSilent(ClientState state, Task task) {
  if (saidWhy(task) != false) return false;
  final ended = _instant(task.since);
  for (final message in shownHistory(state, task.channelId)?.messages.reversed ?? const <Message>[]) {
    if (_instant(message.sentAt) < ended) break;
    if (message.author case BotAuthor(:final botId) when botId == task.botId) return false;
  }
  return true;
}

int _instant(Timestamp at) => DateTime.tryParse(at.value)?.millisecondsSinceEpoch ?? 0;

/// The bot is there to be asked, and it alone.
bool canAskWhy(ClientState state, Task task) =>
    botById(state, task.botId) != null &&
    removedIn(state, task.channelId) == null &&
    (botOf(state, task.channelId) != null ||
        sendsToSome(state) && (channelById(state, task.channelId)?.botIds.contains(task.botId) ?? false));

/// What the owner would ask. In a channel it says whom, for the others read it too, and only that bot answers.
Asks asksWhyWith(ClientState state, Task task) {
  if (botOf(state, task.channelId) != null) return (text: taskWords.asksWhy(null), only: null);
  final others = (channelById(state, task.channelId)?.botIds.length ?? 0) > 1;
  return (text: taskWords.asksWhy(botById(state, task.botId)?.name), only: others ? task.botId : null);
}
