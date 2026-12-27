import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../theme/theme.dart';
import '../../ui/icon.dart';
import '../../ui/said.dart';
import '../../words/tasks_pt_br.dart';
import '../../words/time.dart';
import 'task_facts.dart';

enum _At { done, now, held, failed, cancelled, later }

/// The steps of a task, in the bot's own words, with when each was done.
class TaskSteps extends StatelessWidget {
  const TaskSteps(this.task, {required this.color, this.dense = false, super.key});
  final Task task;

  /// Of the step that the bot is at.
  final Color color;

  /// In the strip over the field.
  final bool dense;

  /// The place of the step that the bot went on with after it was cut: the first that was not done by then.
  int? get _resumed {
    final at = switch (task.resumedAt) {
      null => null,
      final at => DateTime.tryParse(at.value),
    };
    if (at == null) return null;
    final place = task.steps.indexWhere((step) {
      final done = step.doneAt == null ? null : DateTime.tryParse(step.doneAt!.value);
      return done == null || !done.isBefore(at);
    });
    return place < 0 ? null : place;
  }

  @override
  Widget build(BuildContext context) {
    final look = TaskLook.of(task);
    final now = stepNow(task);
    final resumed = _resumed;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final (i, step) in task.steps.indexed)
            _Step(
              step,
              at: step.doneAt != null
                  ? _At.done
                  : i != now
                  ? _At.later
                  : switch (look) {
                      TaskLook.running => _At.now,
                      TaskLook.failed => _At.failed,
                      TaskLook.cancelled => _At.cancelled,
                      TaskLook.ended || TaskLook.done => _At.later,
                      _ => hasBegun(task) ? _At.held : _At.later,
                    },
              color: color,
              dense: dense,
              isLast: i == task.steps.length - 1,
              resumedAt: i == resumed ? task.resumedAt : null,
            ),
        ],
      ),
    );
  }
}

class _Step extends StatelessWidget {
  const _Step(
    this.step, {
    required this.at,
    required this.color,
    required this.dense,
    required this.isLast,
    required this.resumedAt,
  });
  final TaskStep step;
  final _At at;
  final Color color;
  final bool dense;
  final bool isLast;
  final Timestamp? resumedAt;

  static const _mark = 22.0;

  /// What stands at its end, and what a screen reader hears for it.
  (String?, String) _when(DateTime now) => switch (at) {
    _At.done => (shortTime(step.doneAt!, now), '${taskWords.stepDone} ${shortTime(step.doneAt!, now)}'),
    _At.now => (taskWords.now, taskWords.now),
    _At.held => (taskWords.held, taskWords.held),
    _At.failed || _At.cancelled => (null, taskWords.stepFailed),
    _At.later => (null, taskWords.stepLater),
  };

  @override
  Widget build(BuildContext context) {
    final theme = context.fold.color;
    final support = context.talk.support;
    final isHere = at != _At.done && at != _At.later;
    final style = (dense ? TextStyles.choice : TextStyles.body).copyWith(
      height: _mark / (dense ? 14 : 15),
      color: at == _At.later ? support : theme.text,
      fontWeight: isHere ? FontWeight.w600 : FontWeight.w400,
    );
    final apart = isLast ? 4.0 : (dense ? 11.0 : 15.0);
    return MergeSemantics(
      child: CustomPaint(
        painter: isLast ? null : _Line(theme.line, MediaQuery.textScalerOf(context).scale(_mark)),
        child: Padding(
          padding: EdgeInsets.only(bottom: apart),
          child: Now((context, now) {
            final (at, aloud) = _when(now);
            return Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: 11,
              children: [
                SizedBox(
                  width: _mark,
                  height: MediaQuery.textScalerOf(context).scale(_mark),
                  child: Center(child: _markOf(context)),
                ),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Said(step.text, style: style),
                      if (resumedAt case final resumedAt?)
                        Padding(
                          padding: const EdgeInsets.only(top: 5),
                          child: Text(
                            taskWords.resumedAt(beganAt(resumedAt, now)),
                            style: TextStyles.hint.copyWith(color: support),
                          ),
                        ),
                    ],
                  ),
                ),
                Text(
                  at ?? '',
                  semanticsLabel: aloud,
                  style: TextStyles.note.copyWith(color: support, height: _mark / 12),
                ),
              ],
            );
          }),
        ),
      ),
    );
  }

  Widget _markOf(BuildContext context) {
    final theme = context.fold.color;
    Widget dot(double size, Color line) => DecoratedBox(
      decoration: BoxDecoration(
        shape: BoxShape.circle,
        border: Border.all(color: line, width: 1.5),
      ),
      child: SizedBox.square(dimension: size),
    );
    return switch (at) {
      _At.done => PicIcon(Pic.check, size: 16, color: theme.finished),
      _At.failed => PicIcon(Pic.close, size: 15, color: theme.stoppedTalk),
      _At.cancelled => PicIcon(Pic.minus, size: 15, color: context.talk.support),
      _At.now => DecoratedBox(
        decoration: BoxDecoration(shape: BoxShape.circle, color: color.withValues(alpha: 0.24)),
        child: SizedBox.square(
          dimension: 17,
          child: Center(
            child: DecoratedBox(
              decoration: BoxDecoration(shape: BoxShape.circle, color: color),
              child: const SizedBox.square(dimension: 9),
            ),
          ),
        ),
      ),
      _At.held => dot(11, context.talk.support),
      _At.later => dot(9, theme.hint),
    };
  }
}

/// From the mark of a step to that of the next.
class _Line extends CustomPainter {
  const _Line(this.color, this.under);
  final Color color;
  final double under;

  @override
  void paint(Canvas canvas, Size size) =>
      canvas.drawRect(Rect.fromLTRB(10.5, under, 11.5, size.height + 1), Paint()..color = color);

  @override
  bool shouldRepaint(_Line old) => old.color != color || old.under != under;
}
