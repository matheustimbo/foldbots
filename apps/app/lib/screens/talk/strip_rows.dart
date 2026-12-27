import 'package:flutter/foundation.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../text/names.dart';
import '../../words/tasks_pt_br.dart';
import '../../words/words.dart';
import '../tasks/task_facts.dart';
import 'facts.dart';

/// What a row has for the owner to do. Those that have something come first, in this order.
enum RowTurn {
  /// The bot waits for the owner's answer.
  asks,

  /// It stopped before the end, and may have asked in the conversation.
  stopped,
  none,
}

/// One thing that a bot goes on with in a conversation, as the strip has it among others. It names no task: whatever
/// else a bot goes on with has its row here too.
@immutable
final class StripRow {
  const StripRow({
    required this.id,
    required this.bot,
    required this.name,
    required this.says,
    required this.short,
    required this.turn,
    required this.done,
    required this.of,
    required this.leadsTo,
  });
  final Object id;

  /// Null: it is not known any more.
  final Bot? bot;

  /// The bot's, isolated.
  final String name;
  final String says;

  /// How it is, in a few words.
  final String short;

  final RowTurn turn;

  /// Of its steps, when it has any.
  final int done;
  final int of;
  final AppRoute leadsTo;

  /// What the bot does now is in the row itself.
  @override
  bool operator ==(Object other) =>
      other is StripRow &&
      other.id == id &&
      other.bot?.look == bot?.look &&
      other.name == name &&
      other.says == says &&
      other.short == short &&
      other.turn == turn &&
      other.done == done &&
      other.of == of &&
      other.leadsTo == leadsTo;

  @override
  int get hashCode => Object.hash(id, name, says, short, turn, done, of);
}

/// What the strip over the field shows.
sealed class StripView {
  const StripView();
}

/// One task alone: its steps are in the strip itself.
final class OneTask extends StripView {
  const OneTask(this.task, {required this.bot, required this.isNamed});
  final Task task;
  final Bot? bot;

  /// In a channel the strip says whose the task is.
  final bool isNamed;

  @override
  bool operator ==(Object other) =>
      other is OneTask &&
      identical(other.task, task) &&
      other.isNamed == isNamed &&
      other.bot?.name == bot?.name &&
      other.bot?.look == bot?.look;

  @override
  int get hashCode => Object.hash(task, isNamed);
}

/// More than one thing: a line for all, which opens on a row for each.
final class ManyRows extends StripView {
  const ManyRows({required this.head, required this.under, required this.rows});
  final String head;
  final String under;
  final List<StripRow> rows;

  @override
  bool operator ==(Object other) =>
      other is ManyRows && other.head == head && other.under == under && listEquals(other.rows, rows);

  @override
  int get hashCode => Object.hash(head, under, rows.length);
}

/// Null: nothing goes on in the conversation.
StripView? stripOf(ClientState state, ChannelId channelId) {
  final tasks = followedIn(state, channelId);
  if (tasks.isEmpty) return null;
  if (tasks case [final only]) {
    return OneTask(only, bot: writerIn(state, only.botId), isNamed: botOf(state, channelId) == null);
  }
  final rows = [for (final task in tasks) _rowOf(state, task)];
  List<StripRow> of(RowTurn turn) => [
    for (final row in rows)
      if (row.turn == turn) row,
  ];
  final asking = of(RowTurn.asks);
  final stopped = of(RowTurn.stopped);
  String names(List<StripRow> rows) => t.newBot.list([for (final row in rows) row.name]);
  return ManyRows(
    head: switch ((asking, stopped)) {
      ([], []) => taskWords.botsWithTasks(rows.length),
      ([], [final only]) => taskWords.stoppedEarly(only.name),
      ([], _) => taskWords.botsStoppedEarly(stopped.length),
      ([final only], _) => taskWords.asksHead(only.name),
      _ => taskWords.botsWait(asking.length),
    },
    // Of those that the head does not speak of.
    under: switch (asking.isEmpty ? stopped.length : asking.length) {
      final told when told > 0 && told < rows.length => taskWords.moreOpen(rows.length - told),
      _ => names(rows),
    },
    rows: [...asking, ...stopped, ...of(RowTurn.none)],
  );
}

StripRow _rowOf(ClientState state, Task task) {
  final bot = writerIn(state, task.botId);
  final name = isolate(bot?.name ?? t.conversation.unknownBot);
  final look = TaskLook.of(task);
  final now = stepNow(task);
  return StripRow(
    id: task.taskId.value,
    bot: bot,
    name: name,
    says: look == TaskLook.running && now != null ? task.steps[now].text : task.title,
    short: shortOf(task, name),
    turn: switch (look) {
      TaskLook.asks => RowTurn.asks,
      TaskLook.left => RowTurn.stopped,
      _ => RowTurn.none,
    },
    done: stepsDone(task),
    of: task.steps.length,
    leadsTo: TaskRoute(task.taskId),
  );
}
