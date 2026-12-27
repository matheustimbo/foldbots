import 'dart:math';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/glass.dart';
import '../../ui/icon.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';
import '../../words/tasks_pt_br.dart';
import '../tasks/cancel_task.dart';
import '../tasks/task_facts.dart';
import '../tasks/task_ring.dart';
import '../tasks/task_steps.dart';
import 'boxes.dart';

typedef _View = ({Task task, Bot? bot, int others});

/// Over the field, for as long as a task of the conversation goes on: the step that the bot is at. It opens on all of
/// them, and on the way to the task and out of it. With no task it takes no room.
class TaskStrip extends StatefulWidget {
  const TaskStrip(this.channelId, {required this.gap, super.key});
  final ChannelId channelId;

  /// Under it.
  final double gap;

  @override
  State<TaskStrip> createState() => _TaskStripState();
}

class _TaskStripState extends State<TaskStrip> {
  final _head = FocusNode(debugLabel: 'the strip of a task');
  final _scroll = ScrollController();
  bool _isOpen = false;

  @override
  void dispose() {
    _head.dispose();
    _scroll.dispose();
    super.dispose();
  }

  _View? _pick(ClientState state) {
    final tasks = followedIn(state, widget.channelId);
    if (tasks.isEmpty) return null;
    return (task: tasks.first, bot: writerIn(state, tasks.first.botId), others: tasks.length - 1);
  }

  static bool _same(_View? a, _View? b) =>
      a == null || b == null ? a == b : identical(a.task, b.task) && a.others == b.others && _sameBot(a.bot, b.bot);

  /// What it does now is in the task.
  static bool _sameBot(Bot? a, Bot? b) => a?.name == b?.name && a?.look == b?.look;

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (!_isOpen || event is! KeyDownEvent || event.logicalKey != LogicalKeyboardKey.escape) {
      return KeyEventResult.ignored;
    }
    setState(() => _isOpen = false);
    _head.requestFocus();
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => Select(
    _pick,
    same: _same,
    builder: (context, view, _) => view == null
        ? const SizedBox.shrink()
        : Padding(
            padding: EdgeInsets.only(bottom: widget.gap),
            child: Focus(canRequestFocus: false, skipTraversal: true, onKeyEvent: _key, child: _strip(context, view)),
          ),
  );

  static const _radius = BorderRadius.all(Radius.circular(24));

  Widget _strip(BuildContext context, _View view) {
    final edge = context.fold.color.edge;
    return Glass(
      radius: _radius,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          _Head(view, isOpen: _isOpen, focusNode: _head, onPress: () => setState(() => _isOpen = !_isOpen)),
          if (_isOpen)
            DecoratedBox(
              decoration: BoxDecoration(
                border: Border(
                  top: BorderSide(color: edge, width: Sizes.border),
                ),
              ),
              child: _inside(context, view),
            ),
        ],
      ),
    );
  }

  /// What it opens on. It leaves room for the conversation, and scrolls when it needs more.
  Widget _inside(BuildContext context, _View view) {
    final window = MediaQuery.sizeOf(context).height - MediaQuery.viewInsetsOf(context).bottom;
    final name = isolate(view.bot?.name ?? taskWords.one);
    return ConstrainedBox(
      constraints: BoxConstraints(maxHeight: max(120, window * 0.42)),
      child: KeyScroll(
        scroll: _scroll,
        label: view.task.title,
        child: SingleChildScrollView(
          controller: _scroll,
          primary: false,
          child: TaskCancel(
            view.task,
            key: ValueKey(view.task.taskId),
            name: name,
            builder: (context, cancel, {required asks}) => Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (view.task.steps.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(13, 9, 14, 8),
                    child: TaskSteps(view.task, color: inkOf(context, view.bot), dense: true),
                  ),
                DecoratedBox(
                  decoration: BoxDecoration(
                    border: view.task.steps.isEmpty
                        ? null
                        : Border(
                            top: BorderSide(color: context.fold.color.edge, width: Sizes.border),
                          ),
                  ),
                  child: Padding(padding: const EdgeInsets.fromLTRB(4, 3, 4, 5), child: _tail(view.task, cancel, asks)),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  /// The two side by side, and the question of the second in the whole width.
  Widget _tail(Task task, Widget cancel, bool asks) {
    final see = Press(
      onPress: () => RouterScope.of(context).go(TaskRoute(task.taskId), beside: context.shellWidth.beside),
      radius: const BorderRadius.all(Radius.circular(Sizes.answerRadius)),
      hoverColor: context.fold.color.wash,
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: Sizes.touch),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 6),
          child: Center(
            widthFactor: 1,
            heightFactor: 1,
            child: Text(
              taskWords.see,
              style: TextStyles.choice.copyWith(color: context.fold.color.brand),
              textAlign: TextAlign.center,
            ),
          ),
        ),
      ),
    );
    return Wrap(
      alignment: WrapAlignment.spaceBetween,
      children: [
        see,
        // The same place in the tree whether it asks or not: the button keeps the focus.
        Padding(
          key: const ValueKey('cancel'),
          padding: asks ? const EdgeInsets.fromLTRB(10, 6, 10, 6) : EdgeInsets.zero,
          child: asks ? cancel : IntrinsicWidth(child: cancel),
        ),
      ],
    );
  }
}

class _Head extends StatelessWidget {
  const _Head(this.view, {required this.isOpen, required this.focusNode, required this.onPress});
  final _View view;
  final bool isOpen;
  final FocusNode focusNode;
  final VoidCallback onPress;

  @override
  Widget build(BuildContext context) {
    final (:task, :bot, :others) = view;
    final name = isolate(bot?.name ?? taskWords.one);
    final short = shortOf(task, name);
    final now = stepNow(task);
    final atStep = TaskLook.of(task) == TaskLook.running && now != null;
    final under = [
      if (others > 0) name,
      if (atStep) short,
      isolate(task.title),
      if (others > 0) taskWords.more(others),
    ].join(' · ');
    final color = context.fold.color;
    return Press(
      onPress: onPress,
      focusNode: focusNode,
      expanded: isOpen,
      radius: _TaskStripState._radius,
      hoverColor: color.wash,
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: 52),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(12, 6, 14, 6),
          child: Row(
            spacing: 11,
            children: [
              TaskRing(done: stepsDone(task), of: task.steps.length, color: inkOf(context, bot)),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Said(
                      atStep ? task.steps[now].text : short,
                      lines: 1,
                      style: TextStyles.choice.copyWith(color: color.text, fontWeight: FontWeight.w600),
                    ),
                    Text(
                      under,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyles.hint.copyWith(color: context.talk.support, height: 1.3),
                    ),
                  ],
                ),
              ),
              PicIcon(isOpen ? Pic.chevronDown : Pic.chevronUp, size: 17, color: color.text),
            ],
          ),
        ),
      ),
    );
  }
}

/// Where a task ended in the conversation, and the way to it.
class TaskEnd extends StatelessWidget {
  const TaskEnd(this.task, {super.key});
  final Task task;

  @override
  Widget build(BuildContext context) {
    final look = TaskLook.of(task);
    final color = context.fold.color;
    final support = context.talk.support;
    final (pic, ink) = switch (look) {
      TaskLook.done => (Pic.check, color.finished),
      TaskLook.failed => (Pic.alert, color.stoppedTalk),
      TaskLook.cancelled => (Pic.minus, support),
      _ => (Pic.tasks, support),
    };
    return SelectionContainer.disabled(
      child: Press(
        onPress: () => RouterScope.of(context).go(TaskRoute(task.taskId), beside: context.shellWidth.beside),
        radius: const BorderRadius.all(Radius.circular(12)),
        hoverColor: color.wash,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: Sizes.touch),
          child: Row(
            spacing: 8,
            children: [
              PicIcon(pic, size: 17, color: ink),
              Flexible(
                child: Text(
                  '${taskWords.endLine(task.outcome)} · ${isolate(task.title)}',
                  style: TextStyles.hint.copyWith(color: support),
                ),
              ),
              PicIcon(Pic.chevronRight, size: 14, color: support),
            ],
          ),
        ),
      ),
    );
  }
}
