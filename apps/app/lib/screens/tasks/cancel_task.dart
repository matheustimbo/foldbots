import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/aloud.dart';
import '../../ui/asking.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';
import '../../words/sentences.dart';
import '../../words/tasks_pt_br.dart';
import '../../words/words.dart';
import 'task_facts.dart';

/// Cancels a task, which does not come back: the first press asks, in its own place, and says what stays and what may be
/// left by half. What came of it, when the page or the strip is gone with the task, is said by the `TaskWatch`.
class TaskCancel extends StatefulWidget {
  const TaskCancel(this.task, {required this.name, required this.builder, super.key});
  final Task task;

  /// The bot's, isolated.
  final String name;

  /// Puts the control in its place: [act] is the button, [asks] is whether it asks now.
  final Widget Function(BuildContext context, Widget act, {required bool asks}) builder;

  @override
  State<TaskCancel> createState() => _CancelTaskState();
}

class _CancelTaskState extends State<TaskCancel> {
  final _asking = Asking.standing();
  final _acts = GlobalKey();

  @override
  void initState() {
    super.initState();
    _asking.addListener(_changed);
  }

  void _changed() => setState(() {});

  @override
  void dispose() {
    _asking.dispose();
    super.dispose();
  }

  FoldClient get _client => ClientScope.of(context).client;

  /// All that the question says: a step that ends while the owner reads it asks anew.
  String get _question {
    final task = widget.task;
    return [task.taskId.value, task.title, stepsDone(task), hasBegun(task), task.state.runtimeType].join('\n');
  }

  void _asked() {
    _client.heardCancel(widget.task.taskId);
    // The question comes over the button, and the way out of it under that.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _acts.currentContext?.findRenderObject()?.showOnScreen();
    });
  }

  @override
  Widget build(BuildContext context) => Select(
    (state) => state.tasks.cancels[widget.task.taskId],
    builder: (context, status, _) => _inside(context, status),
  );

  Widget _inside(BuildContext context, ActStatus? status) {
    final busy = status != null && status is! Failed;
    _asking.about(busy ? null : _question);
    final asks = _asking.isAsking;
    final stopped = context.fold.color.stoppedTalk;
    final isRunning = widget.task.state is TaskStateRunning;
    final act = Column(
      key: _acts,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        if (status case Failed(:final reason))
          Padding(padding: const EdgeInsets.only(bottom: 6), child: Trouble(taskWords.notCancelled(whyNot(reason)))),
        if (status is Unsure)
          Padding(
            padding: const EdgeInsets.only(bottom: 6),
            child: Semantics(
              container: true,
              liveRegion: true,
              child: Text(taskWords.notKnownYet, style: TextStyles.hint, textAlign: TextAlign.center),
            ),
          ),
        if (asks) ...[_Question(widget.task, name: widget.name), const SizedBox(height: 13)],
        if (busy)
          Semantics(container: true, liveRegion: true, child: _face(taskWords.cancelling, color: context.talk.support))
        else
          AskPress(
            asking: _asking,
            onAsk: _asked,
            onConfirm: () => _client.cancelTask(widget.task.taskId),
            color: asks ? null : const Color(0x00000000),
            hoverColor: context.fold.color.wash,
            radius: _radius,
            child: _face(taskWords.cancelTask, color: stopped, ring: asks ? stopped : null),
          ),
        if (asks)
          Padding(
            padding: const EdgeInsets.only(top: 4),
            child: Press(
              onPress: _asking.cancel,
              radius: _radius,
              hoverColor: context.fold.color.wash,
              child: _face(isRunning ? taskWords.goOn : taskWords.keep, color: context.fold.color.text),
            ),
          ),
        Aloud(
          asks
              ? taskWords.cancelAgain
              : _asking.wasWithdrawn
              ? t.confirm.withdrawn
              : null,
        ),
      ],
    );
    return widget.builder(context, act, asks: asks);
  }

  static const _radius = BorderRadius.all(Radius.circular(Sizes.answerRadius));

  static Widget _face(String says, {required Color color, Color? ring}) => DecoratedBox(
    decoration: BoxDecoration(
      borderRadius: _radius,
      border: ring == null ? null : Border.all(color: ring, width: 2),
    ),
    child: ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Sizes.touch),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 6),
        child: Center(
          widthFactor: 1,
          heightFactor: 1,
          child: Text(
            says,
            textAlign: TextAlign.center,
            style: TextStyles.choice.copyWith(color: color, fontWeight: FontWeight.w600),
          ),
        ),
      ),
    ),
  );
}

/// What stops, what stays, and what may be left by half.
class _Question extends StatelessWidget {
  const _Question(this.task, {required this.name});
  final Task task;
  final String name;

  /// So many steps are named. The question is read whole with its answers: to scroll takes it back.
  static const _most = 3;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final support = context.talk.support;
    final now = stepNow(task);
    final isRunning = task.state is TaskStateRunning;
    final done = [
      for (final step in task.steps)
        if (step.doneAt != null) step.text,
    ];
    final hint = TextStyles.choice.copyWith(color: support, fontWeight: FontWeight.w400);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Semantics(
          container: true,
          liveRegion: true,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(taskWords.asksCancel(isolate(task.title)), style: TextStyles.answered.copyWith(color: color.text)),
              const SizedBox(height: 5),
              Text(
                isRunning
                    ? taskWords.stopsNow(name, now == null ? null : now + 1)
                    : hasBegun(task)
                    ? taskWords.keepsDone
                    : taskWords.notBegun,
                style: hint,
              ),
            ],
          ),
        ),
        for (final step in done.length > _most + 1 ? done.take(_most) : done)
          Padding(
            padding: const EdgeInsets.only(top: 9),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: 9,
              children: [
                PicIcon(Pic.check, size: 16, color: color.finished),
                Expanded(child: Said(step, style: TextStyles.choice)),
              ],
            ),
          ),
        if (done.length > _most + 1)
          Padding(
            padding: const EdgeInsets.only(top: 9, left: 25),
            child: Text(taskWords.moreDone(done.length - _most), style: hint),
          ),
        if (isRunning && now != null)
          Padding(
            padding: const EdgeInsets.only(top: 9),
            child: Text(taskWords.half(isolate(task.steps[now].text)), style: hint),
          ),
      ],
    );
  }
}
